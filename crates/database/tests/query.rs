//! The query builder against PostgreSQL: `Database::table(..)`, its conditions and its
//! reads.

#![cfg(feature = "postgres")]
#![allow(clippy::unwrap_used)]

mod common;

use athenna_database::prelude::*;
use common::{setup, table};
use serde::Deserialize;

#[derive(Debug, Deserialize, PartialEq)]
struct User {
    id: i32,
    name: String,
    age: Option<i32>,
}

/// A table of users: Ana 30, Bia 17, Lima 45 without an email, Caio without an age.
async fn users() -> String {
    setup();

    let table = table(
        "id serial PRIMARY KEY, name text NOT NULL, age int, email text, \
         created_at timestamptz NOT NULL DEFAULT now()",
    )
    .await;

    Database::raw(RawSql::unchecked(format!(
        "INSERT INTO {table} (name, age, email, created_at) VALUES \
         ('Ana', 30, 'ana@example.com', '2025-01-01'), \
         ('Bia', 17, 'bia@example.com', '2025-02-01'), \
         ('Lima', 45, NULL, '2025-03-01'), \
         ('Caio', NULL, 'caio_50%@example.com', '2025-04-01')"
    )))
    .execute()
    .await
    .unwrap();

    table
}

async fn names(query: QueryBuilder) -> Vec<String> {
    query.order_by("id").pluck_many("name").await.unwrap()
}

#[tokio::test]
async fn find_reads_the_first_row_or_none() {
    let table = users().await;

    let ana = Database::table(&table)
        .order_by("id")
        .find()
        .await
        .unwrap()
        .unwrap();
    let nobody = Database::table(&table)
        .filter(col("name").eq("Nobody"))
        .find()
        .await
        .unwrap();

    assert_eq!(ana.get::<String>("name").unwrap(), "Ana");
    assert!(nobody.is_none());

    common::drop(&table).await;
}

#[tokio::test]
async fn the_as_forms_decode_into_a_struct() {
    let table = users().await;

    let lima = Database::table(&table)
        .filter(col("name").eq("Lima"))
        .find_as::<User>()
        .await
        .unwrap();
    let adults = Database::table(&table)
        .select(["id", "name", "age"])
        .filter(col("age").ge(18))
        .order_by("id")
        .find_many_as::<User>()
        .await
        .unwrap();
    let caio: User = Database::table(&table)
        .filter(col("name").eq("Caio"))
        .find_or_fail_as()
        .await
        .unwrap();

    assert_eq!(lima.map(|user| user.age), Some(Some(45)));
    assert_eq!(
        adults
            .iter()
            .map(|user| user.name.as_str())
            .collect::<Vec<_>>(),
        ["Ana", "Lima"]
    );
    assert_eq!(caio.age, None);

    common::drop(&table).await;
}

#[tokio::test]
async fn find_or_fail_reads_the_row_or_is_a_404() {
    let table = users().await;

    let lima = Database::table(&table)
        .filter(col("name").eq("Lima"))
        .find_or_fail()
        .await
        .unwrap();
    let error = Database::table(&table)
        .filter(col("id").eq(999))
        .find_or_fail()
        .await
        .unwrap_err();

    assert_eq!(lima.get::<i32>("age").unwrap(), 45);
    assert!(matches!(error, DatabaseError::NotFoundData { .. }));
    assert_eq!(athenna_common::Exception::from(error).status, 404);

    common::drop(&table).await;
}

#[tokio::test]
async fn find_or_runs_the_function_only_when_no_row_matches() {
    let table = users().await;

    let found = Database::table(&table)
        .filter(col("name").eq("Bia"))
        .find_or(async || panic!("Bia exists"))
        .await
        .unwrap();
    let fallback = Database::table(&table)
        .filter(col("name").eq("Nobody"))
        .find_or(async || {
            Database::table(&table)
                .filter(col("name").eq("Ana"))
                .find_or_fail()
                .await
        })
        .await
        .unwrap();

    assert_eq!(found.get::<String>("name").unwrap(), "Bia");
    assert_eq!(fallback.get::<String>("name").unwrap(), "Ana");

    common::drop(&table).await;
}

#[tokio::test]
async fn find_many_reads_every_row_or_none() {
    let table = users().await;

    let all = Database::table(&table).find_many().await.unwrap();
    let none = Database::table(&table)
        .filter(col("age").gt(100))
        .find_many()
        .await
        .unwrap();

    assert_eq!(all.len(), 4);
    assert!(none.is_empty());

    common::drop(&table).await;
}

#[tokio::test]
async fn exists_tells_whether_a_row_matches() {
    let table = users().await;

    let some = Database::table(&table).filter(col("age").lt(18)).exists();
    let none = Database::table(&table).filter(col("age").gt(100)).exists();

    assert!(some.await.unwrap());
    assert!(!none.await.unwrap());

    common::drop(&table).await;
}

#[tokio::test]
async fn pluck_reads_one_column_of_one_row_or_of_each() {
    let table = users().await;

    let email: Option<String> = Database::table(&table)
        .filter(col("name").eq("Ana"))
        .pluck("email")
        .await
        .unwrap();
    let missing: Option<String> = Database::table(&table)
        .filter(col("name").eq("Nobody"))
        .pluck("email")
        .await
        .unwrap();
    let null: Option<Option<String>> = Database::table(&table)
        .filter(col("name").eq("Lima"))
        .pluck("email")
        .await
        .unwrap();
    let ages: Vec<Option<i32>> = Database::table(&table)
        .order_by("id")
        .pluck_many("age")
        .await
        .unwrap();

    assert_eq!(email.as_deref(), Some("ana@example.com"));
    assert_eq!(missing, None);
    assert_eq!(null, Some(None));
    assert_eq!(ages, [Some(30), Some(17), Some(45), None]);

    common::drop(&table).await;
}

#[tokio::test]
async fn select_reads_only_its_columns() {
    let table = users().await;

    let some = Database::table(&table)
        .select(["name", "age as years"])
        .select_raw(raw("age * ? AS double").bind(2))
        .filter(col("name").eq("Ana"))
        .find_or_fail()
        .await
        .unwrap();
    let every = Database::table(format!("{table} as u"))
        .select(["u.*"])
        .order_by("u.id")
        .find_or_fail()
        .await
        .unwrap();

    assert_eq!(
        some.columns().collect::<Vec<_>>(),
        ["name", "years", "double"]
    );
    assert_eq!(some.get::<i32>("double").unwrap(), 60);
    assert_eq!(every.columns().count(), 5);

    common::drop(&table).await;
}

#[tokio::test]
async fn from_and_from_raw_change_what_the_query_reads() {
    let table = users().await;

    let other = Database::table("nothing")
        .from(&table)
        .filter(col("name").eq("Bia"))
        .find_or_fail()
        .await
        .unwrap();
    let series: Vec<i32> = Database::table("nothing")
        .from_raw(raw("generate_series(1, ?) AS n").bind(3))
        .order_by("n")
        .pluck_many("n")
        .await
        .unwrap();

    assert_eq!(other.get::<i32>("age").unwrap(), 17);
    assert_eq!(series, [1, 2, 3]);

    common::drop(&table).await;
}

#[tokio::test]
async fn comparisons_filter_the_rows() {
    let table = users().await;
    let query = || Database::table(&table);

    assert_eq!(names(query().filter(col("age").eq(30))).await, ["Ana"]);
    assert_eq!(
        names(query().filter(col("age").ne(30))).await,
        ["Bia", "Lima"]
    );
    assert_eq!(names(query().filter(col("age").gt(30))).await, ["Lima"]);
    assert_eq!(
        names(query().filter(col("age").ge(30))).await,
        ["Ana", "Lima"]
    );
    assert_eq!(names(query().filter(col("age").lt(30))).await, ["Bia"]);
    assert_eq!(
        names(query().filter(col("age").le(30))).await,
        ["Ana", "Bia"]
    );
    assert_eq!(
        names(query().filter(col("age").eq(None::<i32>))).await,
        ["Caio"]
    );
    assert_eq!(
        names(query().filter(col("email").ne(None::<String>))).await,
        ["Ana", "Bia", "Caio"]
    );

    common::drop(&table).await;
}

#[tokio::test]
async fn conditions_combine_with_and_or_and_not() {
    let table = users().await;
    let query = || Database::table(&table);

    assert_eq!(
        names(query().filter(col("age").ge(18) & col("email").is_not_null())).await,
        ["Ana"]
    );
    assert_eq!(
        names(query().filter(col("name").eq("Bia") | col("age").gt(40))).await,
        ["Bia", "Lima"]
    );
    assert_eq!(
        names(
            query()
                .filter(col("age").is_not_null())
                .filter(!(col("name").eq("Ana") | col("name").eq("Bia")))
        )
        .await,
        ["Lima"]
    );

    common::drop(&table).await;
}

#[tokio::test]
async fn like_and_the_text_helpers_match_patterns() {
    let table = users().await;
    let query = || Database::table(&table);

    assert_eq!(
        names(query().filter(col("name").like("_ia"))).await,
        ["Bia"]
    );
    assert!(
        names(query().filter(col("name").like("ana")))
            .await
            .is_empty()
    );
    assert_eq!(
        names(query().filter(col("name").ilike("ANA"))).await,
        ["Ana"]
    );
    assert_eq!(
        names(query().filter(col("name").starts_with("li"))).await,
        ["Lima"]
    );
    assert_eq!(
        names(query().filter(col("email").ends_with("@EXAMPLE.com"))).await,
        ["Ana", "Bia", "Caio"]
    );
    // `%` and `_` of the text are only themselves.
    assert_eq!(
        names(query().filter(col("email").contains("_50%"))).await,
        ["Caio"]
    );
    assert!(
        names(query().filter(col("email").contains("a_a")))
            .await
            .is_empty()
    );

    common::drop(&table).await;
}

#[tokio::test]
async fn lists_ranges_and_nulls_filter_the_rows() {
    let table = users().await;
    let query = || Database::table(&table);
    let none: Vec<i32> = Vec::new();

    assert_eq!(
        names(query().filter(col("age").is_in([17, 45]))).await,
        ["Bia", "Lima"]
    );
    assert_eq!(
        names(query().filter(col("age").is_not_in(vec![17, 45]))).await,
        ["Ana"]
    );
    assert!(
        names(query().filter(col("age").is_in(none.clone())))
            .await
            .is_empty()
    );
    // An empty list leaves out no row, not even one whose column is `NULL`.
    assert_eq!(
        names(query().filter(col("age").is_not_in(none)))
            .await
            .len(),
        4
    );
    assert_eq!(
        names(query().filter(col("age").between(17, 30))).await,
        ["Ana", "Bia"]
    );
    assert_eq!(
        names(query().filter(col("age").not_between(17, 30))).await,
        ["Lima"]
    );
    assert_eq!(
        names(query().filter(col("email").is_null())).await,
        ["Lima"]
    );
    assert_eq!(
        names(query().filter(col("age").is_not_null())).await.len(),
        3
    );
    assert_eq!(
        names(query().filter(col("name").is_in(["Ana", "Caio"]))).await,
        ["Ana", "Caio"]
    );
    // `serde` writes a list of `u8` as bytes.
    assert_eq!(
        names(query().filter(col("age").is_in(vec![17_u8, 45]))).await,
        ["Bia", "Lima"]
    );

    common::drop(&table).await;
}

#[tokio::test]
async fn subqueries_and_exists_read_other_tables() {
    let users = users().await;
    let orders = table("id serial PRIMARY KEY, user_id int NOT NULL, total int NOT NULL").await;

    Database::raw(RawSql::unchecked(format!(
        "INSERT INTO {orders} (user_id, total) VALUES (1, 100), (1, 50), (3, 10)"
    )))
    .execute()
    .await
    .unwrap();

    let buyers = Database::table(&orders)
        .select(["user_id"])
        .filter(col("total").ge(50));
    let placed = Database::table(&orders)
        .filter(col(format!("{orders}.user_id")).eq(col(format!("{users}.id"))));

    assert_eq!(
        names(Database::table(&users).filter(col("id").is_in(buyers))).await,
        ["Ana"]
    );
    assert_eq!(
        names(Database::table(&users).filter(exists(placed.clone()))).await,
        ["Ana", "Lima"]
    );
    assert_eq!(
        names(Database::table(&users).filter(!exists(placed))).await,
        ["Bia", "Caio"]
    );

    common::drop(&orders).await;
    common::drop(&users).await;
}

#[tokio::test]
async fn every_condition_combines_with_or() {
    let users = users().await;
    let orders = table("id serial PRIMARY KEY, user_id int NOT NULL").await;

    Database::raw(RawSql::unchecked(format!(
        "INSERT INTO {orders} (user_id) VALUES (2)"
    )))
    .execute()
    .await
    .unwrap();

    let query = || Database::table(&users);
    let ana = || col("name").eq("Ana");
    let placed = || {
        Database::table(&orders)
            .filter(col(format!("{orders}.user_id")).eq(col(format!("{users}.id"))))
    };

    assert_eq!(
        names(query().filter(ana() | !col("age").ge(18))).await,
        ["Ana", "Bia"]
    );
    assert_eq!(
        names(query().filter(ana() | exists(placed()))).await,
        ["Ana", "Bia"]
    );
    assert_eq!(
        names(query().filter(ana() | !exists(placed()))).await,
        ["Ana", "Lima", "Caio"]
    );
    assert_eq!(
        names(query().filter(ana() | col("name").like("L%"))).await,
        ["Ana", "Lima"]
    );
    assert_eq!(
        names(query().filter(ana() | col("name").ilike("c%"))).await,
        ["Ana", "Caio"]
    );
    assert_eq!(
        names(query().filter(ana() | col("age").is_in([45]))).await,
        ["Ana", "Lima"]
    );
    assert_eq!(
        names(query().filter(ana() | col("age").is_not_in([30, 45]))).await,
        ["Ana", "Bia"]
    );
    assert_eq!(
        names(query().filter(ana() | col("age").between(40, 50))).await,
        ["Ana", "Lima"]
    );
    assert_eq!(
        names(query().filter(ana() | col("age").not_between(18, 50))).await,
        ["Ana", "Bia"]
    );
    assert_eq!(
        names(query().filter(ana() | col("age").is_null())).await,
        ["Ana", "Caio"]
    );
    assert_eq!(
        names(query().filter(ana() | col("email").is_not_null())).await,
        ["Ana", "Bia", "Caio"]
    );
    assert_eq!(
        names(query().filter(ana() | !raw("age > ?").bind(20))).await,
        ["Ana", "Bia"]
    );

    common::drop(&orders).await;
    common::drop(&users).await;
}

#[tokio::test]
async fn raw_conditions_bind_their_values() {
    let table = users().await;

    assert_eq!(
        names(
            Database::table(&table)
                .filter(raw("age * ? > ?").bind(2).bind(80) | col("name").eq("Bia"))
        )
        .await,
        ["Bia", "Lima"]
    );

    common::drop(&table).await;
}

#[tokio::test]
async fn if_some_and_when_skip_what_has_no_value() {
    let table = users().await;
    let role: Option<String> = None;
    let name = Some("a");

    let found = names(
        Database::table(&table)
            .filter(col("role").eq_if_some(role))
            .filter(col("name").contains_if_some(name))
            .when(false, |query| query.filter(col("age").gt(100)))
            .when_some(Some(18), |query, age| query.filter(col("age").ge(age))),
    )
    .await;

    assert_eq!(found, ["Ana", "Lima"]);

    common::drop(&table).await;
}

#[tokio::test]
async fn orders_sort_the_rows_with_their_nulls() {
    let table = users().await;
    let query = || Database::table(&table);
    let sorted =
        async |query: QueryBuilder| -> Vec<String> { query.pluck_many("name").await.unwrap() };

    assert_eq!(
        sorted(query().order_by("age")).await,
        ["Bia", "Ana", "Lima", "Caio"]
    );
    assert_eq!(
        sorted(query().order_by("age").nulls_first()).await,
        ["Caio", "Bia", "Ana", "Lima"]
    );
    assert_eq!(
        sorted(query().order_by_desc("age")).await,
        ["Caio", "Lima", "Ana", "Bia"]
    );
    assert_eq!(
        sorted(query().order_by_desc("age").nulls_last()).await,
        ["Lima", "Ana", "Bia", "Caio"]
    );
    assert_eq!(
        sorted(query().order_by_raw("length(name) DESC, name")).await,
        ["Caio", "Lima", "Ana", "Bia"]
    );
    assert_eq!(
        sorted(query().latest("created_at")).await,
        ["Caio", "Lima", "Bia", "Ana"]
    );
    assert_eq!(
        sorted(query().oldest("created_at")).await,
        ["Ana", "Bia", "Lima", "Caio"]
    );

    common::drop(&table).await;
}

#[tokio::test]
async fn limit_and_offset_take_a_page() {
    let table = users().await;

    let page = names(Database::table(&table).order_by("id").offset(1).limit(2)).await;

    assert_eq!(page, ["Bia", "Lima"]);

    common::drop(&table).await;
}

#[tokio::test]
async fn a_name_that_is_not_a_name_fails_before_the_database() {
    let table = users().await;

    let error = Database::table(format!("{table}; DROP TABLE {table}"))
        .find_many()
        .await
        .unwrap_err();

    assert!(matches!(error, DatabaseError::InvalidSql { .. }));
    assert!(Database::has_table(&table).await.unwrap());

    common::drop(&table).await;
}

#[tokio::test]
async fn a_table_of_a_transaction_sees_its_writes_until_the_rollback() {
    let table = users().await;
    let trx = Database::start_transaction().await.unwrap();

    trx.raw(RawSql::unchecked(format!("DELETE FROM {table}")))
        .execute()
        .await
        .unwrap();

    let inside = trx.table(&table).find_many().await.unwrap();
    let outside = Database::connection("postgres")
        .unwrap()
        .table(&table)
        .exists()
        .await
        .unwrap();

    trx.rollback().await.unwrap();

    assert!(inside.is_empty());
    assert!(outside);
    assert_eq!(Database::table(&table).find_many().await.unwrap().len(), 4);

    common::drop(&table).await;
}

#[tokio::test]
async fn a_table_inside_a_transaction_function_joins_it() {
    let table = users().await;

    let failed = Database::transaction(async || {
        Database::raw(RawSql::unchecked(format!(
            "DELETE FROM {table} WHERE name = 'Ana'"
        )))
        .execute()
        .await?;

        let inside = Database::table(&table).find_many().await?;

        assert_eq!(inside.len(), 3);

        Err::<(), DatabaseError>(DatabaseError::NotFoundData {
            connection: "postgres".into(),
        })
    })
    .await;

    assert!(failed.is_err());
    assert_eq!(Database::table(&table).find_many().await.unwrap().len(), 4);

    common::drop(&table).await;
}
