//! The reads of models against PostgreSQL: `#[model]`, its typed columns and the functions
//! of `User::query()`. The tables are temporary, inside the transaction of the test of the
//! process, so the fixed names of the models never meet another test.

#![cfg(all(feature = "postgres", feature = "testing"))]
#![allow(clippy::unwrap_used)]

mod common;

use athenna_common::Uuid;
use athenna_common::stream::TryStreamExt;
use athenna_config::{Config, Env};
use athenna_database::Condition;
use athenna_database::prelude::*;
use common::URL;

#[model]
struct User {
    pub id: i64,
    pub name: String,
    pub email: Option<String>,
    pub age: Option<i32>,
    #[column("is_admin")]
    pub admin: bool,
    pub team_id: Option<i64>,
}

#[model]
struct Team {
    pub id: i64,
    pub name: String,
}

#[model(table = "pages")]
#[derive(PartialEq)]
struct Page {
    #[key]
    pub slug: String,
    pub title: String,
}

#[model]
struct Token {
    pub id: Uuid,
    pub user_id: i64,
}

#[model(connection = "archive", table = "users")]
struct ArchivedUser {
    pub id: i64,
    pub name: String,
}

/// As `#[athenna::test]` does, with teams 1 and 2 and the users Ana 30, admin, of team 1;
/// Bia 17 of team 2; Lima 45 without an email, of team 1; Caio without an age or a team.
async fn setup() {
    athenna_common::__private::harness::enter();
    Env::set("APP_ENV", "test");
    Env::set("ATHENNA_TEST_DATABASE", "transaction");
    Env::set("DB_URL", URL);

    run(&[
        "CREATE TEMP TABLE teams (id bigserial PRIMARY KEY, name text NOT NULL)",
        "CREATE TEMP TABLE users (id bigserial PRIMARY KEY, name text NOT NULL, email text, \
         age int, is_admin boolean NOT NULL DEFAULT false, team_id bigint)",
        "INSERT INTO teams (name) VALUES ('Core'), ('Sales')",
        "INSERT INTO users (name, email, age, is_admin, team_id) VALUES \
         ('Ana', 'ana@example.com', 30, true, 1), ('Bia', 'bia@example.com', 17, false, 2), \
         ('Lima', NULL, 45, false, 1), ('Caio', 'caio@example.com', NULL, false, NULL)",
    ])
    .await;
}

async fn run(statements: &[&'static str]) {
    for statement in statements {
        Database::raw(*statement).execute().await.unwrap();
    }
}

fn names(users: &[User]) -> Vec<&str> {
    users.iter().map(|user| user.name.as_str()).collect()
}

/// The names in the order of the alphabet, for a query without an order.
fn sorted(users: &[User]) -> Vec<&str> {
    let mut names = names(users);

    names.sort_unstable();
    names
}

#[tokio::test]
async fn find_takes_a_key_or_a_condition() {
    setup().await;

    let ana = User::find(1).await.unwrap().unwrap();

    assert_eq!(ana.name, "Ana");
    assert_eq!(ana.email.as_deref(), Some("ana@example.com"));
    assert_eq!(ana.age, Some(30));
    assert!(ana.admin);
    assert_eq!(ana.team_id, Some(1));

    let lima = User::find(User::email.is_null()).await.unwrap().unwrap();

    assert_eq!(lima.name, "Lima");
    assert!(User::find(99).await.unwrap().is_none());
    assert_eq!(
        User::find(col("users.name").eq("Bia"))
            .await
            .unwrap()
            .unwrap()
            .id,
        2
    );
}

#[tokio::test]
async fn find_or_fail_is_a_404_that_names_the_model_and_never_the_key() {
    setup().await;

    assert_eq!(User::find_or_fail(2).await.unwrap().name, "Bia");

    let error = User::find_or_fail(99).await.unwrap_err();

    assert!(matches!(&error, DatabaseError::ModelNotFound { model, .. } if model == "User"));
    assert_eq!(error.to_string(), "User not found in the database");

    let exception = athenna_common::Exception::from(error);

    assert_eq!(exception.status, 404);
    assert_eq!(exception.code, "E_NOT_FOUND_DATA_ERROR");
}

#[tokio::test]
async fn find_or_runs_the_function_only_when_nothing_matches() {
    setup().await;

    let found = User::find_or(1, async || User::find_or_fail(2).await)
        .await
        .unwrap();
    let otherwise = User::find_or(User::name.eq("Rui"), async || User::find_or_fail(4).await)
        .await
        .unwrap();

    assert_eq!(found.name, "Ana");
    assert_eq!(otherwise.name, "Caio");
}

#[tokio::test]
async fn find_many_takes_keys_or_a_condition() {
    setup().await;

    let some = User::find_many([1, 3]).await.unwrap();
    let adults = User::find_many(User::age.ge(18)).await.unwrap();

    assert_eq!(sorted(&some), ["Ana", "Lima"]);
    assert_eq!(sorted(&adults), ["Ana", "Lima"]);
    assert!(User::find_many(Vec::<i64>::new()).await.unwrap().is_empty());
}

#[tokio::test]
async fn exists_and_pluck_read_without_the_model() {
    setup().await;

    assert!(
        User::exists(User::email.eq("bia@example.com"))
            .await
            .unwrap()
    );
    assert!(!User::exists(99).await.unwrap());

    let email: Option<Option<String>> = User::pluck(User::email, 3).await.unwrap();
    let mut ages = User::pluck_many(User::age, User::team_id.eq(1))
        .await
        .unwrap();

    ages.sort_unstable();

    assert_eq!(email, Some(None));
    assert_eq!(User::pluck(User::name, 99).await.unwrap(), None);
    assert_eq!(ages, [Some(30), Some(45)]);
}

#[tokio::test]
async fn the_typed_columns_make_each_condition_of_sql() {
    setup().await;

    let find = async |condition: Condition| {
        let users = User::query()
            .filter(condition)
            .order_by(User::id)
            .find_many();

        names(&users.await.unwrap()).join(",")
    };

    assert_eq!(find(User::name.ne("Ana")).await, "Bia,Lima,Caio");
    assert_eq!(find(User::age.gt(30)).await, "Lima");
    assert_eq!(find(User::age.lt(18)).await, "Bia");
    assert_eq!(find(User::age.le(30)).await, "Ana,Bia");
    assert_eq!(find(User::age.between(17, 30)).await, "Ana,Bia");
    assert_eq!(find(User::age.not_between(17, 30)).await, "Lima");
    assert_eq!(find(User::name.is_in(["Bia", "Caio"])).await, "Bia,Caio");
    assert_eq!(
        find(User::name.is_not_in(vec!["Bia"])).await,
        "Ana,Lima,Caio"
    );
    assert_eq!(
        find(User::email.like("%@example.com")).await,
        "Ana,Bia,Caio"
    );
    assert_eq!(find(User::name.ilike("a%")).await, "Ana");
    assert_eq!(find(User::name.starts_with("Li")).await, "Lima");
    assert_eq!(find(User::name.ends_with("io")).await, "Caio");
    assert_eq!(find(User::name.contains("i")).await, "Bia,Lima,Caio");
    assert_eq!(find(User::age.is_null()).await, "Caio");
    assert_eq!(
        find(User::team_id.is_not_null() & !User::admin.eq(true)).await,
        "Bia,Lima"
    );
    assert_eq!(find(User::age.eq(None) | User::id.eq(1)).await, "Ana,Caio");
    assert_eq!(find(User::team_id.eq(User::id)).await, "Ana,Bia");
    assert_eq!(
        find(
            User::team_id.is_in(
                Database::table("teams")
                    .select(["id"])
                    .filter(col("name").eq("Sales"))
            )
        )
        .await,
        "Bia"
    );

    let empty: Option<String> = None;
    let every = User::query()
        .filter(User::name.eq_if_some(empty))
        .count()
        .await
        .unwrap();

    assert_eq!(every, 4);
}

#[tokio::test]
async fn a_join_keeps_the_columns_of_the_model() {
    setup().await;

    // `teams` has its own `id` and `name`, which a `*` would mix into the rows.
    let users = User::query()
        .join("teams", col("teams.id").eq(User::team_id))
        .filter(col("teams.name").eq("Core"))
        .order_by_desc(User::name)
        .find_many()
        .await
        .unwrap();

    assert_eq!(names(&users), ["Lima", "Ana"]);
    assert_eq!(users[0].id, 3);

    let without_team = User::query()
        .left_join("teams", col("teams.id").eq(User::team_id))
        .filter(col("teams.id").is_null())
        .find_many()
        .await
        .unwrap();

    assert_eq!(names(&without_team), ["Caio"]);

    Database::raw("INSERT INTO teams (name) VALUES ('Support')")
        .execute()
        .await
        .unwrap();

    let right = || User::query().right_join("teams", col("teams.id").eq(User::team_id));
    let error = right().find_many().await.unwrap_err().to_string();

    assert_eq!(right().count().await.unwrap(), 4);
    assert!(error.contains("a row of the join has no User"), "{error}");
}

#[tokio::test]
async fn the_order_the_limit_and_the_conditions_of_the_code() {
    setup().await;

    let page = User::query()
        .order_by(User::name)
        .offset(1)
        .limit(2)
        .find_many();
    let latest = User::query().latest(User::id).limit(1).find_many();
    let nulls = User::query()
        .order_by(User::age)
        .nulls_first()
        .limit(1)
        .find_many();
    let only_admins = true;
    let admins = User::query()
        .when(only_admins, |query| query.filter(User::admin.eq(true)))
        .when_some(None::<u64>, |query, limit| query.limit(limit))
        .find_many();

    assert_eq!(names(&page.await.unwrap()), ["Bia", "Caio"]);
    assert_eq!(names(&latest.await.unwrap()), ["Caio"]);
    assert_eq!(names(&nulls.await.unwrap()), ["Caio"]);
    assert_eq!(names(&admins.await.unwrap()), ["Ana"]);
}

#[tokio::test]
async fn the_aggregates_take_typed_columns() {
    setup().await;

    let query = User::query;

    assert_eq!(query().count().await.unwrap(), 4);
    assert_eq!(query().count_column(User::age).await.unwrap(), 3);
    assert_eq!(query().count_distinct(User::team_id).await.unwrap(), 2);
    assert_eq!(query().sum::<i64>(User::age).await.unwrap(), Some(92));
    assert_eq!(
        query().sum_distinct::<i64>(User::age).await.unwrap(),
        Some(92)
    );
    assert_eq!(query().min::<i32>(User::age).await.unwrap(), Some(17));
    assert_eq!(query().max::<i32>(User::age).await.unwrap(), Some(45));
    assert_eq!(
        query()
            .filter(User::team_id.eq(1))
            .avg(User::age)
            .await
            .unwrap(),
        Some(37.5)
    );
    assert_eq!(
        query().avg_distinct(User::team_id).await.unwrap(),
        Some(1.5)
    );
}

#[tokio::test]
async fn the_pages_and_the_chunks_are_of_models() {
    setup().await;

    let page = User::query()
        .order_by(User::id)
        .paginate(1, 2)
        .await
        .unwrap();

    assert_eq!(names(&page.data), ["Lima", "Caio"]);
    assert_eq!(page.meta.total_items, Some(4));

    let first = User::query()
        .order_by(User::id)
        .cursor_paginate(3)
        .await
        .unwrap();
    let cursor = first.meta.next_cursor.clone();
    let next = User::query()
        .order_by(User::id)
        .cursor_paginate(3)
        .cursor(cursor)
        .await
        .unwrap();

    assert_eq!(names(&first.data), ["Ana", "Bia", "Lima"]);
    assert_eq!(names(&next.data), ["Caio"]);

    let chunks: Vec<Vec<User>> = User::query().chunk_by_id(3).try_collect().await.unwrap();
    let desc: Vec<User> = User::query()
        .lazy_by_id_desc(3)
        .try_collect()
        .await
        .unwrap();

    assert_eq!(chunks.iter().map(Vec::len).collect::<Vec<_>>(), [3, 1]);
    assert_eq!(names(&desc), ["Caio", "Lima", "Bia", "Ana"]);

    let lazy: Vec<User> = User::query()
        .filter(User::age.ge(18))
        .lazy_by_id(1)
        .try_collect()
        .await
        .unwrap();
    let chunks_desc: Vec<Vec<User>> = User::query()
        .chunk_by_id_desc(2)
        .try_collect()
        .await
        .unwrap();

    assert_eq!(names(&lazy), ["Ana", "Lima"]);
    assert_eq!(names(&chunks_desc[0]), ["Caio", "Lima"]);
}

#[tokio::test]
async fn the_key_may_be_a_text_or_a_uuid() {
    setup().await;

    run(&[
        "CREATE TEMP TABLE pages (slug text PRIMARY KEY, title text NOT NULL)",
        "CREATE TEMP TABLE tokens (id uuid PRIMARY KEY, user_id bigint NOT NULL)",
        "INSERT INTO pages VALUES ('about', 'About us'), ('terms', 'Terms')",
        "INSERT INTO tokens VALUES ('0196b4a0-0000-7000-8000-000000000001', 1)",
    ])
    .await;

    let slug = String::from("terms");
    let token: Uuid = "0196b4a0-0000-7000-8000-000000000001".parse().unwrap();

    assert_eq!(
        Page::find("about").await.unwrap().unwrap().title,
        "About us"
    );
    assert_eq!(Page::find(&slug).await.unwrap().unwrap().title, "Terms");
    assert_eq!(Page::find_many(["about", "terms"]).await.unwrap().len(), 2);

    let keys: Vec<i64> = vec![1, 2];

    assert_eq!(User::find_many(&keys).await.unwrap().len(), 2);
    assert_eq!(User::find(&keys[0]).await.unwrap().unwrap().name, "Ana");
    assert_eq!(Token::find(token).await.unwrap().unwrap().user_id, 1);
    assert_eq!(Token::find(&token).await.unwrap().unwrap().user_id, 1);
}

#[tokio::test]
async fn a_model_runs_on_its_connection_and_in_a_transaction_of_it() {
    setup().await;
    Config::set(
        "database.connections.archive",
        ConnectionConfig::postgres().url(URL.into()),
    )
    .unwrap();

    let archive = Database::connection("archive").unwrap();

    for statement in [
        "CREATE TEMP TABLE users (id bigserial PRIMARY KEY, name text NOT NULL)",
        "INSERT INTO users (name) VALUES ('Rui')",
    ] {
        archive.raw(statement).execute().await.unwrap();
    }

    assert_eq!(ArchivedUser::find(1).await.unwrap().unwrap().name, "Rui");

    let trx = Database::start_transaction().await.unwrap();
    let locked = User::query()
        .filter(User::id.eq(1))
        .transaction(&trx)
        .for_update()
        .find();

    assert_eq!(locked.await.unwrap().unwrap().name, "Ana");

    let other = archive.start_transaction().await.unwrap();
    let error = User::query()
        .transaction(&other)
        .find_many()
        .await
        .unwrap_err();

    assert!(
        error
            .to_string()
            .contains("the transaction is of the connection `archive`")
    );
    trx.commit().await.unwrap();
}

#[tokio::test]
async fn to_sql_selects_the_columns_of_the_model_with_their_table() {
    setup().await;

    let statement = User::query()
        .filter(User::admin.eq(true))
        .order_by(User::name)
        .to_sql()
        .unwrap();

    assert_eq!(
        statement.sql(),
        r#"SELECT "users"."id", "users"."name", "users"."email", "users"."age", "users"."is_admin", "users"."team_id" FROM "users" WHERE "users"."is_admin" = $1 ORDER BY "users"."name" ASC"#
    );
}
