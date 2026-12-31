//! The raw SQL of the driver `postgres`: values, types, errors and helpers.

#![cfg(feature = "postgres")]
#![allow(clippy::unwrap_used)]

mod common;

use std::time::Duration;

use athenna_common::Exception;
use athenna_database::prelude::*;
use athenna_database::{DriverFactory, PostgresDriver};
use common::{drop, setup, setup_with, table, unique};
use serde::Deserialize;
use serde_json::{Value, json};

#[tokio::test]
async fn the_pool_opens_on_the_first_query() {
    setup();

    assert!(!Database::is_connected());
    assert_eq!(
        Database::raw("SELECT 1 AS one")
            .scalar::<i32>()
            .await
            .unwrap(),
        1
    );
    assert!(Database::is_connected());

    Database::connect().await.unwrap();
    Database::close().await.unwrap();
    Database::close().await.unwrap();
    assert!(!Database::is_connected());

    // The next query opens it again.
    assert_eq!(Database::raw("SELECT 2").scalar::<i32>().await.unwrap(), 2);
}

#[tokio::test]
async fn texts_take_the_type_of_their_column() {
    setup();
    Database::raw("DO $$ BEGIN CREATE TYPE athenna_mood AS ENUM ('happy', 'sad'); EXCEPTION WHEN duplicate_object THEN NULL; END $$")
        .execute()
        .await
        .unwrap();

    let table = table(
        "id uuid PRIMARY KEY, mood athenna_mood, born date, at timestamptz, local timestamp, \
         wakes time, active bool, meta jsonb, price numeric, tags text[], ip inet, wait interval, \
         avatar bytea, visits int8, score float8, note text",
    )
    .await;
    let id = "0194d4d6-6f6c-7cc4-9a43-6b0b1bdb2f50";

    Database::raw(RawSql::unchecked(format!(
        "INSERT INTO {table} VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
    )))
    .bind(id)
    .bind("happy")
    .bind("2024-02-29")
    .bind("2024-02-29T10:20:30-03:00")
    .bind("2024-02-29 10:20:30")
    .bind("07:30:00")
    .bind("true")
    .bind(r#"{"plan":"pro"}"#)
    .bind("123456789.123456789012345678901234567890")
    .bind(["a", "b"])
    .bind("192.168.0.1")
    .bind("P1DT2H")
    .bind("aGVsbG8=")
    .bind("9007199254740993")
    .bind(1.5)
    .bind(None::<String>)
    .execute()
    .await
    .unwrap();

    let row = Database::raw(RawSql::unchecked(format!(
        "SELECT * FROM {table} WHERE id = ?"
    )))
    .bind(id)
    .fetch_one()
    .await
    .unwrap();

    assert_eq!(
        row.into_json(),
        json!({
            "id": id,
            "mood": "happy",
            "born": "2024-02-29",
            "at": "2024-02-29T13:20:30Z",
            "local": "2024-02-29T10:20:30",
            "wakes": "07:30:00",
            "active": true,
            "meta": { "plan": "pro" },
            "price": "123456789.123456789012345678901234567890",
            "tags": ["a", "b"],
            "ip": "192.168.0.1",
            "wait": "P1DT2H",
            "avatar": "aGVsbG8=",
            "visits": 9007199254740993_i64,
            "score": 1.5,
            "note": null,
        })
    );

    drop(&table).await;
}

#[tokio::test]
async fn a_json_value_is_kept_as_it_is_and_a_text_as_json() {
    setup();

    let table = table("meta jsonb").await;
    let insert = RawSql::unchecked(format!("INSERT INTO {table} VALUES (?)"));

    Database::raw(insert.clone())
        .bind(json!({ "a": 1 }))
        .execute()
        .await
        .unwrap();
    Database::raw(insert.clone())
        .bind(r#"{"b":2}"#)
        .execute()
        .await
        .unwrap();

    let error = Database::raw(insert)
        .bind("hello")
        .execute()
        .await
        .unwrap_err();
    let metas: Vec<Value> = Database::raw(RawSql::unchecked(format!("SELECT meta FROM {table}")))
        .fetch_all()
        .await
        .unwrap()
        .into_iter()
        .map(|row| row["meta"].clone())
        .collect();

    assert_eq!(metas, [json!({ "a": 1 }), json!({ "b": 2 })]);
    assert_eq!(error.to_string(), "the 1st value is not a `jsonb`");

    drop(&table).await;
}

#[tokio::test]
async fn numeric_keeps_every_digit_both_ways() {
    setup();

    let values: Vec<String> = Database::raw(
        "SELECT ?::numeric AS a, 1e40::numeric AS b, 'NaN'::numeric AS c, ?::numeric AS d",
    )
    .bind("0.1234567890123456789012345678901234567890")
    .bind("-1e40")
    .fetch_one()
    .await
    .unwrap()
    .into_json()
    .as_object()
    .unwrap()
    .values()
    .map(|value| value.as_str().unwrap_or_default().to_string())
    .collect();

    assert_eq!(
        values,
        [
            "0.1234567890123456789012345678901234567890",
            "10000000000000000000000000000000000000000",
            "NaN",
            "-10000000000000000000000000000000000000000",
        ]
    );
}

#[tokio::test]
async fn a_list_binds_to_any() {
    setup();

    let table = table("id uuid").await;
    let ids = [
        "0194d4d6-6f6c-7cc4-9a43-6b0b1bdb2f50",
        "0194d4d6-6f6c-7cc4-9a43-6b0b1bdb2f51",
    ];

    for id in ids {
        Database::raw(RawSql::unchecked(format!("INSERT INTO {table} VALUES (?)")))
            .bind(id)
            .execute()
            .await
            .unwrap();
    }

    let found: i64 = Database::raw(RawSql::unchecked(format!(
        "SELECT count(*) FROM {table} WHERE id = ANY(?)"
    )))
    .bind(ids)
    .scalar()
    .await
    .unwrap();

    assert_eq!(found, 2);

    drop(&table).await;
}

#[tokio::test]
async fn a_value_that_does_not_fit_fails_without_showing_it() {
    setup();

    let error = Database::raw("SELECT ?::int AS number, ?::text AS name")
        .bind("not-a-number-secret")
        .bind("x")
        .fetch_all()
        .await
        .unwrap_err();
    let exception = Exception::from(error.clone());

    assert_eq!(error.to_string(), "the 1st value is not a `int4`");
    assert_eq!(exception.code, "E_INVALID_VALUE");
    assert_eq!(exception.status, 422);
    assert!(!format!("{error:?}").contains("secret"));
}

#[tokio::test]
async fn a_type_without_a_conversion_fails_and_says_to_cast_it() {
    setup();

    let error = Database::raw("SELECT point(1, 2) AS place")
        .fetch_all()
        .await
        .unwrap_err();
    let exception = Exception::from(error.clone());

    assert_eq!(
        error.to_string(),
        r#"the type `point` of the column "place" is not supported"#
    );
    assert_eq!(exception.code, "E_UNSUPPORTED_TYPE");

    let place: String = Database::raw("SELECT point(1, 2)::text")
        .scalar()
        .await
        .unwrap();

    assert_eq!(place, "(1,2)");
}

#[tokio::test]
async fn names_are_quoted_and_the_question_mark_of_jsonb_works_with_numbers() {
    setup();

    let table = table("meta jsonb").await;

    Database::raw("INSERT INTO ?? VALUES (?)")
        .bind(&table)
        .bind(json!({ "vip": true }))
        .execute()
        .await
        .unwrap();

    let vips: i64 = Database::raw(RawSql::unchecked(format!(
        "SELECT count(*) FROM {table} WHERE meta ? $1"
    )))
    .bind("vip")
    .scalar()
    .await
    .unwrap();

    assert_eq!(vips, 1);

    drop(&table).await;
}

#[tokio::test]
async fn violations_become_exceptions_without_the_values() {
    setup();

    let parents = table("id int PRIMARY KEY").await;
    let users = table(&format!(
        "id int PRIMARY KEY, email text UNIQUE NOT NULL, age int CHECK (age >= 0), \
         parent int REFERENCES {parents}(id)"
    ))
    .await;
    let insert = RawSql::unchecked(format!("INSERT INTO {users} VALUES (?, ?, ?, ?)"));

    Database::raw(insert.clone())
        .bind(1)
        .bind("ana@example.com")
        .bind(30)
        .bind(None::<i32>)
        .execute()
        .await
        .unwrap();

    let unique = Database::raw(insert.clone())
        .bind(2)
        .bind("ana@example.com")
        .bind(30)
        .bind(None::<i32>)
        .execute()
        .await
        .unwrap_err();
    let not_null = Database::raw(insert.clone())
        .bind(3)
        .bind(None::<String>)
        .bind(30)
        .bind(None::<i32>)
        .execute()
        .await
        .unwrap_err();
    let check = Database::raw(insert.clone())
        .bind(4)
        .bind("lima@example.com")
        .bind(-1)
        .bind(None::<i32>)
        .execute()
        .await
        .unwrap_err();
    let foreign = Database::raw(insert)
        .bind(5)
        .bind("bia@example.com")
        .bind(20)
        .bind(99)
        .execute()
        .await
        .unwrap_err();

    assert_eq!(
        unique,
        DatabaseError::UniqueViolation {
            table: Some(users.clone()),
            columns: vec!["email".into()],
            constraint: Some(format!("{users}_email_key")),
        }
    );
    assert_eq!(Exception::from(unique.clone()).status, 409);
    assert!(!unique.to_string().contains("ana@example.com"));
    assert_eq!(
        not_null,
        DatabaseError::NotNullViolation {
            table: Some(users.clone()),
            column: Some("email".into()),
        }
    );
    assert_eq!(
        check,
        DatabaseError::CheckViolation {
            table: Some(users.clone()),
            constraint: Some(format!("{users}_age_check")),
        }
    );
    assert_eq!(
        foreign,
        DatabaseError::ForeignKeyViolation {
            table: Some(users.clone()),
            column: Some("parent".into()),
            constraint: Some(format!("{users}_parent_fkey")),
        }
    );

    drop(&users).await;
    drop(&parents).await;
}

#[tokio::test]
async fn other_errors_keep_their_code_and_lose_the_values() {
    setup();

    let syntax = Database::raw("SELEC 1").execute().await.unwrap_err();
    let invalid = Database::raw("SELECT 'secret-value'::int")
        .execute()
        .await
        .unwrap_err();

    assert!(matches!(&syntax, DatabaseError::Query { code: Some(code), .. } if code == "42601"));
    assert!(matches!(&invalid, DatabaseError::Query { code: Some(code), .. } if code == "22P02"));
    assert_eq!(
        invalid.to_string(),
        "the query failed: invalid input syntax for type integer"
    );
}

#[tokio::test]
async fn a_slow_query_fails_with_the_statement_timeout() {
    setup_with(ConnectionConfig::postgres().statement_timeout(Duration::from_millis(100)));

    let error = Database::raw("SELECT pg_sleep(1)")
        .execute()
        .await
        .unwrap_err();

    assert_eq!(Exception::from(error).code, "E_QUERY_TIMEOUT");
}

#[tokio::test]
async fn the_types_are_asked_again_after_a_column_changes() {
    setup_with(ConnectionConfig::postgres().pool(1, 1));

    let table = table("id text").await;
    let select = RawSql::unchecked(format!("SELECT count(*) FROM {table} WHERE id = ?"));

    Database::raw(select.clone())
        .bind("a")
        .scalar::<i64>()
        .await
        .unwrap();
    Database::raw(RawSql::unchecked(format!(
        "ALTER TABLE {table} ALTER COLUMN id TYPE uuid USING NULL"
    )))
    .execute()
    .await
    .unwrap();

    let found: i64 = Database::raw(select)
        .bind("0194d4d6-6f6c-7cc4-9a43-6b0b1bdb2f50")
        .scalar()
        .await
        .unwrap();

    assert_eq!(found, 0);

    drop(&table).await;
}

#[derive(Debug, PartialEq, Deserialize)]
struct User {
    id: i32,
    name: String,
}

#[tokio::test]
async fn rows_convert_to_types_and_one_row_may_be_missing() {
    setup();

    let table = table("id int, name text").await;

    Database::raw(RawSql::unchecked(format!(
        "INSERT INTO {table} VALUES (1, 'Ana'), (2, 'Lima')"
    )))
    .execute()
    .await
    .unwrap();

    let select = RawSql::unchecked(format!("SELECT * FROM {table} WHERE id = ?"));
    let users: Vec<User> = Database::raw(RawSql::unchecked(format!(
        "SELECT * FROM {table} ORDER BY id"
    )))
    .fetch_all_as()
    .await
    .unwrap();
    let missing = Database::raw(select.clone())
        .bind(3)
        .fetch_one()
        .await
        .unwrap_err();
    let optional: Option<User> = Database::raw(select)
        .bind(3)
        .fetch_optional_as()
        .await
        .unwrap();

    assert_eq!(
        users,
        [
            User {
                id: 1,
                name: "Ana".into()
            },
            User {
                id: 2,
                name: "Lima".into()
            }
        ]
    );
    assert_eq!(Exception::from(missing).status, 404);
    assert_eq!(optional, None);

    drop(&table).await;
}

#[tokio::test]
async fn the_values_must_match_the_placeholders() {
    setup();

    let error = Database::raw("SELECT ?, ?")
        .bind(1)
        .fetch_all()
        .await
        .unwrap_err();

    assert_eq!(
        error.to_string(),
        "the query has 2 placeholders and 1 values"
    );
}

#[tokio::test]
async fn the_helpers_answer_about_tables_and_databases() {
    setup();

    let table = table("id int").await;
    let database = unique();

    Database::raw(RawSql::unchecked(format!("INSERT INTO {table} VALUES (1)")))
        .execute()
        .await
        .unwrap();

    assert!(Database::has_table(&table).await.unwrap());
    assert!(Database::get_tables().await.unwrap().contains(&table));

    Database::truncate(&table).await.unwrap();

    let rows: i64 = Database::raw(RawSql::unchecked(format!("SELECT count(*) FROM {table}")))
        .scalar()
        .await
        .unwrap();

    assert_eq!(rows, 0);

    Database::drop_table(&table).await.unwrap();
    assert!(!Database::has_table(&table).await.unwrap());
    assert!(!Database::has_table("missing.table\"").await.unwrap());

    assert_eq!(Database::get_current_database().await.unwrap(), "athenna");
    assert!(!Database::has_database(&database).await.unwrap());

    Database::create_database(&database).await.unwrap();
    Database::create_database(&database).await.unwrap();
    assert!(Database::get_databases().await.unwrap().contains(&database));

    Database::drop_database(&database).await.unwrap();
    Database::drop_database(&database).await.unwrap();
    assert!(!Database::has_database(&database).await.unwrap());
}

#[tokio::test]
async fn behind_a_pooler_no_statement_is_named() {
    setup_with(ConnectionConfig::postgres().pooler(true).pool(1, 1));

    for _ in 0..20 {
        Database::raw("SELECT count(*) FROM pg_class WHERE relname = ?")
            .bind("x")
            .scalar::<i64>()
            .await
            .unwrap();
    }

    let named: i64 = Database::raw("SELECT count(*) FROM pg_prepared_statements WHERE name <> ''")
        .scalar()
        .await
        .unwrap();

    assert_eq!(named, 0);
}

#[tokio::test]
async fn behind_a_pooler_the_timeout_is_set_in_each_transaction() {
    setup_with(
        ConnectionConfig::postgres()
            .pooler(true)
            .statement_timeout(Duration::from_millis(100)),
    );

    let error = Database::raw("SELECT pg_sleep(1)")
        .execute()
        .await
        .unwrap_err();
    let timeout: String = Database::raw("SHOW statement_timeout")
        .scalar()
        .await
        .unwrap();

    assert_eq!(Exception::from(error).code, "E_QUERY_TIMEOUT");
    assert_eq!(timeout, "100ms");
}

#[test]
fn each_runtime_of_tokio_has_its_own_pool() {
    setup();

    for _ in 0..3 {
        let one = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async { Database::raw("SELECT 1").scalar::<i32>().await })
            .unwrap();

        assert_eq!(one, 1);
    }
}

#[tokio::test]
async fn the_password_never_shows() {
    setup();

    let config = ConnectionConfig::postgres()
        .url("postgres://athenna:wrong-secret@127.0.0.1:25432/athenna".into());
    let driver = PostgresDriver::new("postgres", &config).unwrap();

    athenna_config::Config::set("database.connections.wrong", config).unwrap();

    let error = Database::connection("wrong")
        .unwrap()
        .raw("SELECT 1")
        .execute()
        .await
        .unwrap_err();
    let connection = Database::connection("wrong").unwrap();

    assert!(!format!("{driver:?}").contains("secret"));
    assert!(!format!("{connection:?}").contains("secret"));
    assert!(!format!("{error} {error:?}").contains("secret"));
    assert_eq!(Exception::from(error).code, "E_NOT_CONNECTED_ERROR");
    assert!(DriverFactory::available_drivers().contains(&"postgres".to_string()));
}

#[tokio::test]
async fn a_value_that_does_not_convert_is_never_in_the_error() {
    setup();

    let scalar = Database::raw("SELECT 'secret-value' AS v")
        .scalar::<i64>()
        .await
        .unwrap_err();
    let row = Database::raw("SELECT 'secret-value' AS id, 'Ana' AS name")
        .fetch_one_as::<User>()
        .await
        .unwrap_err();
    let range = Database::raw("SELECT '99999999999'::int")
        .execute()
        .await
        .unwrap_err();

    assert_eq!(
        scalar.to_string(),
        r#"the result does not convert to the type asked: the column "v": invalid type, expected i64"#
    );
    assert!(!format!("{row:?}").contains("secret"), "{row:?}");
    assert!(matches!(&range, DatabaseError::Query { code: Some(code), .. } if code == "22003"));
    assert!(!range.to_string().contains("99999999999"), "{range}");
}

#[tokio::test]
async fn behind_a_pooler_a_database_is_created_and_dropped() {
    setup_with(ConnectionConfig::postgres().pooler(true));

    let database = common::unique();

    Database::create_database(&database).await.unwrap();
    assert!(Database::has_database(&database).await.unwrap());

    Database::drop_database(&database).await.unwrap();
    assert!(!Database::has_database(&database).await.unwrap());
}

#[tokio::test]
async fn bytes_and_numbers_that_json_has_not_keep_their_value() {
    setup();

    let bytes = vec![7_u8; 5_000_000];
    let size: i32 = Database::raw("SELECT length(?::bytea)")
        .bind(&bytes)
        .scalar()
        .await
        .unwrap();
    let nan: String = Database::raw("SELECT (?::float8)::text")
        .bind(f64::NAN)
        .scalar()
        .await
        .unwrap();
    let null: bool = Database::raw("SELECT ?::float8 IS NULL")
        .bind(f64::NAN)
        .scalar()
        .await
        .unwrap();

    let read = Database::raw("SELECT 'NaN'::float8 AS a, '-Infinity'::float8 AS b")
        .fetch_one()
        .await
        .unwrap()
        .into_json();

    assert_eq!(size, 5_000_000);
    assert_eq!(nan, "NaN");
    assert!(!null);
    assert_eq!(read, serde_json::json!({ "a": "NaN", "b": "-Infinity" }));
}
