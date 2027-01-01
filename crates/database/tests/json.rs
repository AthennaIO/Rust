//! The JSON paths, `full_text`, `search` and the JSON writes of the query builder against
//! PostgreSQL.

#![cfg(feature = "postgres")]
#![allow(clippy::unwrap_used)]

mod common;

use athenna_database::prelude::*;
use athenna_database::{Condition, FullText};
use common::{setup, table};
use serde_json::{Value as Json, json};

/// A table `id int, name text, meta jsonb` with the rows.
async fn events(rows: Json) -> String {
    setup();

    let events = table("id int PRIMARY KEY, name text, meta jsonb").await;

    Database::table(events.as_str())
        .create_many(rows)
        .await
        .unwrap();
    events
}

/// The ids of the rows that match, by id.
async fn ids(table: &str, condition: impl Into<Option<Condition>>) -> Vec<i32> {
    Database::table(table)
        .filter(condition)
        .order_by("id")
        .pluck_many("id")
        .await
        .unwrap()
}

/// The JSON of the column `meta` of each row, by id.
async fn metas(table: &str) -> Vec<Json> {
    Database::table(table)
        .order_by("id")
        .pluck_many("meta")
        .await
        .unwrap()
}

#[tokio::test]
async fn a_path_filters_by_a_key_an_index_and_every_item() {
    let keys = events(json!([
        { "id": 1, "meta": { "name": "admin" } },
        { "id": 2, "meta": { "name": "member" } },
    ]))
    .await;
    let lists = events(json!([
        { "id": 1, "meta": [{ "name": "admin" }, { "name": "editor" }] },
        { "id": 2, "meta": [{ "name": "user" }, { "name": "member" }] },
    ]))
    .await;

    assert_eq!(ids(&keys, col("meta->name").eq("admin")).await, [1]);
    assert_eq!(ids(&lists, col("meta->1->name").eq("editor")).await, [1]);
    assert_eq!(ids(&lists, col("meta->*->name").eq("member")).await, [2]);
    assert_eq!(ids(&lists, !col("meta->*->name").eq("member")).await, [1]);
    assert_eq!(
        ids(
            &keys,
            col("meta->name").eq("admin") | col("meta->name").eq("member")
        )
        .await,
        [1, 2]
    );

    common::drop(&keys).await;
    common::drop(&lists).await;
}

#[tokio::test]
async fn a_number_compares_as_json_and_a_text_as_text() {
    let ages = events(json!([
        { "id": 1, "meta": { "age": 20 } },
        { "id": 2, "meta": { "age": "20" } },
        { "id": 3, "meta": { "age": 15 } },
        { "id": 4, "meta": { "age": "abc" } },
        { "id": 5, "meta": { "age": null } },
        { "id": 6, "meta": {} },
        { "id": 7, "meta": { "age": 100 } },
        { "id": 8, "meta": { "age": true } },
    ]))
    .await;
    let age = || col("meta->age");

    // A number is only the number, and the text "abc" breaks nothing.
    assert_eq!(ids(&ages, age().eq(20)).await, [1]);
    assert_eq!(ids(&ages, age().ne(20)).await, [2, 3, 4, 7, 8]);
    assert_eq!(ids(&ages, age().is_in([20, 100])).await, [1, 7]);
    assert_eq!(ids(&ages, age().between(16, 200)).await, [1, 7]);
    // A text is the text of the value, of a number too.
    assert_eq!(ids(&ages, age().eq("20")).await, [1, 2]);
    assert_eq!(ids(&ages, age().is_in(["20", "abc"])).await, [1, 2, 4]);
    // An order compares values of the same type only: neither a text nor a `bool` is
    // below or above a number, and a missing key neither.
    assert_eq!(ids(&ages, age().lt(18)).await, [3]);
    assert_eq!(ids(&ages, age().gt(18)).await, [1, 7]);
    assert_eq!(ids(&ages, !age().lt(18)).await, [1, 7]);
    assert_eq!(ids(&ages, age().not_between(16, 200)).await, [3]);
    assert_eq!(ids(&ages, age().ge(true)).await, [8]);
    assert_eq!(ids(&ages, age().lt(true)).await, Vec::<i32>::new());
    // A text compares with the text of each value.
    assert_eq!(ids(&ages, age().lt("18")).await, [3, 7]);
    // A missing key and a JSON `null` are `NULL`.
    assert_eq!(ids(&ages, age().is_null()).await, [5, 6]);
    assert_eq!(ids(&ages, age().eq(None::<i64>)).await, [5, 6]);

    let sorted: Vec<i32> = Database::table(ages.as_str())
        .order_by("meta->age")
        .order_by("id")
        .pluck_many("id")
        .await
        .unwrap();

    // By the text: `100` before `15`, and `NULL` last.
    assert_eq!(sorted, [7, 3, 1, 2, 4, 8, 5, 6]);

    common::drop(&ages).await;
}

#[tokio::test]
async fn a_list_or_a_range_of_mixed_values_compares_as_text() {
    let ages = events(json!([
        { "id": 1, "meta": { "age": 1 } },
        { "id": 2, "meta": { "age": "1" } },
        { "id": 3, "meta": { "age": "a" } },
        { "id": 4, "meta": { "age": 20 } },
        { "id": 5, "meta": { "age": true } },
        { "id": 6, "meta": { "age": "5" } },
    ]))
    .await;
    let age = || col("meta->age");

    // A text in the list: every item compares with the text of the value.
    assert_eq!(ids(&ages, age().is_in(json!([1, "a"]))).await, [1, 2, 3]);
    // Numbers and a `bool`: JSON.
    assert_eq!(ids(&ages, age().is_in(json!([20, true]))).await, [4, 5]);
    assert_eq!(ids(&ages, age().is_in(json!([1]))).await, [1]);
    // A text at one end: the texts from "1" to "9".
    assert_eq!(ids(&ages, age().between(1, "9")).await, [1, 2, 4, 6]);

    common::drop(&ages).await;
}

#[tokio::test]
async fn a_key_may_have_quotes_backslashes_commas_and_lines() {
    let key = "a \"b\" \\ c,d\ne'f}g{h";
    let events = events(json!([
        { "id": 1, "meta": { key: 1, "list": [{ key: "x" }] } },
        { "id": 2, "meta": { key: 2, "list": [{ key: "y" }] } },
    ]))
    .await;

    assert_eq!(ids(&events, col(format!("meta->{key}")).eq(2)).await, [2]);
    assert_eq!(ids(&events, col(format!("meta->{key}")).gt(1)).await, [2]);
    assert_eq!(ids(&events, col(format!("meta->{key}")).eq("1")).await, [1]);
    assert_eq!(
        ids(&events, col(format!("meta->list->*->{key}")).eq("y")).await,
        [2]
    );
    assert_eq!(
        ids(&events, col(format!("meta->list->0->{key}")).is_not_null()).await,
        [1, 2]
    );

    common::drop(&events).await;
}

#[tokio::test]
async fn a_missing_key_never_matches_a_comparison() {
    let events = events(json!([{ "id": 1, "meta": { "a": 1 } }, { "id": 2, "meta": {} }])).await;

    assert_eq!(ids(&events, col("meta->a").ne(2)).await, [1]);
    assert_eq!(ids(&events, col("meta->a").ne("2")).await, [1]);

    common::drop(&events).await;
}

#[tokio::test]
async fn is_in_between_and_ilike_read_a_path() {
    let events = events(json!([
        { "id": 1, "meta": { "a": "foo" } },
        { "id": 2, "meta": { "a": "bar" } },
        { "id": 3, "meta": { "a": 10 } },
    ]))
    .await;
    let a = || col("meta->a");

    assert_eq!(ids(&events, a().is_in(["foo", "bar"])).await, [1, 2]);
    assert_eq!(ids(&events, a().is_not_in(["foo"])).await, [2, 3]);
    assert_eq!(ids(&events, a().ilike("%FO%")).await, [1]);
    assert_eq!(ids(&events, !a().ilike("%FO%")).await, [2, 3]);

    Database::table(events.as_str())
        .filter(col("id").is_in([1, 2]))
        .delete()
        .await
        .unwrap();
    Database::table(events.as_str())
        .create_many(json!([{ "id": 4, "meta": { "a": 4 } }, { "id": 5, "meta": { "a": 30 } }]))
        .await
        .unwrap();

    assert_eq!(ids(&events, a().between(5, 20)).await, [3]);
    assert_eq!(ids(&events, a().not_between(5, 20)).await, [4, 5]);

    common::drop(&events).await;
}

#[tokio::test]
async fn is_null_of_a_path_is_a_missing_key_or_a_null() {
    let events = events(json!([
        { "id": 1, "meta": { "a": null } },
        { "id": 2, "meta": {} },
        { "id": 3, "meta": { "a": 1 } },
        { "id": 4 },
    ]))
    .await;

    assert_eq!(ids(&events, col("meta->a").is_null()).await, [1, 2, 4]);
    assert_eq!(ids(&events, col("meta->a").is_not_null()).await, [3]);
    assert_eq!(
        ids(&events, col("id").eq(3) | col("meta->a").is_null()).await,
        [1, 2, 3, 4]
    );
    assert_eq!(
        ids(&events, col("id").eq(1) | col("meta->a").is_not_null()).await,
        [1, 3]
    );

    common::drop(&events).await;
}

#[tokio::test]
async fn a_path_orders_reads_and_plucks_its_text() {
    let events = events(json!([
        { "id": 1, "meta": { "title": "b" } },
        { "id": 2, "meta": { "title": "a" } },
        { "id": 3 },
    ]))
    .await;
    let by = |descending: bool| {
        let query = Database::table(events.as_str());
        let query = if descending {
            query.order_by_desc("meta->title")
        } else {
            query.order_by("meta->title")
        };

        query.nulls_last().pluck_many::<i32>("id")
    };
    let titles: Vec<Option<String>> = Database::table(events.as_str())
        .order_by("id")
        .pluck_many("meta->title")
        .await
        .unwrap();
    let kinds: Vec<Option<String>> = Database::table(events.as_str())
        .select([col("meta->title").alias("title")])
        .order_by("id")
        .pluck_many("title")
        .await
        .unwrap();

    let selected: Vec<Option<String>> = Database::table(events.as_str())
        .select(["id"])
        .select([col("meta->title")])
        .order_by("id")
        .pluck_many("meta->title")
        .await
        .unwrap();

    assert_eq!(selected, titles);
    assert_eq!(by(false).await.unwrap(), [2, 1, 3]);
    assert_eq!(by(true).await.unwrap(), [1, 2, 3]);
    assert_eq!(titles, [Some("b".into()), Some("a".into()), None]);
    assert_eq!(kinds, titles);

    common::drop(&events).await;
}

#[tokio::test]
async fn a_path_groups_by_its_text_or_by_its_alias() {
    let events = events(json!([
        { "id": 1, "meta": { "kind": "a", "a--b": ["x"] } },
        { "id": 2, "meta": { "kind": "a", "a--b": ["x"] } },
        { "id": 3, "meta": { "kind": "b", "a--b": ["y"] } },
        { "id": 4, "meta": { "kind": "a" } },
        { "id": 5 },
    ]))
    .await;
    // The same path in `SELECT`, `GROUP BY` and `ORDER BY`, among values.
    let paths = || {
        Database::table(events.as_str())
            .select([
                col("meta->kind").alias("kind"),
                col("meta->a--b->0").alias("first"),
                col("*").count().alias("total"),
            ])
            .filter(col("id").lt(5))
            .group_by(["meta->kind", "meta->a--b->0"])
    };
    let rows = paths()
        .order_by("meta->kind")
        .order_by("meta->a--b->0")
        .find_many()
        .await
        .unwrap();
    let groups: Vec<(String, Option<String>, i64)> = rows
        .iter()
        .map(|row| {
            (
                row.get("kind").unwrap(),
                row.get("first").unwrap(),
                row.get("total").unwrap(),
            )
        })
        .collect();
    let of_a: Vec<Option<String>> = paths()
        .having(col("meta->kind").eq("a"))
        .order_by("meta->a--b->0")
        .pluck_many("first")
        .await
        .unwrap();

    assert_eq!(
        groups,
        [
            ("a".into(), Some("x".into()), 2),
            ("a".into(), None, 1),
            ("b".into(), Some("y".into()), 1),
        ]
    );
    assert_eq!(of_a, [Some("x".into()), None]);
    assert_eq!(paths().count().await.unwrap(), 3);

    // An alias that is not a column of the table groups too.
    let kinds = || {
        Database::table(events.as_str())
            .select([
                col("meta->kind").alias("kind"),
                col("*").count().alias("total"),
            ])
            .group_by(["kind"])
    };
    let rows = kinds()
        .order_by_desc("kind")
        .nulls_last()
        .find_many()
        .await
        .unwrap();
    let totals: Vec<(Option<String>, i64)> = rows
        .iter()
        .map(|row| (row.get("kind").unwrap(), row.get("total").unwrap()))
        .collect();
    let repeated: Vec<String> = kinds()
        .having(col("*").count().gt(1))
        .pluck_many("kind")
        .await
        .unwrap();

    assert_eq!(
        totals,
        [(Some("b".into()), 1), (Some("a".into()), 3), (None, 1)]
    );
    assert_eq!(repeated, ["a"]);
    assert_eq!(kinds().count().await.unwrap(), 3);

    common::drop(&events).await;
}

#[tokio::test]
async fn an_order_of_every_item_compares_values_of_the_same_type_too() {
    let events = events(json!([
        { "id": 1, "meta": { "ages": [20, "abc"] } },
        { "id": 2, "meta": { "ages": ["10"] } },
        { "id": 3, "meta": { "ages": [true] } },
        { "id": 4, "meta": { "ages": [15, 30] } },
    ]))
    .await;
    let ages = || col("meta->ages->*");

    assert_eq!(ids(&events, ages().lt(18)).await, [4]);
    assert_eq!(ids(&events, ages().gt(18)).await, [1, 4]);
    assert_eq!(ids(&events, ages().ge(true)).await, [3]);

    common::drop(&events).await;
}

#[tokio::test]
async fn unaccent_ignores_the_accents_of_a_pattern() {
    let events = events(json!([
        { "id": 1, "name": "Café", "meta": { "title": "Ação" } },
        { "id": 2, "name": "Lima", "meta": { "title": "Other" } },
        { "id": 3, "name": "50 off" },
        { "id": 4, "name": "50% off" },
        { "id": 5, "name": "axb" },
        { "id": 6, "name": "a_b" },
        { "id": 7, "name": "x\\y" },
    ]))
    .await;
    let installed: Option<i32> =
        Database::raw("SELECT 1 FROM pg_extension WHERE extname = 'unaccent'")
            .scalar()
            .await
            .unwrap();

    assert!(
        installed.is_some(),
        "the database of the tests needs `CREATE EXTENSION unaccent`: `cargo xtask check` makes it"
    );
    assert_eq!(
        ids(&events, col("name").ilike("%cafe%")).await,
        Vec::<i32>::new()
    );
    assert_eq!(
        ids(&events, col("name").ilike("%cafe%").unaccent()).await,
        [1]
    );
    assert_eq!(
        ids(&events, col("meta->title").contains("acao").unaccent()).await,
        [1]
    );

    let searched: Vec<i32> = Database::table(events.as_str())
        .search(["name", "meta->title"], "CAFE")
        .unaccent()
        .pluck_many("id")
        .await
        .unwrap();

    assert_eq!(searched, [1]);

    // `unaccent` makes `％` a `%`, `＿` a `_` and `＼` a `\`: they stay text.
    for (text, expected) in [("50％", [4]), ("a＿b", [6]), ("x＼", [7])] {
        let found: Vec<i32> = Database::table(events.as_str())
            .search(["name"], text)
            .unaccent()
            .order_by("id")
            .pluck_many("id")
            .await
            .unwrap();

        assert_eq!(found, expected, "{text}");
    }

    let wild: Vec<i32> = Database::table(events.as_str())
        .filter(col("name").like("L_ma").unaccent())
        .pluck_many("id")
        .await
        .unwrap();

    assert_eq!(wild, [2]);

    common::drop(&events).await;
}

#[tokio::test]
async fn search_finds_the_text_in_any_field_and_an_empty_text_adds_nothing() {
    let events = events(json!([
        { "id": 1, "name": "foo", "meta": { "title": "x" } },
        { "id": 2, "name": "x", "meta": { "title": "FOO" } },
        { "id": 3, "name": "x", "meta": { "title": "x" } },
        { "id": 4, "name": "50% off", "meta": { "title": "x" } },
    ]))
    .await;
    let search = |text: &str| {
        Database::table(events.as_str())
            .search(["name", "meta->title"], text)
            .order_by("id")
            .pluck_many::<i32>("id")
    };

    assert_eq!(search("foo").await.unwrap(), [1, 2]);
    assert_eq!(search("").await.unwrap(), [1, 2, 3, 4]);
    // `%` is only itself.
    assert_eq!(search("%").await.unwrap(), [4]);

    common::drop(&events).await;
}

/// Articles, whose words PostgreSQL splits in `english` by default.
async fn articles() -> String {
    setup();

    let articles = table("id int PRIMARY KEY, title text, body text").await;

    Database::table(articles.as_str())
        .create_many(json!([
            { "id": 1, "title": "Rust query builder", "body": "Write queries in Rust" },
            { "id": 2, "title": "Cooking", "body": "Running a kitchen with builders" },
            { "id": 3, "title": "Java", "body": null },
            { "id": 4, "title": "Builder of builders", "body": "builder, builder and builder" },
            { "id": 5, "title": "Bancos de dados", "body": "Um banco guarda dados" },
        ]))
        .await
        .unwrap();
    articles
}

#[tokio::test]
async fn full_text_finds_the_words_of_the_columns_in_their_language() {
    let articles = articles().await;
    let found = |search: FullText| ids(&articles, search);

    // `english` finds `queries` and `builders` for `query builder`, and `running` for `run`.
    assert_eq!(
        found(full_text(["title", "body"], "query builder")).await,
        [1]
    );
    assert_eq!(found(full_text(["body"], "run")).await, [2]);
    assert_eq!(
        found(full_text(["body"], "run").language("simple")).await,
        Vec::<i32>::new()
    );
    assert_eq!(
        found(full_text(["title"], "bancos").language("portuguese")).await,
        [5]
    );
    // The words next to each other, in order.
    assert_eq!(
        found(full_text(["title"], "query builder").phrase()).await,
        [1]
    );
    assert_eq!(
        found(full_text(["title"], "builder query").phrase()).await,
        Vec::<i32>::new()
    );
    // As a search engine: `-` leaves a word out, and `or` joins two.
    assert_eq!(
        found(full_text(["title", "body"], "builder -rust").websearch()).await,
        [2, 4]
    );
    assert_eq!(
        found(full_text(["title", "body"], "java or cooking").websearch()).await,
        [2, 3]
    );
    // A `NULL` column is an empty text, not a `NULL` search.
    assert_eq!(found(full_text(["title", "body"], "java")).await, [3]);
    // An empty text matches no row.
    assert_eq!(found(full_text(["title"], "")).await, Vec::<i32>::new());
    assert_eq!(
        ids(&articles, col("id").eq(5) | full_text(["title"], "java")).await,
        [3, 5]
    );
    assert_eq!(
        ids(&articles, full_text(["title"], "java") | col("id").eq(5)).await,
        [3, 5]
    );
    assert_eq!(
        ids(&articles, !full_text(["title", "body"], "builder")).await,
        [3, 5]
    );

    common::drop(&articles).await;
}

#[tokio::test]
async fn full_text_orders_by_its_relevance_the_most_relevant_first() {
    let articles = articles().await;
    let search = full_text(["title", "body"], "builder");
    let rows = Database::table(articles.as_str())
        .select(["id"])
        .select([search.relevance().alias("score")])
        .filter(search.clone())
        .order_by(search)
        .find_many()
        .await
        .unwrap();
    let ranked: Vec<(i32, f64)> = rows
        .iter()
        .map(|row| (row.get("id").unwrap(), row.get("score").unwrap()))
        .collect();

    assert_eq!(ranked.len(), 3);
    assert_eq!(ranked[0].0, 4);
    assert!(
        ranked.windows(2).all(|pair| pair[0].1 >= pair[1].1),
        "{ranked:?}"
    );

    common::drop(&articles).await;
}

#[tokio::test]
async fn merge_json_replaces_the_keys_of_the_object_and_keeps_the_others() {
    let events = events(json!([
        { "id": 1 },
        { "id": 2, "meta": { "a": 1, "b": { "c": 1 } } },
        { "id": 3, "meta": { "a": { "x": 1, "y": 2 } } },
    ]))
    .await;
    let merge = |id: i32, object: Json| {
        Database::table(events.as_str())
            .filter(col("id").eq(id))
            .merge_json("meta", object)
    };

    let merged = merge(1, json!({ "crawled": true })).await.unwrap();

    merge(2, json!({ "a": 2, "d": 3 })).await.unwrap();
    merge(3, json!({ "a": { "z": 3 } })).await.unwrap();

    assert_eq!(merged.len(), 1);
    assert_eq!(
        merged[0].get::<Json>("meta").unwrap(),
        json!({ "crawled": true })
    );
    assert_eq!(
        metas(&events).await,
        [
            json!({ "crawled": true }),
            json!({ "a": 2, "b": { "c": 1 }, "d": 3 }),
            json!({ "a": { "z": 3 } }),
        ]
    );

    common::drop(&events).await;
}

#[tokio::test]
async fn merge_json_goes_with_the_other_columns_of_the_update() {
    let events = events(json!([{ "id": 1, "name": "old", "meta": { "a": 1 } }])).await;

    let changed = Database::table(events.as_str())
        .filter(col("id").eq(1))
        .update(json!({ "name": "new" }))
        .merge_json("meta", json!({ "b": 2 }))
        .await
        .unwrap();

    assert_eq!(changed[0].get::<String>("name").unwrap(), "new");
    assert_eq!(
        changed[0].get::<Json>("meta").unwrap(),
        json!({ "a": 1, "b": 2 })
    );

    common::drop(&events).await;
}

#[tokio::test]
async fn two_merges_at_once_keep_both_keys() {
    let events = events(json!([{ "id": 1, "meta": {} }])).await;
    let merge = |object: Json| {
        let events = events.clone();

        tokio::spawn(async move {
            Database::table(events)
                .filter(col("id").eq(1))
                .merge_json("meta", object)
                .await
                .unwrap()
        })
    };

    let (first, second) = tokio::join!(merge(json!({ "a": 1 })), merge(json!({ "b": 2 })));

    first.unwrap();
    second.unwrap();
    assert_eq!(metas(&events).await, [json!({ "a": 1, "b": 2 })]);

    common::drop(&events).await;
}

#[tokio::test]
async fn increment_json_counts_a_missing_key_or_a_null_column_as_zero() {
    let events = events(json!([
        { "id": 1, "meta": { "other": "x" } },
        { "id": 2 },
        { "id": 3, "meta": { "count": 5 } },
        { "id": 4, "meta": { "count": 5 } },
    ]))
    .await;
    let of = |id: i32| Database::table(events.as_str()).filter(col("id").eq(id));

    let first = of(1).increment_json("meta->count", 1).await.unwrap();

    of(2).increment_json("meta->count", 1).await.unwrap();
    of(3).increment_json("meta->count", 3).await.unwrap();
    of(4).decrement_json("meta->count", 2).await.unwrap();

    assert_eq!(
        first[0].get::<Json>("meta").unwrap(),
        json!({ "other": "x", "count": 1 })
    );
    assert_eq!(
        metas(&events).await,
        [
            json!({ "other": "x", "count": 1 }),
            json!({ "count": 1 }),
            json!({ "count": 8 }),
            json!({ "count": 3 }),
        ]
    );
    assert!(
        of(9)
            .increment_json("meta->count", 1)
            .await
            .unwrap()
            .is_empty()
    );

    common::drop(&events).await;
}

#[tokio::test]
async fn increment_json_makes_the_objects_of_a_nested_path() {
    let events = events(json!([
        { "id": 1, "meta": {} },
        { "id": 2, "meta": { "stats": { "count": 1, "other": true } } },
    ]))
    .await;

    Database::table(events.as_str())
        .increment_json("meta->stats->count", 1)
        .await
        .unwrap();

    assert_eq!(
        metas(&events).await,
        [
            json!({ "stats": { "count": 1 } }),
            json!({ "stats": { "count": 2, "other": true } }),
        ]
    );

    common::drop(&events).await;
}

#[tokio::test]
async fn a_json_null_is_an_empty_object_for_the_json_writes() {
    let events = events(json!([
        { "id": 1, "meta": null },
        { "id": 2, "meta": { "stats": null } },
        { "id": 3, "meta": { "stats": 5 } },
    ]))
    .await;

    // `null` in the column of a row is JSON, not `NULL`.
    Database::raw(RawSql::unchecked(format!(
        "UPDATE {events} SET meta = 'null'::jsonb WHERE id = 1"
    )))
    .execute()
    .await
    .unwrap();
    Database::table(events.as_str())
        .increment_json("meta->stats->views", 1)
        .await
        .unwrap();

    assert_eq!(
        metas(&events).await,
        [
            json!({ "stats": { "views": 1 } }),
            json!({ "stats": { "views": 1 } }),
            // A number on the way stays.
            json!({ "stats": 5 }),
        ]
    );

    Database::raw(RawSql::unchecked(format!(
        "UPDATE {events} SET meta = 'null'::jsonb WHERE id = 1"
    )))
    .execute()
    .await
    .unwrap();
    Database::table(events.as_str())
        .filter(col("id").eq(1))
        .merge_json("meta", json!({ "a": 1 }))
        .await
        .unwrap();

    assert_eq!(metas(&events).await[0], json!({ "a": 1 }));

    common::drop(&events).await;
}

#[tokio::test]
async fn a_json_column_changes_as_a_jsonb_one() {
    setup();

    let events = table("id int PRIMARY KEY, meta json").await;

    Database::table(events.as_str())
        .create(json!({ "id": 1, "meta": { "a": 1 } }))
        .await
        .unwrap();
    Database::table(events.as_str())
        .merge_json("meta", json!({ "b": 2 }))
        .await
        .unwrap();
    Database::table(events.as_str())
        .increment_json("meta->c->d", 3)
        .await
        .unwrap();

    assert_eq!(ids(&events, col("meta->b").eq(2)).await, [1]);
    assert_eq!(
        metas(&events).await,
        [json!({ "a": 1, "b": 2, "c": { "d": 3 } })]
    );

    common::drop(&events).await;
}

#[tokio::test]
async fn twenty_increments_at_once_all_count() {
    let events = events(json!([{ "id": 1 }])).await;
    let mut tasks = tokio::task::JoinSet::new();

    for _ in 0..20 {
        let events = events.clone();

        tasks.spawn(async move {
            Database::table(events)
                .filter(col("id").eq(1))
                .increment_json("meta->count", 1)
                .await
                .unwrap()
        });
    }

    while let Some(task) = tasks.join_next().await {
        task.unwrap();
    }

    assert_eq!(metas(&events).await, [json!({ "count": 20 })]);

    common::drop(&events).await;
}
