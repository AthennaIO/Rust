# Scheduled tasks

The scheduler of Athenna is not ready yet. Today, write a command and run it with the cron of the server or of the platform.

## It runs twice

- **Why:** there are two servers, or the last run did not finish.
- **Do:** take a lock with the name of the task and its time, as `report:2027-01-31T08:00`, and save what was already done.

## It does not run

- **Why:** the server was off at that minute.
- **Do:** do not ask "is it 8:00 now?". Ask "what was due until now and is not done?". The next run then does what was lost.

## It stops in the middle

- **Do:** work in small groups and save each one, so the next run goes on from there.

## Everything is slow at the start of each hour

- **Do:** spread the tasks: minute 7, and not minute 0. Read everything with one query, and not one for each customer.

## The day is wrong

- **Do:** always write the time zone. A day may have 23 or 25 hours.

## Development touches production

- **Do:** put the name of the application and of the environment in each lock and in each key.

## Nobody knows that it stopped

- **Do:** save the time of the last good run, and warn when it is old.

## Read more

- `athenna guide artisan/console`
- `athenna guide cache/cache#atomic-locks`
