//! The aggregates of the query builder against PostgreSQL: `count`, `sum`, `avg`, `min` and
//! `max`.

#![cfg(feature = "postgres")]
#![allow(clippy::unwrap_used)]

mod common;

use athenna_database::prelude::*;
use common::{setup, table};

/// A table of products: quantities 10, 10, 20 and one without a quantity.
async fn products() -> String {
    setup();

    let table =
        table("id serial PRIMARY KEY, name text NOT NULL, quantity bigint, price numeric(10, 2)")
            .await;

    Database::raw(RawSql::unchecked(format!(
        "INSERT INTO {table} (name, quantity, price) VALUES \
         ('book', 10, 12.50), ('pen', 10, 1.25), ('desk', 20, 300.00), ('lamp', NULL, NULL)"
    )))
    .execute()
    .await
    .unwrap();

    table
}

#[tokio::test]
async fn every_aggregate_of_a_table_without_rows_is_zero_or_none() {
    setup();

    let table = table("id serial PRIMARY KEY, quantity bigint").await;
    let query = || Database::table(&table);

    assert_eq!(query().count().await.unwrap(), 0);
    assert_eq!(query().count_column("quantity").await.unwrap(), 0);
    assert_eq!(query().count_distinct("quantity").await.unwrap(), 0);
    assert_eq!(query().avg("quantity").await.unwrap(), None);
    assert_eq!(query().avg_distinct("quantity").await.unwrap(), None);
    assert_eq!(query().sum::<i64>("quantity").await.unwrap(), None);
    assert_eq!(query().sum_distinct::<i64>("quantity").await.unwrap(), None);
    assert_eq!(query().min::<i64>("quantity").await.unwrap(), None);
    assert_eq!(query().max::<i64>("quantity").await.unwrap(), None);

    common::drop(&table).await;
}

#[tokio::test]
async fn every_aggregate_reads_the_values_of_the_column() {
    let table = products().await;
    let query = || Database::table(&table);

    assert_eq!(query().count().await.unwrap(), 4);
    assert_eq!(query().count_column("quantity").await.unwrap(), 3);
    assert_eq!(query().count_distinct("quantity").await.unwrap(), 2);
    assert_eq!(query().avg_distinct("quantity").await.unwrap(), Some(15.0));
    // PostgreSQL sums a `bigint` as `numeric`, which comes as text.
    assert_eq!(query().sum::<i64>("quantity").await.unwrap(), Some(40));
    assert_eq!(
        query().sum_distinct::<i64>("quantity").await.unwrap(),
        Some(30)
    );
    assert_eq!(query().min::<i64>("quantity").await.unwrap(), Some(10));
    assert_eq!(query().max::<i64>("quantity").await.unwrap(), Some(20));
    assert_eq!(
        query().min::<String>("name").await.unwrap().unwrap(),
        "book"
    );

    let average = query().avg("quantity").await.unwrap().unwrap();

    assert!((average - 40.0 / 3.0).abs() < 1e-9, "{average}");

    common::drop(&table).await;
}

#[tokio::test]
async fn a_sum_with_decimals_is_never_cut_into_an_integer() {
    let table = products().await;
    let query = || Database::table(&table);

    let error = query().sum::<i64>("price").await.unwrap_err();

    assert!(matches!(error, DatabaseError::Decode { .. }), "{error:?}");
    assert_eq!(
        query().sum::<String>("price").await.unwrap().unwrap(),
        "313.75"
    );
    assert_eq!(query().sum::<f64>("price").await.unwrap(), Some(313.75));

    common::drop(&table).await;
}

#[tokio::test]
async fn an_aggregate_leaves_out_the_select_and_the_order_of_the_query() {
    let table = products().await;

    let count = Database::table(&table)
        .select(["name", "price"])
        .order_by("name")
        .count()
        .await
        .unwrap();
    let total: Option<i64> = Database::table(&table)
        .select(["*"])
        .order_by_desc("price")
        .sum("quantity")
        .await
        .unwrap();

    assert_eq!(count, 4);
    assert_eq!(total, Some(40));

    common::drop(&table).await;
}

#[tokio::test]
async fn an_aggregate_with_a_limit_reads_the_rows_that_find_many_would_read() {
    let table = products().await;
    let query = || {
        Database::table(&table)
            .filter(col("quantity").is_not_null())
            .order_by_desc("quantity")
            .order_by("id")
    };

    // 20 and the first 10.
    assert_eq!(
        query().limit(2).sum::<i64>("quantity").await.unwrap(),
        Some(30)
    );
    assert_eq!(query().limit(2).count().await.unwrap(), 2);
    assert_eq!(query().offset(2).count().await.unwrap(), 1);
    assert_eq!(
        query().offset(1).count_distinct("quantity").await.unwrap(),
        1
    );

    common::drop(&table).await;
}

#[tokio::test]
async fn count_of_a_grouped_query_is_how_many_groups_and_the_others_are_refused() {
    let table = products().await;
    let grouped = || Database::table(&table).group_by(["quantity"]);

    // 10, 20 and the group without a quantity.
    assert_eq!(grouped().count().await.unwrap(), 3);
    assert_eq!(
        grouped()
            .having(col("*").count().gt(1))
            .count()
            .await
            .unwrap(),
        1
    );

    let error = grouped().sum::<i64>("quantity").await.unwrap_err();

    assert!(
        matches!(error, DatabaseError::InvalidSql { .. }),
        "{error:?}"
    );
    assert!(grouped().count_column("quantity").await.is_err());

    common::drop(&table).await;
}

#[tokio::test]
async fn having_without_group_by_makes_one_group_of_every_row() {
    let table = products().await;
    let query = || Database::table(&table);

    // `find_many()` reads one row, or none when `having()` leaves the group out.
    for limited in [false, true] {
        let limit = |query: QueryBuilder| if limited { query.limit(10) } else { query };

        assert_eq!(
            limit(query().having(col("*").count().gt(1)))
                .count()
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            limit(query().having(col("*").count().gt(100)))
                .count()
                .await
                .unwrap(),
            0
        );
    }

    assert_eq!(
        query()
            .having(col("*").count().gt(1))
            .sum::<i64>("quantity")
            .await
            .unwrap(),
        Some(40)
    );
    assert_eq!(
        query()
            .having(col("*").count().gt(100))
            .sum::<i64>("quantity")
            .await
            .unwrap(),
        None
    );

    common::drop(&table).await;
}

#[tokio::test]
async fn a_limited_or_grouped_aggregate_keeps_the_aliases_of_its_select() {
    let table = products().await;

    let groups = Database::table(&table)
        .select(["quantity"])
        .select([col("*").count().alias("products")])
        .group_by(["quantity"])
        .order_by_desc("products")
        .limit(10)
        .count()
        .await
        .unwrap();
    let first_two: Option<i64> = Database::table(&table)
        .select(["name as product"])
        .order_by("product")
        .limit(2)
        .sum("quantity")
        .await
        .unwrap();

    assert_eq!(groups, 3);
    // book and desk.
    assert_eq!(first_two, Some(30));

    let sizes = Database::table(&table)
        .select_raw(raw("coalesce(quantity, 0) > ? AS big").bind(15))
        .group_by(["big"])
        .count()
        .await
        .unwrap();
    let exists = Database::table(&table)
        .select_raw(raw("coalesce(quantity, 0) > ? AS big").bind(15))
        .group_by(["big"])
        .having(col("*").count().ge(3))
        .exists()
        .await
        .unwrap();

    assert_eq!(sizes, 2);
    assert!(exists);

    common::drop(&table).await;
}

#[tokio::test]
async fn an_aggregate_of_a_query_with_having_and_a_limit_is_refused() {
    let table = products().await;

    let error = Database::table(&table)
        .having(col("*").count().gt(1))
        .limit(10)
        .sum::<i64>("quantity")
        .await
        .unwrap_err();

    assert!(
        matches!(&error, DatabaseError::InvalidSql { reason } if reason.contains("having()")),
        "{error:?}"
    );

    common::drop(&table).await;
}

#[tokio::test]
async fn a_subquery_takes_aggregates_groups_and_having() {
    let table = products().await;

    let largest = Database::table(&table).select([col("quantity").max()]);
    let repeated = Database::table(&table)
        .select(["quantity"])
        .group_by(["quantity"])
        .having(col("*").count().gt(1));

    let biggest: Vec<String> = Database::table(&table)
        .filter(col("quantity").eq(largest))
        .pluck_many("name")
        .await
        .unwrap();
    let same_quantity: Vec<String> = Database::table(&table)
        .filter(col("quantity").is_in(repeated))
        .order_by("name")
        .pluck_many("name")
        .await
        .unwrap();

    assert_eq!(biggest, ["desk"]);
    assert_eq!(same_quantity, ["book", "pen"]);

    common::drop(&table).await;
}

#[tokio::test]
async fn a_column_named_aggregate_changes_no_aggregate() {
    setup();

    let table = table("aggregate int NOT NULL, total int NOT NULL").await;

    Database::raw(RawSql::unchecked(format!(
        "INSERT INTO {table} VALUES (1, 100), (2, 20), (3, 3)"
    )))
    .execute()
    .await
    .unwrap();

    let lowest_two: Option<i64> = Database::table(&table)
        .order_by("aggregate")
        .limit(2)
        .sum("total")
        .await
        .unwrap();

    assert_eq!(lowest_two, Some(120));

    common::drop(&table).await;
}

#[tokio::test]
async fn a_big_or_whole_numeric_sum_reads_as_an_integer_exactly() {
    setup();

    let table = table("id serial PRIMARY KEY, amount bigint, price numeric(10, 2)").await;

    // 2^53 + 1, which an `f64` cannot hold.
    Database::raw(RawSql::unchecked(format!(
        "INSERT INTO {table} (amount, price) VALUES (9007199254740992, 39.50), (1, 0.50)"
    )))
    .execute()
    .await
    .unwrap();

    let amount: Option<i64> = Database::table(&table).sum("amount").await.unwrap();
    let price: Option<i64> = Database::table(&table).sum("price").await.unwrap();

    assert_eq!(amount, Some(9_007_199_254_740_993));
    assert_eq!(price, Some(40));

    common::drop(&table).await;
}

#[tokio::test]
async fn an_aggregate_of_every_column_of_a_table_needs_no_limit() {
    let table = products().await;

    let with_values = Database::table(format!("{table} as p"))
        .count_column("p.*")
        .await
        .unwrap();
    let limited = Database::table(format!("{table} as p"))
        .limit(2)
        .count_column("p.*")
        .await;

    assert_eq!(with_values, 4);
    assert!(
        matches!(limited, Err(DatabaseError::InvalidSql { .. })),
        "{limited:?}"
    );

    common::drop(&table).await;
}

#[tokio::test]
async fn an_aggregate_counts_the_rows_of_its_joins_and_filters() {
    let table = products().await;
    let tags = format!("{table}_tags");

    for sql in [
        format!("CREATE TABLE {tags} (product_id int NOT NULL, name text NOT NULL)"),
        format!("INSERT INTO {tags} VALUES (1, 'paper'), (1, 'school'), (2, 'school')"),
    ] {
        Database::raw(RawSql::unchecked(sql))
            .execute()
            .await
            .unwrap();
    }

    let count = Database::table(format!("{table} as p"))
        .join(format!("{tags} as t"), col("t.product_id").eq(col("p.id")))
        .filter(col("t.name").eq("school"))
        .count()
        .await
        .unwrap();

    assert_eq!(count, 2);

    common::drop(&tags).await;
    common::drop(&table).await;
}
