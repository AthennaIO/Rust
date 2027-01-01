//! The pages of the query builder against PostgreSQL: `paginate()`, `cursor_paginate()`,
//! `chunk_by_id()` and `lazy_by_id()`.

#![cfg(feature = "postgres")]
#![allow(clippy::unwrap_used)]

mod common;

use std::sync::{Arc, Mutex};

use athenna_common::stream::TryStreamExt;
use athenna_common::{CursorPaginatedResponse, json};
use athenna_config::Config;
use athenna_database::prelude::*;
use athenna_database::{QueryExecuted, Record};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use common::{setup, table};
use serde::Deserialize;

/// A table of posts with ids from 1 to `count`, each in team `a` or `b`, in turns.
async fn posts(count: u32) -> String {
    setup();

    let table = table("id bigint PRIMARY KEY, title text NOT NULL, team text NOT NULL").await;

    Database::raw(RawSql::unchecked(format!(
        "INSERT INTO {table} (id, title, team) \
         SELECT id, 'post ' || id, CASE WHEN id % 2 = 1 THEN 'a' ELSE 'b' END \
         FROM generate_series(1, {count}) AS id"
    )))
    .execute()
    .await
    .unwrap();

    table
}

fn ids(rows: &[Record]) -> Vec<i64> {
    rows.iter()
        .map(|row| row.get::<i64>("id").unwrap())
        .collect()
}

/// The SQL of every statement from now on.
fn statements() -> Arc<Mutex<Vec<String>>> {
    let sql: Arc<Mutex<Vec<String>>> = Arc::default();
    let kept = sql.clone();

    Database::listen(move |query: &QueryExecuted| kept.lock().unwrap().push(query.sql.clone()));
    sql
}

/// Every page of a cursor, forward from the first, then back from the last: the ids of each
/// direction, in the order of the query.
async fn walk(query: impl Fn() -> QueryBuilder, limit: u64) -> (Vec<i64>, Vec<i64>) {
    let page = |cursor: Option<String>| query().cursor_paginate(limit).cursor(cursor);
    let mut forward = Vec::new();
    let mut last = page(None).await.unwrap();

    forward.extend(ids(&last.data));

    while let Some(next) = last.meta.next_cursor.clone() {
        assert!(forward.len() < 1000, "the cursor never ends");
        last = page(Some(next)).await.unwrap();
        assert!(!last.data.is_empty());
        forward.extend(ids(&last.data));
    }

    let mut backward = ids(&last.data);

    while let Some(previous) = last.meta.previous_cursor.clone() {
        assert!(backward.len() < 1000, "the cursor never ends");
        last = page(Some(previous)).await.unwrap();
        backward.splice(0..0, ids(&last.data));
    }

    assert_eq!(last.meta.previous_cursor, None);
    (forward, backward)
}

fn cursor(value: serde_json::Value) -> String {
    URL_SAFE_NO_PAD.encode(value.to_string())
}

/// From `shouldBeAbleToFindManyDataAndReturnPaginatedUsingDriver` of Node.js, whose `last`
/// and `next` pointed to page 1, without items.
#[tokio::test]
async fn paginates_the_rows_with_their_numbers_and_links() {
    let table = posts(1).await;
    let page = Database::table(&table).paginate(0, 10).await.unwrap();

    assert_eq!(ids(&page.data), [1]);
    assert_eq!(page.data[0]["title"], "post 1");
    assert_eq!(
        serde_json::to_value(&page.meta).unwrap(),
        json!({
            "item_count": 1,
            "total_items": 1,
            "total_pages": 1,
            "current_page": 0,
            "items_per_page": 10,
            "has_next_page": false
        })
    );
    assert_eq!(
        serde_json::to_value(&page.links).unwrap(),
        json!({
            "first": "/?limit=10",
            "previous": "/?page=0&limit=10",
            "next": "/?page=0&limit=10",
            "last": "/?page=0&limit=10"
        })
    );

    common::drop(&table).await;
}

/// From `shouldBeAbleToSetDifferentUrlToFindManyDataAndReturnPaginatedUsingDriver` and
/// `shouldPaginateResultsAndReturnMetaDataForGivenPageAndLimit` of Node.js.
#[tokio::test]
async fn the_links_use_the_address_of_the_list() {
    let table = posts(12).await;
    let page = Database::table(&table)
        .order_by("id")
        .paginate(1, 10)
        .resource_url("/users")
        .await
        .unwrap();

    assert_eq!(ids(&page.data), [11, 12]);
    assert_eq!(page.meta.current_page, 1);
    assert_eq!(page.meta.items_per_page, 10);
    assert_eq!(page.links.first, "/users?limit=10");
    assert_eq!(page.links.previous, "/users?page=0&limit=10");
    assert_eq!(page.links.next, "/users?page=1&limit=10");
    assert_eq!(page.links.last.as_deref(), Some("/users?page=1&limit=10"));

    common::drop(&table).await;
}

/// From `shouldReturnEmptyDataWhenPaginateMethodCantFindNothing` of Node.js.
#[tokio::test]
async fn a_page_of_a_table_without_rows_is_empty() {
    let table = posts(0).await;
    let page = Database::table(&table).paginate(0, 10).await.unwrap();

    assert!(page.data.is_empty());
    assert_eq!(page.meta.total_items, Some(0));
    assert_eq!(page.meta.total_pages, Some(0));
    assert!(!page.meta.has_next_page);

    common::drop(&table).await;
}

#[tokio::test]
async fn the_page_replaces_the_limit_and_the_offset_and_the_count_leaves_them_out() {
    let table = posts(25).await;
    let page = Database::table(&table)
        .order_by_desc("id")
        .limit(3)
        .offset(100)
        .paginate(1, 10)
        .await
        .unwrap();

    assert_eq!(ids(&page.data), (6..=15).rev().collect::<Vec<_>>());
    assert_eq!(page.meta.total_items, Some(25));
    assert_eq!(page.meta.total_pages, Some(3));
    assert!(page.meta.has_next_page);

    let filtered = Database::table(&table)
        .filter(col("team").eq("a"))
        .order_by("id")
        .paginate(1, 5)
        .await
        .unwrap();

    assert_eq!(ids(&filtered.data), [11, 13, 15, 17, 19]);
    assert_eq!(filtered.meta.total_items, Some(13));

    common::drop(&table).await;
}

#[tokio::test]
async fn pages_after_the_last_are_empty_and_still_counted() {
    let table = posts(25).await;
    let query = || Database::table(&table).order_by("id");

    let after = query().paginate(9, 10).await.unwrap();

    assert!(after.data.is_empty());
    assert_eq!(after.meta.total_items, Some(25));
    assert_eq!(after.links.next, "/?page=2&limit=10");

    // Past what PostgreSQL reads: no query of the page.
    let sql = statements();
    let huge = query().paginate(u64::MAX, 10).await.unwrap();

    assert!(huge.data.is_empty());
    assert_eq!(huge.meta.total_items, Some(25));

    // An offset that fits a `u64`, but not the `bigint` of PostgreSQL.
    let past = query()
        .paginate(i64::MAX as u64 / 10 + 1, 10)
        .without_total()
        .await
        .unwrap();

    assert!(past.data.is_empty());
    assert_eq!(sql.lock().unwrap().len(), 1);

    let one = query().paginate(3, 0).await.unwrap();

    assert_eq!(ids(&one.data), [4]);
    assert_eq!(one.meta.items_per_page, 1);
    assert_eq!(one.meta.total_pages, Some(25));

    common::drop(&table).await;
}

#[tokio::test]
async fn a_limit_above_max_limit_is_the_maximum_unless_trusted() {
    let table = posts(25).await;

    Config::set("database.max_limit", 7).unwrap();

    let page = Database::table(&table)
        .order_by("id")
        .paginate(1, 100)
        .await
        .unwrap();

    assert_eq!(ids(&page.data), (8..=14).collect::<Vec<_>>());
    assert_eq!(page.meta.items_per_page, 7);
    assert_eq!(page.meta.total_pages, Some(4));

    let cursor = Database::table(&table)
        .order_by("id")
        .cursor_paginate(100)
        .await
        .unwrap();

    assert_eq!(cursor.data.len(), 7);
    assert_eq!(cursor.meta.items_per_page, 7);

    let trusted = Database::table(&table)
        .order_by("id")
        .paginate(0, 100)
        .trusted()
        .await
        .unwrap();

    assert_eq!(trusted.data.len(), 25);
    assert_eq!(trusted.meta.items_per_page, 100);

    let trusted = Database::table(&table)
        .order_by("id")
        .cursor_paginate(u64::MAX)
        .trusted()
        .await
        .unwrap();

    assert_eq!(trusted.data.len(), 25);
    assert_eq!(trusted.meta.next_cursor, None);

    common::drop(&table).await;
}

#[tokio::test]
async fn without_total_reads_one_row_more_and_counts_nothing() {
    let table = posts(25).await;
    let sql = statements();
    let page = |number: u64| {
        Database::table(&table)
            .order_by("id")
            .paginate(number, 10)
            .resource_url("/posts")
            .without_total()
    };

    let first = page(0).await.unwrap();

    assert_eq!(ids(&first.data), (1..=10).collect::<Vec<_>>());
    assert!(first.meta.has_next_page);
    assert_eq!(first.meta.total_items, None);
    assert_eq!(first.meta.total_pages, None);
    assert_eq!(first.links.next, "/posts?page=1&limit=10");
    assert_eq!(first.links.last, None);

    let last = page(2).await.unwrap();

    assert_eq!(ids(&last.data), (21..=25).collect::<Vec<_>>());
    assert!(!last.meta.has_next_page);
    assert_eq!(last.links.next, "/posts?page=2&limit=10");

    let exact = Database::table(&table)
        .filter(col("id").le(20))
        .order_by("id")
        .paginate(1, 10)
        .without_total()
        .await
        .unwrap();

    assert_eq!(exact.data.len(), 10);
    assert!(!exact.meta.has_next_page);

    let cursor = Database::table(&table)
        .order_by("id")
        .cursor_paginate(10)
        .without_total()
        .await
        .unwrap();

    assert_eq!(cursor.meta.total_items, None);
    assert!(cursor.meta.next_cursor.is_some());

    let sql = sql.lock().unwrap().clone();

    assert_eq!(sql.len(), 4);
    assert!(sql.iter().all(|sql| !sql.contains("count(")), "{sql:?}");

    common::drop(&table).await;
}

#[tokio::test]
async fn a_page_in_a_transaction_counts_and_reads_its_rows() {
    let table = posts(3).await;
    let insert = format!("INSERT INTO {table} (id, title, team) VALUES (4, 'post 4', 'b')");

    let (page, cursor) = Database::transaction(async || {
        Database::raw(RawSql::unchecked(insert.clone()))
            .execute()
            .await?;

        let page = Database::table(&table)
            .order_by("id")
            .paginate(0, 2)
            .await?;
        let cursor = Database::table(&table)
            .order_by("id")
            .cursor_paginate(3)
            .await?;

        Ok::<_, DatabaseError>((page, cursor))
    })
    .await
    .unwrap();

    assert_eq!(page.meta.total_items, Some(4));
    assert_eq!(cursor.meta.total_items, Some(4));
    assert!(cursor.meta.next_cursor.is_some());

    common::drop(&table).await;
}

/// Another connection locks the table, so each statement of the page waits for it: both wait
/// at the same time, each on a connection of the pool.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn outside_a_transaction_the_count_and_the_page_run_at_the_same_time() {
    let table = posts(3).await;
    let holder = Database::start_transaction().await.unwrap();

    holder
        .raw(RawSql::unchecked(format!(
            "LOCK TABLE {table} IN ACCESS EXCLUSIVE MODE"
        )))
        .execute()
        .await
        .unwrap();

    let paged = table.clone();
    let page =
        tokio::spawn(async move { Database::table(&paged).order_by("id").paginate(0, 2).await });
    let waiting = || async {
        Database::raw(RawSql::unchecked(format!(
            "SELECT count(*) FROM pg_locks WHERE relation = '{table}'::regclass AND NOT granted"
        )))
        .scalar::<i64>()
        .await
        .unwrap()
    };
    let started = std::time::Instant::now();

    while waiting().await < 2 {
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "the count and the page never waited together"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }

    holder.rollback().await.unwrap();

    let page = page.await.unwrap().unwrap();

    assert_eq!(page.meta.total_items, Some(3));
    assert_eq!(ids(&page.data), [1, 2]);

    common::drop(&table).await;
}

#[tokio::test]
async fn a_locked_page_counts_without_the_lock() {
    let table = posts(5).await;
    let sql = statements();

    let page = Database::transaction(async || {
        Database::table(&table)
            .order_by("id")
            .for_update()
            .paginate(0, 2)
            .await
    })
    .await
    .unwrap();

    assert_eq!(ids(&page.data), [1, 2]);
    assert_eq!(page.meta.total_items, Some(5));

    let sql = sql.lock().unwrap().clone();
    let count = sql.iter().find(|sql| sql.contains("count(")).unwrap();
    let rows = sql.iter().find(|sql| sql.contains("LIMIT")).unwrap();

    assert!(!count.contains("FOR UPDATE"), "{count}");
    assert!(rows.ends_with("FOR UPDATE"), "{rows}");

    common::drop(&table).await;
}

#[tokio::test]
async fn a_page_of_groups_counts_the_groups() {
    let table = posts(25).await;
    let page = Database::table(&table)
        .select([col("team"), col("id").count().alias("posts")])
        .group_by(["team"])
        .order_by("team")
        .paginate(0, 1)
        .await
        .unwrap();

    assert_eq!(page.meta.total_items, Some(2));
    assert_eq!(page.data[0]["team"], "a");
    assert_eq!(page.data[0]["posts"], 13);

    common::drop(&table).await;
}

#[derive(Debug, Deserialize, PartialEq)]
struct Post {
    id: i64,
    title: String,
}

#[tokio::test]
async fn the_as_forms_decode_each_row() {
    let table = posts(3).await;
    let page = Database::table(&table)
        .order_by("id")
        .paginate_as::<Post>(0, 2)
        .await
        .unwrap();

    assert_eq!(
        page.data,
        [
            Post {
                id: 1,
                title: "post 1".into()
            },
            Post {
                id: 2,
                title: "post 2".into()
            }
        ]
    );

    let cursor = Database::table(&table)
        .order_by_desc("id")
        .cursor_paginate_as::<Post>(2)
        .await
        .unwrap();

    assert_eq!(cursor.data[0].id, 3);

    let error = Database::table(&table)
        .select(["title"])
        .order_by("title")
        .paginate_as::<Post>(0, 2)
        .await
        .unwrap_err();

    assert!(matches!(error, DatabaseError::Decode { .. }), "{error:?}");

    common::drop(&table).await;
}

#[tokio::test]
async fn a_cursor_goes_forward_and_back() {
    let table = posts(7).await;
    let page = |cursor: Option<String>| {
        Database::table(&table)
            .order_by("id")
            .cursor_paginate(3)
            .cursor(cursor)
            .resource_url("/posts?team=all")
    };

    let first = page(None).await.unwrap();

    assert_eq!(ids(&first.data), [1, 2, 3]);
    assert_eq!(first.meta.total_items, Some(7));
    assert_eq!(first.meta.previous_cursor, None);
    assert_eq!(first.links.first, "/posts?team=all&limit=3");
    assert_eq!(first.links.previous, None);

    let next = first.meta.next_cursor.clone().unwrap();

    assert_eq!(
        first.links.next.as_deref(),
        Some(format!("/posts?team=all&cursor={next}&limit=3").as_str())
    );
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&URL_SAFE_NO_PAD.decode(&next).unwrap())
            .unwrap(),
        json!({ "id": 3, "_pointsToNextItems": true })
    );

    let second = page(Some(next)).await.unwrap();

    assert_eq!(ids(&second.data), [4, 5, 6]);
    assert!(second.meta.previous_cursor.is_some());

    let third = page(second.meta.next_cursor.clone()).await.unwrap();

    assert_eq!(ids(&third.data), [7]);
    assert_eq!(third.meta.next_cursor, None);
    assert_eq!(third.links.next, None);

    let back = page(third.meta.previous_cursor.clone()).await.unwrap();

    assert_eq!(ids(&back.data), [4, 5, 6]);
    assert!(back.meta.next_cursor.is_some());

    let start = page(back.meta.previous_cursor.clone()).await.unwrap();

    assert_eq!(ids(&start.data), [1, 2, 3]);
    assert_eq!(start.meta.previous_cursor, None);
    assert!(start.meta.next_cursor.is_some());

    // After the last row, nothing, and nothing to go back to.
    let past = page(Some(cursor(json!({ "id": 7, "_pointsToNextItems": true }))))
        .await
        .unwrap();

    assert!(past.data.is_empty());
    assert_eq!(
        (past.meta.previous_cursor, past.meta.next_cursor),
        (None, None)
    );

    common::drop(&table).await;
}

#[tokio::test]
async fn a_cursor_of_several_columns_in_mixed_directions_reads_every_row_once() {
    setup();

    let table = table("id bigint PRIMARY KEY, score int NOT NULL, name text NOT NULL").await;

    Database::raw(RawSql::unchecked(format!(
        "INSERT INTO {table} (id, score, name) \
         SELECT id, id % 3, chr(97 + id % 4) FROM generate_series(1, 23) AS id"
    )))
    .execute()
    .await
    .unwrap();

    for (query, expected) in [
        (
            Database::table(&table)
                .order_by_desc("score")
                .order_by("id"),
            Database::table(&table)
                .order_by_desc("score")
                .order_by("id"),
        ),
        (
            Database::table(&table)
                .order_by("score")
                .order_by("name")
                .order_by_desc("id"),
            Database::table(&table)
                .order_by("score")
                .order_by("name")
                .order_by_desc("id"),
        ),
        (
            Database::table(&table)
                .order_by_desc("score")
                .order_by_desc("id"),
            Database::table(&table)
                .order_by_desc("score")
                .order_by_desc("id"),
        ),
    ] {
        let all = ids(&expected.find_many().await.unwrap());

        for limit in [1, 2, 5] {
            let (forward, backward) = walk(|| query.clone(), limit).await;

            assert_eq!(forward, all, "{limit}");
            assert_eq!(backward, all, "{limit}");
        }
    }

    common::drop(&table).await;
}

/// Each value comes back in the cursor as JSON, and PostgreSQL reads it in the type of its
/// column: every row once, one at a time, in both directions.
#[tokio::test]
async fn a_cursor_keeps_each_type_of_column() {
    setup();

    let table = table(
        "id bigint PRIMARY KEY, at timestamptz NOT NULL, price numeric(20, 6) NOT NULL, \
         score float8 NOT NULL, big bigint NOT NULL, code uuid NOT NULL, day date NOT NULL",
    )
    .await;

    Database::raw(RawSql::unchecked(format!(
        "INSERT INTO {table} (id, at, price, score, big, code, day) \
         SELECT id, \
                '2026-11-04 02:41:00.000001+00'::timestamptz + id * interval '1 microsecond', \
                1234567890.000001 + id * 0.000001, \
                0.1 + id * 0.1, \
                9223372036854775807 - id, \
                md5(id::text)::uuid, \
                date '2026-01-01' + id \
         FROM generate_series(1, 9) AS id"
    )))
    .execute()
    .await
    .unwrap();

    for column in ["at", "price", "score", "big", "code", "day"] {
        let all = ids(&Database::table(&table)
            .order_by(column)
            .find_many()
            .await
            .unwrap());

        for descending in [false, true] {
            let query = || {
                let query = Database::table(&table);

                if descending {
                    query.order_by_desc(column)
                } else {
                    query.order_by(column)
                }
            };
            let (forward, backward) = walk(query, 1).await;
            let mut expected = all.clone();

            if descending {
                expected.reverse();
            }

            assert_eq!(forward, expected, "{column} {descending}");
            assert_eq!(backward, expected, "{column} {descending}");
        }
    }

    common::drop(&table).await;
}

#[tokio::test]
async fn a_text_that_is_not_a_cursor_of_the_order_gives_the_first_page() {
    let table = posts(5).await;

    for text in [
        String::new(),
        "not a cursor".into(),
        cursor(json!([])),
        cursor(json!({ "id": 2 })),
        cursor(json!({ "id": 2, "_pointsToNextItems": "yes" })),
        cursor(json!({ "title": "post 2", "_pointsToNextItems": true })),
        cursor(json!({ "id": null, "_pointsToNextItems": true })),
        cursor(json!({ "id": [2], "_pointsToNextItems": true })),
    ] {
        let page = Database::table(&table)
            .order_by("id")
            .cursor_paginate(2)
            .cursor(Some(text.clone()))
            .await
            .unwrap();

        assert_eq!(ids(&page.data), [1, 2], "{text}");
        assert_eq!(page.meta.previous_cursor, None, "{text}");
    }

    common::drop(&table).await;
}

/// A value that does not fit its column never reaches PostgreSQL, so a transaction goes on.
#[tokio::test]
async fn a_crafted_cursor_in_a_transaction_gives_the_first_page_and_the_transaction_goes_on() {
    let table = posts(5).await;

    let (pages, after) = Database::transaction(async || {
        let mut pages = Vec::new();

        for value in [
            json!("abc"),
            json!(1.5),
            json!(true),
            json!(u64::MAX),
            json!("1e400"),
        ] {
            let page: CursorPaginatedResponse<Record> = Database::table(&table)
                .order_by("id")
                .cursor_paginate(2)
                .cursor(Some(cursor(
                    json!({ "id": value, "_pointsToNextItems": true }),
                )))
                .await?;

            pages.push(ids(&page.data));
        }

        let after = Database::table(&table).count().await?;

        Ok::<_, DatabaseError>((pages, after))
    })
    .await
    .unwrap();

    assert!(pages.iter().all(|page| page == &[1, 2]), "{pages:?}");
    assert_eq!(after, 5);

    common::drop(&table).await;
}

#[tokio::test]
async fn a_crafted_cursor_never_shows_a_row_that_the_filters_hide() {
    let table = posts(9).await;
    let page = Database::table(&table)
        .filter(col("team").eq("a"))
        .order_by("id")
        .cursor_paginate(100)
        .cursor(Some(cursor(json!({ "id": 0, "_pointsToNextItems": true }))))
        .await
        .unwrap();

    assert_eq!(ids(&page.data), [1, 3, 5, 7, 9]);

    let back = Database::table(&table)
        .filter(col("team").eq("a"))
        .order_by("id")
        .cursor_paginate(100)
        .cursor(Some(cursor(
            json!({ "id": 100, "_pointsToNextItems": false }),
        )))
        .await
        .unwrap();

    assert_eq!(ids(&back.data), [1, 3, 5, 7, 9]);
    assert_eq!(back.meta.total_items, Some(5));

    common::drop(&table).await;
}

#[tokio::test]
async fn a_cursor_refuses_an_order_that_it_cant_place() {
    setup();

    let table = table("id bigint PRIMARY KEY, rank int, meta jsonb, title text").await;

    Database::raw(RawSql::unchecked(format!(
        "INSERT INTO {table} (id, rank, meta, title) VALUES (1, 1, '{{}}', 'a'), (2, NULL, '{{}}', 'b')"
    )))
    .execute()
    .await
    .unwrap();

    let query = || Database::table(&table);
    let refused = [
        ("order_by()", query()),
        (
            "nulls_first()",
            query().order_by("rank").nulls_last().order_by("id"),
        ),
        ("columns or aliases", query().order_by_raw("id * 2")),
        ("JSON path", query().order_by("meta->title").order_by("id")),
        (
            "columns or aliases",
            query().order_by(full_text(["title"], "a")),
        ),
        (
            "raw SQL",
            query().select_raw("id * 2 AS double").order_by("double"),
        ),
        (
            "column of the table or of `select_raw()`",
            query()
                .select_raw("coalesce(title, 'x') AS rank, id")
                .order_by("rank")
                .order_by("id"),
        ),
        (
            "`NULL` in `rank`",
            query().order_by_desc("rank").order_by("id"),
        ),
    ];

    for (reason, query) in refused {
        let error = query.cursor_paginate(10).await.unwrap_err();

        assert!(
            matches!(&error, DatabaseError::InvalidSql { reason: text } if text.contains(reason)),
            "{reason}: {error:?}"
        );
    }

    common::drop(&table).await;
}

#[tokio::test]
async fn a_cursor_reads_aliases_joins_and_groups() {
    setup();

    let users = table("id bigint PRIMARY KEY, email text NOT NULL").await;
    let posts = table("id bigint PRIMARY KEY, user_id bigint NOT NULL, points int NOT NULL").await;

    Database::raw(RawSql::unchecked(format!(
        "INSERT INTO {users} (id, email) SELECT id, 'user' || (10 - id) || '@example.com' \
         FROM generate_series(1, 6) AS id"
    )))
    .execute()
    .await
    .unwrap();
    Database::raw(RawSql::unchecked(format!(
        "INSERT INTO {posts} (id, user_id, points) SELECT 100 + id, 1 + id % 6, id % 3 \
         FROM generate_series(1, 12) AS id"
    )))
    .execute()
    .await
    .unwrap();

    // `id` is a column of both tables: the cursor reads the one of the order.
    let joined = || {
        Database::table(format!("{posts} as p"))
            .join(format!("{users} as u"), col("u.id").eq(col("p.user_id")))
            .select(["p.id", "u.id as author", "u.email as contact"])
    };
    let (forward, backward) = walk(|| joined().order_by_desc("p.id"), 5).await;
    let expected: Vec<i64> = (101..=112).rev().collect();

    assert_eq!((forward.clone(), backward), (expected.clone(), expected));

    // An alias compares what it selects, which `WHERE` sees.
    let all = ids(&joined()
        .order_by("contact")
        .order_by("id")
        .find_many()
        .await
        .unwrap());
    let (forward, backward) = walk(|| joined().order_by("contact").order_by("p.id"), 4).await;

    assert_eq!((forward.clone(), backward), (all.clone(), all));

    let page = joined()
        .order_by("contact")
        .order_by("p.id")
        .cursor_paginate(2)
        .await
        .unwrap();

    assert_eq!(
        page.data[0].columns().collect::<Vec<_>>(),
        ["id", "author", "contact"]
    );

    // An aggregate of the groups compares in `HAVING`.
    let groups = || {
        Database::table(&posts)
            .select([
                col("user_id").alias("id"),
                col("points").sum().alias("total"),
            ])
            .group_by(["user_id"])
            .order_by_desc("total")
            .order_by("id")
    };
    let all = ids(&groups().find_many().await.unwrap());
    let (forward, backward) = walk(groups, 1).await;

    assert_eq!((forward.clone(), backward), (all.clone(), all));
    assert_eq!(forward.len(), 6);

    // An aggregate without groups compares in `HAVING` too.
    let total = Database::table(&posts)
        .select([col("points").sum().alias("total")])
        .order_by("total")
        .cursor_paginate(1)
        .cursor(Some(cursor(
            json!({ "total": 0, "_pointsToNextItems": true }),
        )))
        .await
        .unwrap();

    assert_eq!(total.data[0]["total"], 12);

    common::drop(&posts).await;
    common::drop(&users).await;
}

#[tokio::test]
async fn chunk_by_id_reads_every_row_in_groups() {
    let table = posts(25).await;
    let chunks = |query: QueryBuilder| async move {
        query
            .chunk_by_id(10, "id")
            .map_ok(|rows| ids(&rows))
            .try_collect::<Vec<_>>()
            .await
            .unwrap()
    };

    let all = chunks(Database::table(&table).order_by_desc("title")).await;

    assert_eq!(
        all,
        [
            (1..=10).collect::<Vec<_>>(),
            (11..=20).collect(),
            (21..=25).collect()
        ]
    );

    let desc = Database::table(&table)
        .filter(col("team").eq("a"))
        .chunk_by_id_desc(5, "id")
        .map_ok(|rows| ids(&rows))
        .try_collect::<Vec<_>>()
        .await
        .unwrap();

    assert_eq!(
        desc,
        [
            vec![25, 23, 21, 19, 17],
            vec![15, 13, 11, 9, 7],
            vec![5, 3, 1]
        ]
    );

    // The limit caps the rows, and the offset skips some before the first group.
    let limited = chunks(Database::table(&table).limit(12).offset(5)).await;

    assert_eq!(limited, [(6..=15).collect::<Vec<_>>(), vec![16, 17]]);

    let exact = chunks(Database::table(&table).filter(col("id").le(20))).await;

    assert_eq!(exact.len(), 2);

    common::drop(&table).await;
}

#[tokio::test]
async fn a_loop_over_the_chunks_may_delete_the_rows_that_it_reads() {
    let table = posts(25).await;
    let mut chunks = Database::table(&table).chunk_by_id(7, "id");
    let mut read = Vec::new();

    while let Some(rows) = chunks.try_next().await.unwrap() {
        let rows = ids(&rows);

        Database::table(&table)
            .filter(col("id").is_in(rows.clone()))
            .delete()
            .await
            .unwrap();
        read.extend(rows);
    }

    assert_eq!(read, (1..=25).collect::<Vec<_>>());
    assert_eq!(Database::table(&table).count().await.unwrap(), 0);

    common::drop(&table).await;
}

#[tokio::test]
async fn lazy_by_id_gives_the_rows_one_by_one() {
    let table = posts(12).await;
    let sql = statements();

    let posts: Vec<Post> = Database::table(&table)
        .filter(col("team").eq("b"))
        .lazy_by_id_as::<Post>(4, "id")
        .try_collect()
        .await
        .unwrap();

    assert_eq!(
        posts.iter().map(|post| post.id).collect::<Vec<_>>(),
        [2, 4, 6, 8, 10, 12]
    );
    assert_eq!(posts[0].title, "post 2");
    assert_eq!(sql.lock().unwrap().len(), 2);

    let desc: Vec<Record> = Database::table(&table)
        .lazy_by_id_desc(5, "id")
        .try_collect()
        .await
        .unwrap();

    assert_eq!(ids(&desc), (1..=12).rev().collect::<Vec<_>>());

    let first = Database::table(&table)
        .lazy_by_id(5, "id")
        .try_next()
        .await
        .unwrap();

    assert_eq!(first.unwrap()["id"], 1);

    common::drop(&table).await;
}

#[tokio::test]
async fn chunk_by_id_refuses_a_size_of_zero_and_a_key_that_is_null() {
    setup();

    let table = table("id bigint PRIMARY KEY, parent bigint").await;

    Database::raw(RawSql::unchecked(format!(
        "INSERT INTO {table} (id, parent) VALUES (1, 1), (2, NULL)"
    )))
    .execute()
    .await
    .unwrap();

    let zero = Database::table(&table)
        .chunk_by_id(0, "id")
        .try_next()
        .await
        .unwrap_err();

    assert!(matches!(zero, DatabaseError::InvalidSql { .. }), "{zero:?}");

    let null = Database::table(&table)
        .lazy_by_id(5, "parent")
        .try_collect::<Vec<_>>()
        .await
        .unwrap_err();

    assert!(
        matches!(&null, DatabaseError::InvalidSql { reason } if reason.contains("`NULL` in `parent`")),
        "{null:?}"
    );

    let failed = Database::table(&table)
        .filter(col("id").eq(1))
        .chunk_by_id(5, "meta->id")
        .try_next()
        .await
        .unwrap_err();

    assert!(
        matches!(failed, DatabaseError::InvalidSql { .. }),
        "{failed:?}"
    );

    common::drop(&table).await;
}

#[tokio::test]
async fn the_chunks_in_a_transaction_see_its_rows() {
    let table = posts(3).await;
    let insert = format!("INSERT INTO {table} (id, title, team) VALUES (4, 'post 4', 'b')");

    let read = Database::transaction(async || {
        Database::raw(RawSql::unchecked(insert.clone()))
            .execute()
            .await?;

        let rows: Vec<Record> = Database::table(&table)
            .lazy_by_id(2, "id")
            .try_collect()
            .await?;

        Ok::<_, DatabaseError>(ids(&rows))
    })
    .await
    .unwrap();

    assert_eq!(read, [1, 2, 3, 4]);

    common::drop(&table).await;
}

#[tokio::test]
async fn a_page_that_skips_its_query_still_returns_the_mistake_of_the_query() {
    setup();

    let error = Database::table("users")
        .unaccent()
        .paginate(u64::MAX, 10)
        .without_total()
        .await
        .unwrap_err();

    assert!(
        matches!(error, DatabaseError::InvalidSql { .. }),
        "{error:?}"
    );

    let error = Database::table("users")
        .unaccent()
        .chunk_by_id(10, "id")
        .try_next()
        .await
        .unwrap_err();

    assert!(
        matches!(error, DatabaseError::InvalidSql { .. }),
        "{error:?}"
    );

    Config::set("database.default", "missing").unwrap();

    let error = Database::table("users")
        .paginate(u64::MAX, 10)
        .without_total()
        .await
        .unwrap_err();

    assert!(
        !matches!(error, DatabaseError::InvalidSql { .. }),
        "{error:?}"
    );
}

/// A value that PostgreSQL refuses, past what the driver checks: the query of the cursor runs
/// in a savepoint, so the page is the first one and the transaction goes on.
#[tokio::test]
async fn a_cursor_that_postgresql_refuses_gives_the_first_page_and_the_transaction_goes_on() {
    setup();

    let table = table("id bigint PRIMARY KEY, at timestamptz NOT NULL, title text NOT NULL").await;

    Database::raw(RawSql::unchecked(format!(
        "INSERT INTO {table} (id, at, title) \
         SELECT id, now() + id * interval '1 minute', 'post ' || id FROM generate_series(1, 3) AS id"
    )))
    .execute()
    .await
    .unwrap();

    let cursors = [
        (
            "at",
            cursor(json!({ "at": "-005000-01-01T00:00:00Z", "id": 1, "_pointsToNextItems": true })),
        ),
        (
            "title",
            cursor(json!({ "title": "a\u{0}b", "id": 1, "_pointsToNextItems": true })),
        ),
    ];

    let page = |column: &'static str, text: String| {
        Database::table(&table)
            .order_by(column)
            .order_by("id")
            .cursor_paginate(2)
            .cursor(Some(text))
    };

    // The second one runs in a nested transaction, whose savepoint goes on too.
    let (pages, after) = Database::transaction(async || {
        let first = page(cursors[0].0, cursors[0].1.clone()).await?;
        let second = Database::transaction(async || {
            let second = page(cursors[1].0, cursors[1].1.clone()).await?;

            Ok::<_, DatabaseError>((second, Database::table(&table).count().await?))
        })
        .await?;

        Ok::<_, DatabaseError>((
            [ids(&first.data), ids(&second.0.data)],
            (second.1, Database::table(&table).count().await?),
        ))
    })
    .await
    .unwrap();

    assert_eq!(pages, [vec![1, 2], vec![1, 2]]);
    assert_eq!(after, (3, 3));

    let outside = Database::table(&table)
        .order_by("at")
        .order_by("id")
        .cursor_paginate(2)
        .cursor(Some(cursors[0].1.clone()))
        .await
        .unwrap();

    assert_eq!(ids(&outside.data), [1, 2]);

    common::drop(&table).await;
}

#[tokio::test]
async fn a_cursor_refuses_a_key_of_a_list_or_of_json() {
    setup();

    let table = table("id bigint PRIMARY KEY, tags text[] NOT NULL, meta jsonb NOT NULL").await;

    Database::raw(RawSql::unchecked(format!(
        "INSERT INTO {table} (id, tags, meta) VALUES \
         (1, '{{a}}', '{{\"a\": 1}}'), (2, '{{b}}', '{{\"a\": 2}}')"
    )))
    .execute()
    .await
    .unwrap();

    for column in ["tags", "meta"] {
        let error = Database::table(&table)
            .order_by(column)
            .order_by("id")
            .cursor_paginate(1)
            .cursor(None)
            .await
            .unwrap_err();

        assert!(
            matches!(&error, DatabaseError::InvalidSql { reason } if reason.contains("a list or JSON")),
            "{column}: {error:?}"
        );
    }

    common::drop(&table).await;
}

/// A raw selection that names no key of the order leaves the keys as they are.
#[tokio::test]
async fn a_raw_selection_that_names_no_key_keeps_the_pages() {
    setup();

    let posts = posts(5).await;

    let mut chunks = Vec::new();
    let mut stream = Database::table(&posts)
        .select_raw("id, upper(title) AS shout")
        .chunk_by_id(2, "id");

    while let Some(chunk) = stream.try_next().await.unwrap() {
        chunks.push(ids(&chunk));
    }

    assert_eq!(chunks, [vec![1, 2], vec![3, 4], vec![5]]);

    let page = Database::table(&posts)
        .select_raw("id, lower(title) AS slug")
        .order_by("id")
        .cursor_paginate(2)
        .await
        .unwrap();

    assert_eq!(ids(&page.data), [1, 2]);
    assert!(page.meta.next_cursor.is_some());

    common::drop(&posts).await;
}
