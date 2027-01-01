//! The joins, groups and `having` of the query builder against PostgreSQL.

#![cfg(feature = "postgres")]
#![allow(clippy::unwrap_used)]

mod common;

use athenna_database::Condition;
use athenna_database::prelude::*;
use common::{setup, table};

/// Users Ana, Lima and Rui, who has no rent; rents 1 and 2 of Ana, 3 of Lima, and 4 of
/// nobody.
async fn users_and_rents() -> (String, String) {
    setup();

    let users = table("id int PRIMARY KEY, name text NOT NULL").await;
    let rents = table("id int PRIMARY KEY, user_id int").await;

    for sql in [
        format!("INSERT INTO {users} VALUES (1, 'Ana'), (2, 'Lima'), (3, 'Rui')"),
        format!("INSERT INTO {rents} VALUES (1, 1), (2, 1), (3, 2), (4, NULL)"),
    ] {
        Database::raw(RawSql::unchecked(sql))
            .execute()
            .await
            .unwrap();
    }

    (users, rents)
}

async fn drop((users, rents): (String, String)) {
    common::drop(&rents).await;
    common::drop(&users).await;
}

/// The pairs of user and rent, `0` for a side without a row.
async fn pairs(query: QueryBuilder) -> Vec<(i32, i32)> {
    query
        .select(["u.id as user_id", "r.id as rent_id"])
        .find_many()
        .await
        .unwrap()
        .iter()
        .map(|row| {
            let side = |column: &str| row.get::<Option<i32>>(column).unwrap().unwrap_or(0);

            (side("user_id"), side("rent_id"))
        })
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}

#[tokio::test]
async fn each_join_keeps_the_rows_of_its_kind() {
    let tables = users_and_rents().await;
    let (users, rents) = &tables;
    let users_as_u = format!("{users} as u");
    let rents_as_r = format!("{rents} as r");
    let query = || Database::table(&users_as_u);
    let on = || col("r.user_id").eq(col("u.id"));

    let matched = vec![(1, 1), (1, 2), (2, 3)];
    let with_users = vec![(1, 1), (1, 2), (2, 3), (3, 0)];
    let with_rents = vec![(0, 4), (1, 1), (1, 2), (2, 3)];
    let with_both = vec![(0, 4), (1, 1), (1, 2), (2, 3), (3, 0)];

    assert_eq!(pairs(query().join(&rents_as_r, on())).await, matched);
    assert_eq!(
        pairs(query().left_join(&rents_as_r, on())).await,
        with_users
    );
    assert_eq!(
        pairs(query().left_outer_join(&rents_as_r, on())).await,
        with_users
    );
    assert_eq!(
        pairs(query().right_join(&rents_as_r, on())).await,
        with_rents
    );
    assert_eq!(
        pairs(query().right_outer_join(&rents_as_r, on())).await,
        with_rents
    );
    assert_eq!(
        pairs(query().full_outer_join(&rents_as_r, on())).await,
        with_both
    );
    assert_eq!(pairs(query().cross_join(&rents_as_r)).await.len(), 12);

    drop(tables).await;
}

#[tokio::test]
async fn a_join_compares_with_values_and_combines_its_conditions() {
    let tables = users_and_rents().await;
    let (users, rents) = &tables;

    let found = pairs(Database::table(format!("{users} as u")).left_join(
        format!("{rents} as r"),
        col("r.user_id").eq(col("u.id")) & (col("r.id").gt(1) | col("r.id").is_null()),
    ))
    .await;

    assert_eq!(found, [(1, 2), (2, 3), (3, 0)]);

    drop(tables).await;
}

#[tokio::test]
async fn join_raw_writes_its_join_with_its_values() {
    let tables = users_and_rents().await;
    let (users, rents) = &tables;

    let found = pairs(
        Database::table(format!("{users} as u")).join_raw(
            raw(RawSql::unchecked(format!(
                "JOIN {rents} AS r ON r.user_id = u.id AND r.id >= ?"
            )))
            .bind(2),
        ),
    )
    .await;

    assert_eq!(found, [(1, 2), (2, 3)]);

    drop(tables).await;
}

#[tokio::test]
async fn a_query_reads_as_a_column_of_each_row() {
    let tables = users_and_rents().await;
    let (users, rents) = &tables;

    let rents_of = || {
        Database::table(rents.as_str())
            .select([col("*").count()])
            .filter(col(format!("{rents}.user_id")).eq(col(format!("{users}.id"))))
    };
    let rows: Vec<(String, i64)> = Database::table(users.as_str())
        .select(["name"])
        .select([rents_of().alias("rents")])
        .filter(col("id").lt(3))
        .order_by("id")
        .find_many()
        .await
        .unwrap()
        .iter()
        .map(|row| (row.get("name").unwrap(), row.get("rents").unwrap()))
        .collect();
    // The rows that a write returns have it too.
    let changed = Database::table(users.as_str())
        .select(["name"])
        .select([rents_of().alias("rents")])
        .filter(col("id").eq(1))
        .update(serde_json::json!({ "name": "Ana Lima" }))
        .await
        .unwrap();

    assert_eq!(rows, [("Ana".to_string(), 2), ("Lima".to_string(), 1)]);
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0].get::<String>("name").unwrap(), "Ana Lima");
    assert_eq!(changed[0].get::<i64>("rents").unwrap(), 2);

    drop(tables).await;
}

#[tokio::test]
async fn group_by_gives_a_row_for_each_group_with_its_aggregates() {
    let tables = users_and_rents().await;
    let (users, rents) = &tables;

    let rows = Database::table(rents)
        .select([
            col("user_id"),
            col("*").count().alias("rents"),
            col("id").max().alias("last"),
        ])
        .filter(col("user_id").is_not_null())
        .group_by(["user_id"])
        .order_by("user_id")
        .find_many()
        .await
        .unwrap();
    let groups: Vec<(i32, i64, i32)> = rows
        .iter()
        .map(|row| {
            (
                row.get("user_id").unwrap(),
                row.get("rents").unwrap(),
                row.get("last").unwrap(),
            )
        })
        .collect();

    assert_eq!(groups, [(1, 2, 2), (2, 1, 3)]);

    let by_raw: Vec<i32> = Database::table(rents)
        .select_raw("coalesce(user_id, 0) AS owner")
        .group_by_raw("coalesce(user_id, 0)")
        .order_by("owner")
        .pluck_many("owner")
        .await
        .unwrap();
    // An alias of the select: the select stays.
    let busiest: Option<i64> = Database::table(rents)
        .select([col("user_id"), col("*").count().alias("rents")])
        .group_by(["user_id"])
        .order_by_desc("rents")
        .pluck("rents")
        .await
        .unwrap();

    assert_eq!(by_raw, [0, 1, 2]);
    assert_eq!(busiest, Some(2));

    // A column of the select by its name keeps the select, and the order by its alias.
    let by_rents: Vec<i32> = Database::table(rents)
        .select([col("user_id"), col("*").count().alias("rents")])
        .filter(col("user_id").is_not_null())
        .group_by(["user_id"])
        .order_by_desc("rents")
        .pluck_many("user_id")
        .await
        .unwrap();
    // A qualified name is read by its name in the rows.
    let first: Option<String> = Database::table(format!("{users} as u"))
        .select(["u.id", "u.name"])
        .filter(col("u.id").eq(1))
        .pluck("u.name")
        .await
        .unwrap();

    assert_eq!(by_rents, [1, 2]);
    assert_eq!(first.as_deref(), Some("Ana"));

    drop(tables).await;
}

#[tokio::test]
async fn having_keeps_the_groups_that_match_as_filter_keeps_the_rows() {
    let tables = users_and_rents().await;
    let (_, rents) = &tables;
    let owners = async |having: Condition| -> Vec<Option<i32>> {
        Database::table(rents)
            .select(["user_id"])
            .group_by(["user_id"])
            .having(having)
            .order_by("user_id")
            .nulls_first()
            .pluck_many("user_id")
            .await
            .unwrap()
    };

    assert_eq!(owners(col("*").count().gt(1)).await, [Some(1)]);
    assert_eq!(owners(col("*").count().eq(1)).await, [None, Some(2)]);
    assert_eq!(owners(col("user_id").le(2)).await, [Some(1), Some(2)]);
    assert_eq!(owners(col("user_id").is_in([2, 3])).await, [Some(2)]);
    assert_eq!(owners(col("user_id").is_not_in([2])).await, [Some(1)]);
    assert_eq!(owners(col("user_id").between(2, 5)).await, [Some(2)]);
    assert_eq!(owners(col("user_id").not_between(2, 5)).await, [Some(1)]);
    assert_eq!(owners(col("user_id").is_null()).await, [None]);
    assert_eq!(
        owners(col("user_id").is_not_null()).await,
        [Some(1), Some(2)]
    );
    assert_eq!(
        owners(col("user_id").eq(2) | col("id").sum().ge(4)).await,
        [None, Some(2)]
    );
    assert_eq!(owners(raw("count(*) > ?").bind(1).into()).await, [Some(1)]);

    let raw_having: Vec<Option<i32>> = Database::table(rents)
        .select(["user_id"])
        .group_by(["user_id"])
        .having_raw(raw("max(id) >= ?").bind(3))
        .order_by("user_id")
        .pluck_many("user_id")
        .await
        .unwrap();

    assert_eq!(raw_having, [Some(2), None]);

    drop(tables).await;
}

#[tokio::test]
async fn the_values_of_joins_filters_groups_and_limits_bind_in_their_order() {
    let tables = users_and_rents().await;
    let (users, rents) = &tables;

    // A value in each part: a swap of two of different types fails, and the others change
    // the rows.
    let rows = Database::table(format!("{users} as u"))
        .select(["u.name"])
        .select([col("r.id").count().alias("rents")])
        .left_join(
            format!("{rents} as r"),
            col("r.user_id").eq(col("u.id")) & col("r.id").ge(2),
        )
        .filter(col("u.name").ne("Rui"))
        .group_by(["u.name"])
        .group_by_raw(raw("length(u.name) > ?").bind(3))
        .having(col("r.id").count().ge(1))
        .order_by("u.name")
        .limit(5)
        .offset(0)
        .find_many()
        .await
        .unwrap();
    let names: Vec<(String, i64)> = rows
        .iter()
        .map(|row| (row.get("name").unwrap(), row.get("rents").unwrap()))
        .collect();

    assert_eq!(names, [("Ana".to_string(), 1), ("Lima".to_string(), 1)]);

    drop(tables).await;
}

#[tokio::test]
async fn a_write_of_a_query_with_a_join_or_a_group_is_refused_before_the_database() {
    let tables = users_and_rents().await;
    let (users, rents) = &tables;
    let joined = || {
        Database::table(users).join(
            rents.as_str(),
            col(format!("{rents}.user_id")).eq(col(format!("{users}.id"))),
        )
    };

    let refused = [
        joined()
            .update(serde_json::json!({ "name": "Bia" }))
            .await
            .err(),
        joined().delete().await.err(),
        Database::table(users)
            .group_by(["name"])
            .delete()
            .await
            .err(),
        Database::table(users)
            .having(col("*").count().gt(0))
            .increment("id", 1)
            .await
            .err(),
        // Without the check first, a row found would return before the insert is refused.
        joined()
            .create_or_first(serde_json::json!({ "id": 1, "name": "Ana" }))
            .await
            .err(),
        joined()
            .create_or_ignore(serde_json::json!({ "id": 1, "name": "Ana" }))
            .await
            .err(),
    ];

    for error in refused {
        assert!(
            matches!(error, Some(DatabaseError::InvalidSql { .. })),
            "{error:?}"
        );
    }

    assert_eq!(Database::table(users).count().await.unwrap(), 3);

    drop(tables).await;
}
