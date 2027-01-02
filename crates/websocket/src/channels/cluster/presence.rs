//! Who is in the presence channels, of every server, in Redis.
//!
//! A channel has a hash with a field for each connection, `<server>|<socket>`, and another that
//! counts the connections of each person. Each server has a set of its channels, and `servers`
//! has when each one was last up, in the clock of Redis. `place` counts the messages.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use athenna_cache::redis::{Cmd, FromRedisValue, Pipeline, Value, cmd};
use athenna_common::{Exception, Result};

use super::Cluster;
use super::envelope::{Envelope, What};
use crate::channels::hub::{self, State};
use crate::channels::member::Member;

/// Give the next place to a message and send it, all at once, so every server hears them in
/// order and sees the ones that it lost.
const PUBLISH: &str = r"
return redis.call('PUBLISH', ARGV[1], ARGV[2] .. '\n' .. redis.call('INCR', KEYS[1]))
";

/// The answer has the last place, so a browser that got the list does not hear again who was
/// already in it.
const ENTER: &str = r"
if redis.call('HSET', KEYS[1], ARGV[1], ARGV[2]) == 1 then
  if redis.call('HINCRBY', KEYS[2], ARGV[3], 1) == 1 then
    redis.call('PUBLISH', ARGV[4], ARGV[5] .. '\n' .. redis.call('INCR', KEYS[4]))
  end
end
redis.call('SADD', KEYS[3], ARGV[6])
return {redis.call('GET', KEYS[4]) or '0', redis.call('HVALS', KEYS[1])}
";

const LEAVE: &str = r"
if redis.call('HDEL', KEYS[1], ARGV[1]) == 1 then
  if redis.call('HINCRBY', KEYS[2], ARGV[2], -1) <= 0 then
    redis.call('HDEL', KEYS[2], ARGV[2])
    redis.call('PUBLISH', ARGV[3], ARGV[4] .. '\n' .. redis.call('INCR', KEYS[4]))
  end
end
if ARGV[5] == '1' then
  redis.call('SREM', KEYS[3], ARGV[6])
end
return 0
";

/// The servers that were not up for half a minute are dead.
const ALIVE: &str = r"
local now = redis.call('TIME')[1]
local is_new = redis.call('ZADD', KEYS[1], now, ARGV[1])
redis.call('PUBLISH', ARGV[2], ARGV[3] .. '\n' .. (redis.call('GET', KEYS[2]) or '0'))
return {is_new, redis.call('ZRANGEBYSCORE', KEYS[1], '-inf', now - 30)}
";

/// The commands of one round trip.
const BATCH: usize = 256;

/// The last place that a message got.
fn place(cluster: &Cluster) -> String {
    format!("{}:place", cluster.base)
}

pub(super) fn publish(cluster: &Cluster, message: String) -> Cmd {
    let mut command = cmd("EVAL");

    command
        .arg(PUBLISH)
        .arg(1)
        .arg(place(cluster))
        .arg(cluster.topic())
        .arg(message);
    command
}

/// Skip places, so the others know that they will never hear some messages.
pub(super) fn skip(cluster: &Cluster, count: u64) -> Cmd {
    let mut command = cmd("INCRBY");

    command.arg(place(cluster)).arg(count);
    command
}

pub(super) fn field(server: &str, socket_id: &str) -> String {
    format!("{server}|{socket_id}")
}

fn people(cluster: &Cluster, channel: &str) -> String {
    format!("{}:in:{channel}", cluster.base)
}

fn counts(cluster: &Cluster, channel: &str) -> String {
    format!("{}:count:{channel}", cluster.base)
}

fn channels_of(cluster: &Cluster, server: &str) -> String {
    format!("{}:of:{server}", cluster.base)
}

fn seal(cluster: &Cluster, what: What) -> Result<String> {
    Envelope {
        from: cluster.id.clone(),
        number: 0,
        what,
    }
    .seal()
}

pub(super) fn enter(
    cluster: &Cluster,
    channel: &str,
    socket_id: &str,
    member: &Member,
) -> Result<Cmd> {
    let text = member.to_json().to_string();
    let message = seal(
        cluster,
        What::Came {
            channel: channel.to_string(),
            member: text.clone(),
            socket_id: socket_id.to_string(),
        },
    )?;
    let mut command = cmd("EVAL");

    command
        .arg(ENTER)
        .arg(4)
        .arg(people(cluster, channel))
        .arg(counts(cluster, channel))
        .arg(channels_of(cluster, &cluster.id))
        .arg(place(cluster))
        .arg(field(&cluster.id, socket_id))
        .arg(text)
        .arg(member.id())
        .arg(cluster.topic())
        .arg(message)
        .arg(channel);
    Ok(command)
}

/// Take a connection out, of this server or of a dead one. Twice is the same as once.
pub(super) fn leave(cluster: &Cluster, channel: &str, field: &str, user: &str) -> Result<Cmd> {
    let message = seal(
        cluster,
        What::Left {
            channel: channel.to_string(),
            user: user.to_string(),
        },
    )?;
    let mut command = cmd("EVAL");

    command
        .arg(LEAVE)
        .arg(4)
        .arg(people(cluster, channel))
        .arg(counts(cluster, channel))
        .arg(channels_of(cluster, &cluster.id))
        .arg(place(cluster))
        .arg(field)
        .arg(user)
        .arg(cluster.topic())
        .arg(message)
        // Read now: who comes later is later in the queue too.
        .arg(u8::from(!hub::is_open(channel)))
        .arg(channel);
    Ok(command)
}

/// The answer of `ENTER`.
pub(super) fn state(answer: Value) -> Option<State> {
    let (version, members): (String, Vec<String>) =
        FromRedisValue::from_redis_value(answer).ok()?;

    Some(State {
        version: version.parse().ok()?,
        members: read(&members),
    })
}

fn read(members: &[String]) -> Vec<Member> {
    members
        .iter()
        .filter_map(|text| Member::from_text(text))
        .collect()
}

async fn run<T: FromRedisValue>(cluster: &Cluster, command: &Cmd) -> Result<T> {
    let mut connection = cluster.driver()?.client().await?;

    tokio::time::timeout(
        super::worker::ANSWER_TIMEOUT,
        command.query_async(&mut connection),
    )
    .await
    .map_err(|_| Exception::new("Redis did not answer in time."))?
    .map_err(|error| Exception::new(error.to_string()))
}

/// Each person once, by the order of the ids.
pub(super) async fn members(cluster: &Cluster, channel: &str) -> Result<Vec<Member>> {
    let texts: Vec<String> = run(cluster, cmd("HVALS").arg(people(cluster, channel))).await?;

    Ok(hub::once(&read(&texts)))
}

/// Run many commands, a batch in each round trip.
async fn run_all<T: FromRedisValue>(cluster: &Cluster, commands: Vec<Cmd>) -> Result<Vec<T>> {
    let mut connection = cluster.driver()?.client().await?;
    let mut answers = Vec::with_capacity(commands.len());

    for batch in commands.chunks(BATCH) {
        let mut pipeline = Pipeline::with_capacity(batch.len());

        for command in batch {
            pipeline.add_command(command.clone());
        }

        let batch: Vec<T> = tokio::time::timeout(
            super::worker::ANSWER_TIMEOUT,
            pipeline.query_async(&mut connection),
        )
        .await
        .map_err(|_| Exception::new("Redis did not answer in time."))?
        .map_err(|error| Exception::new(error.to_string()))?;

        answers.extend(batch);
    }

    Ok(answers)
}

/// Say that this server is up, and take out the members of the dead ones. It is `true` when
/// the others took this one for dead, or when it is its first time.
pub(super) async fn beat(cluster: &Arc<Cluster>) -> Result<bool> {
    let message = seal(cluster, What::Beat)?;
    let (is_new, dead): (bool, Vec<String>) = run(
        cluster,
        cmd("EVAL")
            .arg(ALIVE)
            .arg(2)
            .arg(servers(cluster))
            .arg(place(cluster))
            .arg(&cluster.id)
            .arg(cluster.topic())
            .arg(message),
    )
    .await?;

    if !dead.is_empty() {
        let cluster = Arc::clone(cluster);

        // Apart, so the messages of this server do not wait for it.
        tokio::spawn(async move {
            for server in dead {
                if let Err(error) = bury(&cluster, &server).await {
                    super::report(error, "The people of a server that died are still shown");
                }
            }
        });
    }

    Ok(is_new)
}

fn servers(cluster: &Cluster) -> String {
    format!("{}:servers", cluster.base)
}

/// The connections that Redis has of a server, with their people, in each of its channels.
async fn connections(
    cluster: &Cluster,
    server: &str,
) -> Result<Vec<(String, HashMap<String, String>)>> {
    let channels: Vec<String> =
        run(cluster, cmd("SMEMBERS").arg(channels_of(cluster, server))).await?;
    let commands = channels
        .iter()
        .map(|channel| cmd("HGETALL").arg(people(cluster, channel)).clone())
        .collect();
    let mut found: Vec<HashMap<String, String>> = run_all(cluster, commands).await?;

    for fields in &mut found {
        fields.retain(|field, _| field.split_once('|').is_some_and(|(of, _)| of == server));
    }

    Ok(channels.into_iter().zip(found).collect())
}

/// Take out everyone of a server that died. Two servers may do it at once.
async fn bury(cluster: &Cluster, server: &str) -> Result<()> {
    let mut commands = Vec::new();

    for (channel, fields) in connections(cluster, server).await? {
        for (field, text) in fields {
            if let Some(member) = Member::from_text(&text) {
                commands.push(leave(cluster, &channel, &field, member.id())?);
            }
        }
    }

    run_all::<Value>(cluster, commands).await?;
    run::<()>(cluster, cmd("DEL").arg(channels_of(cluster, server))).await?;
    run(cluster, cmd("ZREM").arg(servers(cluster)).arg(server)).await
}

/// Write again who is in this server, and take out who is not.
pub(super) async fn reconcile(cluster: &Cluster) -> Result<()> {
    // Who saw only the people of this server starts again.
    hub::end_alone();

    let enters: Result<Vec<Cmd>> = hub::present()
        .iter()
        .map(|(channel, socket_id, member)| enter(cluster, channel, socket_id, member))
        .collect();

    run_all::<Value>(cluster, enters?).await?;

    let written = connections(cluster, &cluster.id).await?;
    // Read after Redis: someone may have come meanwhile.
    let here: HashSet<(String, String)> = hub::present()
        .into_iter()
        .map(|(channel, socket_id, _)| (channel, field(&cluster.id, &socket_id)))
        .collect();
    let mut commands = Vec::new();

    for (channel, fields) in written {
        if fields.is_empty() && !hub::is_open(&channel) {
            let set = channels_of(cluster, &cluster.id);

            commands.push(cmd("SREM").arg(set).arg(&channel).clone());
        }

        for (field, text) in fields {
            let place = (channel.clone(), field);

            if !here.contains(&place)
                && let Some(member) = Member::from_text(&text)
            {
                commands.push(leave(cluster, &channel, &place.1, member.id())?);
            }
        }
    }

    run_all::<Value>(cluster, commands).await?;
    Ok(())
}
