use super::*;
use crate::Value;

/// A query of a table on no connection: enough for its SQL.
fn table(name: &str) -> QueryBuilder {
    QueryBuilder::new(
        Target::Connection(Err(DatabaseError::NotConfigured {
            connection: "none".into(),
        })),
        name.to_string(),
        Location::caller(),
    )
}

fn sql(query: &QueryBuilder) -> String {
    match query.to_sql() {
        Ok(statement) => statement.sql().to_string(),
        Err(error) => format!("error: {error}"),
    }
}

fn values(query: &QueryBuilder) -> Vec<Value> {
    query
        .to_sql()
        .map(|statement| statement.values().to_vec())
        .unwrap_or_default()
}

#[test]
fn a_table_reads_every_column() {
    assert_eq!(sql(&table("users")), r#"SELECT * FROM "users""#);
    assert_eq!(
        sql(&table("orders as o")),
        r#"SELECT * FROM "orders" AS "o""#
    );
}

#[test]
fn select_quotes_its_names_and_aliases() {
    let query = table("users").select(["id", "users.email as contact", "users.*"]);

    assert_eq!(
        sql(&query),
        r#"SELECT "id", "users"."email" AS "contact", "users".* FROM "users""#
    );
}

#[test]
fn each_filter_is_its_own_group() {
    let query = table("users")
        .filter(col("active").eq(true))
        .filter(col("role").eq("admin") | col("role").eq("owner"));

    assert_eq!(
        sql(&query),
        r#"SELECT * FROM "users" WHERE "active" = $1 AND ("role" = $2 OR "role" = $3)"#
    );
    assert_eq!(
        values(&query),
        [
            Value::Bool(true),
            Value::Text("admin".into()),
            Value::Text("owner".into())
        ]
    );
}

#[test]
fn and_binds_before_or_as_in_rust() {
    let query = table("posts")
        .filter(col("status").eq("featured") | (col("votes").ge(50) & col("draft").eq(false)));

    assert_eq!(
        sql(&query),
        r#"SELECT * FROM "posts" WHERE ("status" = $1 OR ("votes" >= $2 AND "draft" = $3))"#
    );

    let query = table("posts").filter((col("a").eq(1) | col("b").eq(2)) & col("c").eq(3));

    assert_eq!(
        sql(&query),
        r#"SELECT * FROM "posts" WHERE ("a" = $1 OR "b" = $2) AND "c" = $3"#
    );
}

#[test]
fn not_wraps_its_condition() {
    let query = table("users").filter(!(col("role").eq("admin") | col("banned").eq(true)));

    assert_eq!(
        sql(&query),
        r#"SELECT * FROM "users" WHERE NOT ("role" = $1 OR "banned" = $2)"#
    );
    assert_eq!(
        sql(&table("users").filter(!!col("a").eq(1))),
        r#"SELECT * FROM "users" WHERE "a" = $1"#
    );
}

#[test]
fn every_comparison_has_its_operator() {
    let query = table("t").filter(
        col("a").ne(1)
            & col("b").gt(2)
            & col("c").ge(3)
            & col("d").lt(4)
            & col("e").le(5)
            & col("f").like("A%")
            & col("g").ilike("b%"),
    );

    assert_eq!(
        sql(&query),
        r#"SELECT * FROM "t" WHERE "a" <> $1 AND "b" > $2 AND "c" >= $3 AND "d" < $4 AND "e" <= $5 AND "f" LIKE $6 AND "g" ILIKE $7"#
    );
}

#[test]
fn none_compares_as_null() {
    let query = table("users")
        .filter(col("company_id").eq(None::<u64>))
        .filter(col("deleted_at").ne(None::<String>));

    assert_eq!(
        sql(&query),
        r#"SELECT * FROM "users" WHERE "company_id" IS NULL AND "deleted_at" IS NOT NULL"#
    );
    assert!(values(&query).is_empty());

    let query = table("users").filter(col("a").is_null() & col("b").is_not_null());

    assert_eq!(
        sql(&query),
        r#"SELECT * FROM "users" WHERE "a" IS NULL AND "b" IS NOT NULL"#
    );
}

#[test]
fn a_column_compares_with_a_column() {
    let query = table("posts").filter(col("updated_at").gt(col("posts.created_at")));

    assert_eq!(
        sql(&query),
        r#"SELECT * FROM "posts" WHERE "updated_at" > "posts"."created_at""#
    );
}

#[test]
fn text_helpers_escape_their_wildcards_and_ignore_the_case() {
    let query = table("users")
        .filter(col("name").starts_with("50%_"))
        .filter(col("email").ends_with("@example.com"))
        .filter(col("bio").contains("a\\b"));

    assert_eq!(
        sql(&query),
        r#"SELECT * FROM "users" WHERE "name" ILIKE $1 AND "email" ILIKE $2 AND "bio" ILIKE $3"#
    );
    assert_eq!(
        values(&query),
        [
            Value::Text("50\\%\\_%".into()),
            Value::Text("%@example.com".into()),
            Value::Text("%a\\\\b%".into())
        ]
    );
}

#[test]
fn if_some_skips_a_none() {
    let query = table("users")
        .filter(col("role").eq_if_some(None::<String>))
        .filter(col("name").contains_if_some(Some("lima")))
        .filter(col("email").contains_if_some(None::<&str>))
        .filter(col("bio").contains_if_some(Some("")));

    assert_eq!(
        sql(&query),
        r#"SELECT * FROM "users" WHERE "name" ILIKE $1"#
    );
}

#[test]
fn a_list_is_one_array() {
    let query = table("users")
        .filter(col("id").is_in([3, 7, 42]))
        .filter(col("status").is_not_in(vec!["draft", "archived"]));

    assert_eq!(
        sql(&query),
        r#"SELECT * FROM "users" WHERE "id" = ANY($1) AND "status" <> ALL($2)"#
    );
    assert_eq!(
        values(&query)[0],
        Value::List(vec![Value::Int(3), Value::Int(7), Value::Int(42)])
    );

    let empty: Vec<u64> = Vec::new();

    assert_eq!(
        sql(&table("users").filter(col("id").is_in(empty))),
        r#"SELECT * FROM "users" WHERE "id" = ANY($1)"#
    );
    assert!(sql(&table("users").filter(col("id").is_in(7))).starts_with("error:"));
}

#[test]
fn a_subquery_keeps_the_order_of_the_values() {
    let following = table("follows")
        .select(["followed_id"])
        .filter(col("follower_id").eq(7));
    let query = table("posts")
        .filter(col("published").eq(true))
        .filter(col("user_id").is_in(following))
        .limit(10);

    assert_eq!(
        sql(&query),
        r#"SELECT * FROM "posts" WHERE "published" = $1 AND "user_id" IN (SELECT "followed_id" FROM "follows" WHERE "follower_id" = $2) LIMIT $3"#
    );
    assert_eq!(
        values(&query),
        [Value::Bool(true), Value::Int(7), Value::UInt(10)]
    );
}

#[test]
fn exists_reads_a_subquery_with_columns_of_the_outer_one() {
    let orders = table("orders").filter(col("orders.user_id").eq(col("users.id")));
    let query = table("users").filter(!exists(orders.clone()) | exists(orders));

    assert_eq!(
        sql(&query),
        r#"SELECT * FROM "users" WHERE (NOT (EXISTS (SELECT * FROM "orders" WHERE "orders"."user_id" = "users"."id")) OR EXISTS (SELECT * FROM "orders" WHERE "orders"."user_id" = "users"."id"))"#
    );
}

#[test]
fn between_includes_both_ends() {
    let query = table("users")
        .filter(col("votes").between(1, 100))
        .filter(col("weight").not_between(col("min"), col("max")));

    assert_eq!(
        sql(&query),
        r#"SELECT * FROM "users" WHERE "votes" BETWEEN $1 AND $2 AND "weight" NOT BETWEEN "min" AND "max""#
    );
}

#[test]
fn raw_parts_keep_their_values_in_place() {
    let query = table("players")
        .select(["name"])
        .select_raw(raw("score * ? AS boosted").bind(2))
        .filter(raw("score * ? > ?").bind(1.5).bind(1000) & col("active").eq(true))
        .order_by_raw(raw("score * ? DESC").bind(3));

    assert_eq!(
        sql(&query),
        r#"SELECT "name", score * $1 AS boosted FROM "players" WHERE (score * $2 > $3) AND "active" = $4 ORDER BY score * $5 DESC"#
    );
    assert_eq!(
        values(&query),
        [
            Value::Int(2),
            Value::Float(1.5),
            Value::Int(1000),
            Value::Bool(true),
            Value::Int(3)
        ]
    );

    let named = table("users").filter(raw("?? = ?").bind("email").bind("ana@example.com"));

    assert_eq!(sql(&named), r#"SELECT * FROM "users" WHERE ("email" = $1)"#);
    assert_eq!(values(&named), [Value::Text("ana@example.com".into())]);
}

#[test]
fn a_raw_part_never_hides_or_escapes_the_rest_of_the_query() {
    let commented = table("users")
        .from_raw("users -- every user")
        .filter(col("deleted_at").is_null());

    assert_eq!(
        sql(&commented),
        "SELECT * FROM users -- every user\n WHERE \"deleted_at\" IS NULL"
    );

    for query in [
        table("users").filter(raw("true) OR (true")),
        table("users").select_raw("count(*"),
        table("users").order_by_raw("name)"),
    ] {
        assert!(sql(&query).contains("parenthesis"), "{}", sql(&query));
    }

    let quoted = table("users").filter(raw("name <> ')' AND note <> '--'"));

    assert!(!sql(&quoted).starts_with("error:"));
}

#[test]
fn none_compares_only_by_equality() {
    for query in [
        table("users").filter(col("expires_at").gt(None::<String>)),
        table("users").filter(col("name").like(None::<String>)),
        table("users").filter(col("age").between(None::<u8>, 30)),
    ] {
        assert!(
            sql(&query).contains("only `eq()` and `ne()`"),
            "{}",
            sql(&query)
        );
    }
}

#[test]
fn a_value_that_serde_cannot_write_is_an_error() {
    let map = std::collections::BTreeMap::from([((1, 2), 3)]);
    let unwritable = table("users")
        .filter(col("id").eq(1))
        .filter(col("meta").eq(map.clone()));
    let in_raw = table("users").filter(raw("a = ? AND b = ?").bind(1).bind(map));

    assert!(
        sql(&unwritable).contains("the 2nd value"),
        "{}",
        sql(&unwritable)
    );
    assert!(sql(&in_raw).contains("the 2nd value"), "{}", sql(&in_raw));
}

#[test]
fn a_mistake_of_a_subquery_is_the_mistake_of_the_query() {
    let broken = table("orders").select(["user_id"]).nulls_last();
    let query = table("users").filter(col("id").is_in(broken));

    assert!(sql(&query).contains("call `order_by()` first"));
}

#[test]
fn a_raw_part_writes_values_as_question_marks() {
    let numbered = table("users").filter(raw("meta ? $1").bind("vip"));
    let missing = table("users").filter(raw("a = ? AND b = ?").bind(1));

    assert!(sql(&numbered).contains("not `$1`"));
    assert!(sql(&missing).starts_with("error:"));
}

#[test]
fn orders_add_up_and_nulls_change_the_one_before() {
    let query = table("users")
        .order_by("name")
        .order_by_desc("age")
        .nulls_last()
        .latest("created_at")
        .oldest("id")
        .nulls_first()
        .order_by_raw("length(name)")
        .nulls_last();

    assert_eq!(
        sql(&query),
        r#"SELECT * FROM "users" ORDER BY "name" ASC, "age" DESC NULLS LAST, "created_at" DESC, "id" ASC NULLS FIRST, length(name) NULLS LAST"#
    );
}

#[test]
fn a_dollar_in_a_name_is_not_a_value() {
    let query = table("t").filter(col("price$1").eq(5));

    assert_eq!(sql(&query), r#"SELECT * FROM "t" WHERE "price$1" = $1"#);
    assert_eq!(values(&query), [Value::Int(5)]);
}

#[test]
fn nulls_without_an_order_is_an_error() {
    let query = table("users").nulls_last().order_by("name");

    assert!(sql(&query).contains("call `order_by()` first"));
}

#[test]
fn limit_and_offset_are_values() {
    let query = table("users").order_by("id").limit(20).offset(40);

    assert_eq!(
        sql(&query),
        r#"SELECT * FROM "users" ORDER BY "id" ASC LIMIT $1 OFFSET $2"#
    );
    assert_eq!(values(&query), [Value::UInt(20), Value::UInt(40)]);
}

#[test]
fn when_changes_the_query_only_when_it_should() {
    let query = table("users")
        .when(true, |query| query.filter(col("a").eq(1)))
        .when(false, |query| query.filter(col("b").eq(2)))
        .when_some(Some(5_u64), |query, limit| query.limit(limit))
        .when_some(None::<u64>, |query, offset| query.offset(offset));

    assert_eq!(
        sql(&query),
        r#"SELECT * FROM "users" WHERE "a" = $1 LIMIT $2"#
    );
}

#[test]
fn a_name_that_is_not_a_name_never_reaches_the_sql() {
    for query in [
        table("users; DROP TABLE users"),
        table("users").select(["count(*)"]),
        table("users").filter(col("email\" OR 1=1 --").eq(1)),
        table("users").order_by("name; DROP TABLE users"),
        table("users").from("a b c d"),
        table(""),
        table("users").filter(col("").eq(1)),
        table("users").order_by(""),
    ] {
        assert!(sql(&query).starts_with("error:"), "{}", sql(&query));
    }
}

#[test]
fn debug_shows_the_sql_but_never_the_values() {
    let query = table("users").filter(col("password").eq("hunter2"));
    let condition = col("token").eq("secret-token");

    assert!(!format!("{query:?}").contains("hunter2"));
    assert!(format!("{query:?}").contains(r#"\"password\" = ?"#));
    assert!(!format!("{condition:?}").contains("secret-token"));
    assert!(!format!("{:?}", raw("a = ?").bind("secret-token")).contains("secret-token"));
}

#[test]
fn the_generated_reads_route_as_reads() {
    let read = compile::select(&table("users").filter(col("id").eq(1)).query).map(|sql| sql.text);

    assert!(read.is_ok_and(|sql| crate::sql::is_read(&sql)));

    // A name that is a word of a write sends the read to the primary: slower, never wrong.
    let named =
        compile::select(&table("into").filter(col("update").eq(1)).query).map(|sql| sql.text);

    assert!(named.is_ok_and(|sql| !crate::sql::is_read(&sql)));
}

mod writes {
    use serde_json::json;

    use super::*;
    use crate::query::compile::{self, Conflict, Rows};
    use crate::query::condition::Expr;
    use crate::query::write::Row;

    fn text(statement: Result<Statement, DatabaseError>) -> String {
        match statement {
            Ok(statement) => statement.sql().to_string(),
            Err(error) => format!("error: {error}"),
        }
    }

    #[test]
    fn the_timeout_reaches_the_statement_of_each_query() {
        let timeout = std::time::Duration::from_secs(5);
        let query = || table("users").timeout(timeout);
        let timeouts = [
            query().to_sql().map(|statement| statement.timeout()),
            query()
                .create(json!({ "name": "Ana" }))
                .to_sql()
                .map(|statement| statement.timeout()),
            query()
                .filter(col("id").eq(7))
                .update(json!({ "name": "Lima" }))
                .to_sql()
                .map(|statement| statement.timeout()),
        ];

        for found in timeouts {
            assert_eq!(found.ok().flatten(), Some(timeout));
        }
        assert_eq!(
            table("users")
                .to_sql()
                .ok()
                .and_then(|statement| statement.timeout()),
            None
        );
    }

    #[test]
    fn create_writes_the_columns_in_the_order_of_their_names() {
        let create = table("users").create(json!({ "name": "Ana", "email": "ana@example.com" }));

        assert_eq!(
            text(create.to_sql()),
            r#"INSERT INTO "users" ("email", "name") VALUES ($1, $2) RETURNING *"#
        );
    }

    #[test]
    fn create_without_columns_writes_the_defaults() {
        let create = table("users").create(json!({}));

        assert_eq!(
            text(create.to_sql()),
            r#"INSERT INTO "users" DEFAULT VALUES RETURNING *"#
        );
    }

    #[test]
    fn set_writes_an_expression_in_place_of_the_value() {
        let create = table("users")
            .select(["id"])
            .create(json!({ "name": "Ana", "code": "x" }))
            .set("code", raw("upper(?)").bind("ana"))
            .set("created_at", raw("now()"));
        let statement = create
            .to_sql()
            .unwrap_or_else(|_| Statement::new("", Vec::new()));

        assert_eq!(
            statement.sql(),
            r#"INSERT INTO "users" ("name", "code", "created_at") VALUES ($1, (upper($2)), (now())) RETURNING "id""#
        );
        assert_eq!(
            statement.values(),
            [Value::Text("Ana".into()), Value::Text("ana".into())]
        );
    }

    #[test]
    fn create_takes_one_row_and_create_many_a_list() {
        let list = table("users").create(json!([{ "name": "Ana" }]));
        let number = table("users").create(7);

        assert!(text(list.to_sql()).contains("use `create_many()`"));
        assert!(text(number.to_sql()).contains("a struct or a JSON object"));
    }

    #[test]
    fn many_rows_take_default_for_a_missing_column() {
        let rows = [
            crate::query::write::tests_row(json!({ "name": "Ana", "age": 30 })),
            crate::query::write::tests_row(json!({ "name": "Lima" })),
        ];
        let sql = compile::insert(
            &table("users").query,
            "create_many",
            &rows,
            &[],
            &Conflict::Fail,
            true,
        )
        .map(|sql| sql.text);

        assert_eq!(
            sql.unwrap_or_default(),
            r#"INSERT INTO "users" ("age", "name") VALUES (?, ?), (DEFAULT, ?) RETURNING *"#
        );
    }

    #[test]
    fn upsert_updates_the_columns_asked_or_nothing() {
        let rows = [crate::query::write::tests_row(
            json!({ "departure": "Lima", "price": 99 }),
        )];
        let unique = ["departure".to_string()];
        let price = ["price".to_string()];
        let query = &table("flights").query;
        let update = Conflict::Update {
            unique: &unique,
            update: &price,
        };
        let nothing = Conflict::Update {
            unique: &unique,
            update: &[],
        };

        assert_eq!(
            compile::insert(query, "upsert", &rows, &[], &update, false)
                .map(|sql| sql.text)
                .unwrap_or_default(),
            r#"INSERT INTO "flights" ("departure", "price") VALUES (?, ?) ON CONFLICT ("departure") DO UPDATE SET "price" = EXCLUDED."price""#
        );
        assert_eq!(
            compile::insert(query, "upsert", &rows, &[], &nothing, false)
                .map(|sql| sql.text)
                .unwrap_or_default(),
            r#"INSERT INTO "flights" ("departure", "price") VALUES (?, ?) ON CONFLICT ("departure") DO NOTHING"#
        );
        assert_eq!(
            compile::insert(query, "create", &rows, &[], &Conflict::Ignore, true)
                .map(|sql| sql.text)
                .unwrap_or_default(),
            r#"INSERT INTO "flights" ("departure", "price") VALUES (?, ?) ON CONFLICT DO NOTHING RETURNING *"#
        );
    }

    #[test]
    fn update_returns_the_rows_and_none_sets_null() {
        let update = table("users")
            .filter(col("id").eq(7))
            .update(json!({ "name": "Lima", "deleted_at": null }));
        let statement = update
            .to_sql()
            .unwrap_or_else(|_| Statement::new("", Vec::new()));

        assert_eq!(
            statement.sql(),
            r#"UPDATE "users" SET "deleted_at" = $1, "name" = $2 WHERE "id" = $3 RETURNING *"#
        );
        assert_eq!(
            statement.values(),
            [Value::Null, Value::Text("Lima".into()), Value::Int(7)]
        );
    }

    #[test]
    fn update_keeps_the_select_and_the_order_of_the_query() {
        let update = table("users")
            .select(["users.id"])
            .select_raw(raw("? AS tag").bind("x"))
            .filter(col("age").ge(18))
            .order_by_desc("users.id")
            .order_by_raw(raw("abs(score - ?)").bind(5))
            .update(json!({ "name": "Lima" }))
            .set("score", raw("score + ?").bind(1));
        let statement = update
            .to_sql()
            .unwrap_or_else(|_| Statement::new("", Vec::new()));

        assert_eq!(
            statement.sql(),
            r#"WITH "users" AS (UPDATE "users" SET "name" = $1, "score" = (score + $2) WHERE "age" >= $3 RETURNING *) SELECT "users"."id", $4 AS tag FROM "users" ORDER BY "users"."id" DESC, abs(score - $5)"#
        );
        assert_eq!(
            statement.values(),
            [
                Value::Text("Lima".into()),
                Value::Int(1),
                Value::Int(18),
                Value::Text("x".into()),
                Value::Int(5)
            ]
        );

        let aliased = table("users as u")
            .order_by("u.id")
            .update(json!({ "a": 1 }));

        assert!(text(aliased.to_sql()).starts_with(r#"WITH "u" AS (UPDATE "users" AS "u" SET"#));
    }

    #[test]
    fn a_write_refuses_what_postgresql_would_ignore() {
        let limited = table("users").limit(1).update(json!({ "a": 1 }));
        let raw_source = table("users")
            .from_raw("generate_series(1, 3)")
            .update(json!({ "a": 1 }));
        let nothing = table("users").update(json!({}));
        let ordered = compile::delete(&table("users").order_by("id").query).map(|sql| sql.text);
        let offset = compile::delete(&table("users").offset(1).query).map(|sql| sql.text);

        assert!(text(limited.to_sql()).contains("no `limit()` or `offset()`"));
        assert!(text(raw_source.to_sql()).contains("writes to a table"));
        assert!(text(nothing.to_sql()).contains("no column to change"));
        assert!(ordered.is_err_and(|error| error.to_string().contains("no `order_by()`")));
        assert!(offset.is_err());
    }

    #[test]
    fn delete_and_increment_change_the_rows_that_match() {
        let query = table("posts").filter(col("id").eq(7));

        assert_eq!(
            compile::delete(&query.query)
                .map(|sql| sql.text)
                .unwrap_or_default(),
            r#"DELETE FROM "posts" WHERE "id" = ?"#
        );
        assert_eq!(
            compile::increment(&query.query, "increment", "views", Value::Int(2), false)
                .map(|sql| sql.text)
                .unwrap_or_default(),
            r#"UPDATE "posts" SET "views" = "views" + ? WHERE "id" = ?"#
        );
        assert_eq!(
            compile::increment(&query.query, "decrement", "views", Value::Int(2), true)
                .map(|sql| sql.text)
                .unwrap_or_default(),
            r#"UPDATE "posts" SET "views" = "views" - ? WHERE "id" = ?"#
        );
        assert!(
            compile::increment(&query.query, "increment", "views", Value::Null, false).is_err()
        );
    }

    #[test]
    fn the_first_row_is_changed_through_its_ctid() {
        let query = table("users")
            .filter(col("email").eq("ana@example.com"))
            .order_by("id");
        let sets = [("name".to_string(), Expr::Value(Value::Text("Ana".into())))];
        let sql = compile::update(&query.query, "create_or_update", &sets, Rows::First)
            .map(|sql| sql.text);

        assert_eq!(
            sql.unwrap_or_default(),
            r#"UPDATE "users" SET "name" = ? WHERE (tableoid, ctid) = (SELECT tableoid, ctid FROM "users" WHERE "email" = ? ORDER BY "id" ASC LIMIT 1 FOR UPDATE) RETURNING *"#
        );
    }

    #[test]
    fn a_row_that_another_request_changed_is_locked_and_changed_by_its_ctid() {
        let query = table("users")
            .filter(col("email").eq("ana@example.com"))
            .order_by("id");
        let sets = [("name".to_string(), Expr::Value(Value::Text("Ana".into())))];
        let lock = compile::lock_first(&query.query, "create_or_update").map(|sql| sql.text);
        let change = compile::update(
            &query.query,
            "create_or_update",
            &sets,
            Rows::At("16384", "(0,7)"),
        )
        .map(|sql| (sql.text, sql.values));

        assert_eq!(
            lock.unwrap_or_default(),
            r#"SELECT tableoid::text AS tableoid, ctid::text AS ctid FROM "users" WHERE "email" = ? ORDER BY "id" ASC LIMIT 1 FOR UPDATE"#
        );
        assert_eq!(
            change.unwrap_or_default(),
            (
                r#"UPDATE "users" SET "name" = ? WHERE tableoid = ?::text::oid AND ctid = ?::text::tid RETURNING *"#
                    .to_string(),
                vec![
                    Value::Text("Ana".into()),
                    Value::Text("16384".into()),
                    Value::Text("(0,7)".into()),
                ]
            )
        );
    }

    #[test]
    fn a_create_refuses_a_column_as_the_value_of_a_set() {
        let create = table("users")
            .create(json!({ "name": "Ana" }))
            .set("code", col("name"));

        assert!(text(create.to_sql()).contains("not a column"));
    }

    #[test]
    fn a_list_is_one_row_only_for_create_many() {
        let list = json!([{ "name": "Ana" }]);
        let wrong = |error: DatabaseError| match error {
            DatabaseError::WrongMethod { instead, .. } => instead,
            error => format!("error: {error}"),
        };

        assert_eq!(
            table("users").create(list.clone()).to_sql().map_err(wrong),
            Err("create_many".to_string())
        );
        assert!(text(table("users").update(list).to_sql()).contains("`update()` takes one row"));
    }

    #[test]
    fn the_values_of_a_batch_never_pass_the_limit_of_postgres() {
        let row: Row = (0..255)
            .map(|index| (format!("c{index}"), Value::Int(index)))
            .collect();
        let rows = vec![row; 257];
        // 255 values a row, 257 rows and the value of `RETURNING`: 65,536 in one statement.
        let builder = table("users").select_raw(raw("? AS tag").bind(1));
        let statements = builder
            .batches("create_many", &rows, &[], &Conflict::Fail, true)
            .unwrap_or_default();

        assert_eq!(statements.len(), 2);
        assert!(
            statements
                .iter()
                .all(|statement| statement.values().len() <= 65_535)
        );
    }

    #[test]
    fn rows_without_columns_go_one_at_a_time_before_the_rest() {
        let mut rows = vec![Row::new(); 1_000];

        rows.push(crate::query::write::tests_row(json!({ "name": "Ana" })));

        let statements = table("users")
            .batches("create_many", &rows, &[], &Conflict::Fail, true)
            .map(|statements| {
                statements
                    .iter()
                    .map(|statement| statement.sql().to_string())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        assert_eq!(statements.len(), 1_001);
        assert!(statements[0].ends_with("DEFAULT VALUES RETURNING *"));
        assert!(statements[1_000].ends_with(r#"("name") VALUES (?) RETURNING *"#));
    }

    #[test]
    fn every_generated_write_goes_to_the_primary() {
        let sets = [("name".to_string(), Expr::Value(Value::Text("Ana".into())))];
        let rows = [crate::query::write::tests_row(
            json!({ "email": "ana@example.com" }),
        )];
        let upsert = Conflict::Update {
            unique: &["email".to_string()],
            update: &["email".to_string()],
        };
        let writes = [
            text(table("users").create(json!({ "a": 1 })).to_sql()),
            text(table("users").update(json!({ "a": 1 })).to_sql()),
            text(
                table("users")
                    .order_by("id")
                    .update(json!({ "a": 1 }))
                    .to_sql(),
            ),
            compile::delete(&table("users").query)
                .map(|sql| sql.text)
                .unwrap_or_default(),
            compile::increment(
                &table("users").query,
                "increment",
                "views",
                Value::Int(1),
                false,
            )
            .map(|sql| sql.text)
            .unwrap_or_default(),
            compile::update(
                &table("users").query,
                "create_or_update",
                &sets,
                Rows::First,
            )
            .map(|sql| sql.text)
            .unwrap_or_default(),
            compile::insert(&table("users").query, "upsert", &rows, &[], &upsert, false)
                .map(|sql| sql.text)
                .unwrap_or_default(),
        ];

        for sql in writes {
            assert!(!sql.is_empty() && !crate::sql::is_read(&sql), "{sql}");
        }
    }

    #[test]
    fn debug_of_a_write_never_shows_its_values() {
        let create = table("users").create(json!({ "password": "hunter2" }));
        let update = table("users").update(json!({ "token": "secret-token" }));
        let many = table("users").create_many(json!([{ "token": "secret-token" }]));

        assert!(!format!("{create:?}").contains("hunter2"));
        assert!(!format!("{update:?}").contains("secret-token"));
        assert!(!format!("{many:?}").contains("secret-token"));
    }
}

mod groups {
    use super::*;
    use crate::query::compile;
    use crate::query::condition::{Aggregate, Function};

    fn aggregate(query: &QueryBuilder, function: Function, column: &str) -> String {
        let aggregate = Aggregate {
            function,
            distinct: false,
        };

        match compile::aggregate(&query.query, "aggregate", aggregate, column) {
            Ok(sql) => sql.text,
            Err(error) => format!("error: {error}"),
        }
    }

    #[test]
    fn each_join_writes_its_kind_after_the_table() {
        let on = || col("r.user_id").eq(col("u.id"));
        let query = table("users as u")
            .join("rents as r", on())
            .left_join("rents as r", on())
            .right_join("rents as r", on())
            .left_outer_join("rents as r", on())
            .right_outer_join("rents as r", on())
            .full_outer_join("rents as r", on())
            .cross_join("colors")
            .join_raw("NATURAL JOIN sizes");
        let on = r#" "rents" AS "r" ON "r"."user_id" = "u"."id""#;

        assert_eq!(
            sql(&query),
            format!(
                r#"SELECT * FROM "users" AS "u" INNER JOIN{on} LEFT JOIN{on} RIGHT JOIN{on} LEFT OUTER JOIN{on} RIGHT OUTER JOIN{on} FULL OUTER JOIN{on} CROSS JOIN "colors" NATURAL JOIN sizes"#
            )
        );
    }

    #[test]
    fn a_join_groups_an_or_and_refuses_a_name_that_is_not_a_name() {
        let query = table("users as u").left_join(
            "rents as r",
            col("r.user_id").eq(col("u.id")) | col("r.shared").eq(true),
        );
        let bad = table("users").join("rents; DROP TABLE users", col("a").eq(1));

        assert_eq!(
            sql(&query),
            r#"SELECT * FROM "users" AS "u" LEFT JOIN "rents" AS "r" ON ("r"."user_id" = "u"."id" OR "r"."shared" = $1)"#
        );
        assert!(sql(&bad).starts_with("error:"));
    }

    #[test]
    fn the_parts_of_a_query_go_in_the_order_of_sql_and_so_do_their_values() {
        let query = table("orders as o")
            .select(["u.email"])
            .select([col("o.total").sum().alias("total")])
            .join(
                "users as u",
                col("u.id").eq(col("o.user_id")) & col("u.active").eq(true),
            )
            .filter(col("o.status").eq("paid"))
            .group_by(["u.email"])
            .group_by_raw(raw("o.total > ?").bind(5))
            .having(col("o.total").sum().gt(100))
            .having(col("*").count().ge(2) | col("u.email").ends_with("@example.com"))
            .order_by_desc("total")
            .limit(20)
            .offset(40);

        assert_eq!(
            sql(&query),
            r#"SELECT "u"."email", sum("o"."total") AS "total" FROM "orders" AS "o" INNER JOIN "users" AS "u" ON "u"."id" = "o"."user_id" AND "u"."active" = $1 WHERE "o"."status" = $2 GROUP BY "u"."email", o.total > $3 HAVING sum("o"."total") > $4 AND (count(*) >= $5 OR "u"."email" ILIKE $6) ORDER BY "total" DESC LIMIT $7 OFFSET $8"#
        );
        assert_eq!(
            values(&query),
            [
                Value::Bool(true),
                Value::Text("paid".into()),
                Value::Int(5),
                Value::Int(100),
                Value::Int(2),
                Value::Text("%@example.com".into()),
                Value::UInt(20),
                Value::UInt(40),
            ]
        );
    }

    #[test]
    fn every_condition_keeps_the_aggregate_of_its_column() {
        let total = || col("total").sum();
        let conditions = [
            (total().eq(1), r#"sum("total") = $1"#),
            (total().ne(1), r#"sum("total") <> $1"#),
            (total().gt(1), r#"sum("total") > $1"#),
            (total().ge(1), r#"sum("total") >= $1"#),
            (total().lt(1), r#"sum("total") < $1"#),
            (total().le(1), r#"sum("total") <= $1"#),
            (total().is_in([1, 2]), r#"sum("total") = ANY($1)"#),
            (total().is_not_in([1, 2]), r#"sum("total") <> ALL($1)"#),
            (total().between(1, 2), r#"sum("total") BETWEEN $1 AND $2"#),
            (
                total().not_between(1, 2),
                r#"sum("total") NOT BETWEEN $1 AND $2"#,
            ),
            (total().is_null(), r#"sum("total") IS NULL"#),
            (total().is_not_null(), r#"sum("total") IS NOT NULL"#),
            (col("a").eq(total()), r#""a" = sum("total")"#),
        ];

        for (condition, expected) in conditions {
            let query = table("orders").having(condition);

            assert_eq!(
                sql(&query),
                format!(r#"SELECT * FROM "orders" HAVING {expected}"#)
            );
        }
    }

    #[test]
    fn each_aggregate_has_its_function_and_distinct() {
        // Without an alias, PostgreSQL names the column after its function.
        let query = table("orders").select([
            col("*").count(),
            col("total").avg(),
            col("total").min(),
            col("user_id").count_distinct().alias("buyers"),
            col("o.total").max().alias("highest"),
        ]);

        assert_eq!(
            sql(&query),
            r#"SELECT count(*), avg("total"), min("total"), count(DISTINCT "user_id") AS "buyers", max("o"."total") AS "highest" FROM "orders""#
        );
        assert_eq!(
            sql(&table("orders").select([col("total").alias("amount")])),
            r#"SELECT "total" AS "amount" FROM "orders""#
        );
    }

    #[test]
    fn an_alias_or_a_star_that_is_not_sql_is_refused() {
        let refused = [
            table("orders").select([col("total").sum().alias("a b")]),
            table("orders").select([col("total").sum().alias("x\"; DROP TABLE users; --")]),
            table("orders").select([col("*").sum()]),
            table("orders").select([col("orders.*").max()]),
            table("orders").having(col("*").count_distinct().gt(1)),
            table("orders").group_by(["total desc"]),
        ];

        for query in refused {
            assert!(sql(&query).starts_with("error:"), "{}", sql(&query));
        }
    }

    #[test]
    fn an_aggregate_replaces_the_select_and_leaves_out_the_order() {
        let query = table("orders")
            .select(["id"])
            .filter(col("status").eq("paid"))
            .order_by("id");

        assert_eq!(
            aggregate(&query, Function::Sum, "total"),
            r#"SELECT sum("total") AS "aggregate" FROM "orders" WHERE "status" = ?"#
        );
        assert_eq!(
            aggregate(&query, Function::Count, "*"),
            r#"SELECT count(*) AS "aggregate" FROM "orders" WHERE "status" = ?"#
        );
    }

    #[test]
    fn an_aggregate_with_a_limit_or_groups_reads_a_subquery() {
        let limited = table("orders").order_by_desc("total").limit(10);
        let grouped = table("orders")
            .group_by(["user_id"])
            .having(col("*").count().gt(1));

        assert_eq!(
            aggregate(&limited, Function::Sum, "total"),
            r#"SELECT sum("athenna_aggregate") AS "aggregate" FROM (SELECT "total" AS "athenna_aggregate" FROM "orders" ORDER BY "total" DESC LIMIT ?) AS "rows""#
        );
        // The columns stay, for an order or a group by their alias.
        let aliased = table("orders")
            .select(["user_id"])
            .select([col("total").sum().alias("revenue")])
            .group_by(["user_id"])
            .order_by_desc("revenue")
            .limit(10);

        assert_eq!(
            aggregate(&aliased, Function::Count, "*"),
            r#"SELECT count(*) AS "aggregate" FROM (SELECT "user_id", sum("total") AS "revenue" FROM "orders" GROUP BY "user_id" LIMIT ?) AS "rows""#
        );
        assert_eq!(
            aggregate(
                &table("orders").select(["name as n"]).order_by("n").limit(5),
                Function::Max,
                "total"
            ),
            r#"SELECT max("athenna_aggregate") AS "aggregate" FROM (SELECT "name" AS "n", "total" AS "athenna_aggregate" FROM "orders" ORDER BY "n" ASC LIMIT ?) AS "rows""#
        );
        assert!(
            aggregate(&table("orders").limit(5), Function::Count, "orders.*")
                .contains("reads one column")
        );
        assert_eq!(
            aggregate(&grouped, Function::Count, "*"),
            r#"SELECT count(*) AS "aggregate" FROM (SELECT 1 FROM "orders" GROUP BY "user_id" HAVING count(*) > ?) AS "rows""#
        );
        assert!(aggregate(&grouped, Function::Sum, "total").contains("can't aggregate"));
        assert!(aggregate(&grouped, Function::Count, "user_id").contains("can't aggregate"));
    }

    #[test]
    fn the_reads_of_joins_groups_and_aggregates_route_as_reads() {
        let query = table("orders as o")
            .join("users as u", col("u.id").eq(col("o.user_id")))
            .group_by(["u.id"])
            .having(col("*").count().gt(1))
            .limit(5);
        let reads = [
            sql(&query),
            aggregate(&query, Function::Count, "*"),
            aggregate(&table("orders").limit(5), Function::Max, "total"),
        ];

        for read in reads {
            assert!(
                !read.starts_with("error") && crate::sql::is_read(&read),
                "{read}"
            );
        }
    }

    #[test]
    fn a_write_refuses_joins_groups_and_aggregates() {
        use serde_json::json;

        let joined = || table("orders as o").join("users as u", col("u.id").eq(col("o.user_id")));
        let refused = [
            joined().update(json!({ "a": 1 })).to_sql(),
            table("orders")
                .group_by(["a"])
                .update(json!({ "a": 1 }))
                .to_sql(),
            table("orders")
                .having(col("*").count().gt(1))
                .create(json!({ "a": 1 }))
                .to_sql(),
            table("orders")
                .select([col("total").sum()])
                .update(json!({ "a": 1 }))
                .to_sql(),
            table("orders")
                .create(json!({ "a": 1 }))
                .set("b", col("total").sum())
                .to_sql(),
        ];

        for statement in refused {
            assert!(
                matches!(statement, Err(DatabaseError::InvalidSql { .. })),
                "{statement:?}"
            );
        }
    }

    #[test]
    fn a_query_is_a_column_of_the_select_with_its_values_first() {
        let posts = table("posts")
            .select([col("*").count()])
            .filter(col("posts.user_id").eq(col("users.id")) & col("posts.draft").eq(false));
        let query = table("users")
            .select(["name"])
            .select([posts.alias("posts_count")])
            .filter(col("active").eq(true));

        assert_eq!(
            sql(&query),
            r#"SELECT "name", (SELECT count(*) FROM "posts" WHERE "posts"."user_id" = "users"."id" AND "posts"."draft" = $1) AS "posts_count" FROM "users" WHERE "active" = $2"#
        );
        assert_eq!(values(&query), [Value::Bool(false), Value::Bool(true)]);
        assert!(format!("{query:?}").contains("posts_count"));
        assert!(!format!("{query:?}").contains("false"));

        // A bad name of the subquery fails the query, and a bad alias too.
        let bad = table("users").select([table("posts; --").alias("posts")]);
        let alias = table("users").select([table("posts").alias("a b")]);

        assert!(sql(&bad).starts_with("error:"));
        assert!(sql(&alias).starts_with("error:"));
    }

    #[test]
    fn debug_of_a_selected_column_shows_its_sql() {
        let selected: crate::Selected = col("total").sum().alias("revenue").into();

        assert_eq!(
            format!("{selected:?}"),
            r#"Selected("sum(\"total\") AS \"revenue\"")"#
        );
    }
}

mod json {
    use serde_json::json;

    use super::*;
    use crate::query::compile;

    fn list(keys: &[&str]) -> Value {
        Value::List(keys.iter().map(|key| Value::Text((*key).into())).collect())
    }

    fn filtered(condition: Condition) -> String {
        sql(&table("events").filter(condition))
    }

    #[test]
    fn a_path_reads_text_in_patterns_nulls_groups_and_orders() {
        let query = table("events")
            .select([col("meta->kind").alias("kind")])
            .filter(col("meta->title").contains("hello"))
            .filter(col("meta->a->0").is_null())
            .group_by(["meta->kind", "meta->title"])
            .order_by("meta->title");

        assert_eq!(
            sql(&query),
            r#"SELECT "meta" #>> '{"kind"}' AS "kind" FROM "events" WHERE "meta" #>> '{"title"}' ILIKE $1 AND "meta" #>> '{"a","0"}' IS NULL GROUP BY "meta" #>> '{"kind"}', "meta" #>> '{"title"}' ORDER BY "meta" #>> '{"title"}' ASC"#
        );
        assert_eq!(values(&query), [Value::Text("%hello%".into())]);
    }

    #[test]
    fn a_path_with_a_key_that_is_not_plain_sends_its_keys_as_a_value() {
        // Each key is quoted: a bare `null` would be a `NULL` of the array.
        assert_eq!(
            filtered(col("meta->null->a--b->Z_9").is_null()),
            r#"SELECT * FROM "events" WHERE "meta" #>> '{"null","a--b","Z_9"}' IS NULL"#
        );

        // One key with another character: the whole path goes as a value.
        for key in [
            "first name",
            "it's",
            "a}b",
            "a\"b",
            "a\\b",
            "a,b",
            "créditos",
            "a\u{0}",
        ] {
            let query = table("events").filter(col(format!("meta->plan->{key}")).eq("x"));

            assert_eq!(
                sql(&query),
                r#"SELECT * FROM "events" WHERE "meta" #>> $1 = $2"#,
                "{key}"
            );
            assert_eq!(values(&query)[0], list(&["plan", key]));
        }

        let json = table("events").filter(col("meta->first name").gt(1));

        assert_eq!(
            sql(&json),
            r#"SELECT * FROM "events" WHERE CASE WHEN jsonb_typeof("meta"::jsonb #> $1) = 'number' THEN "meta"::jsonb #> $2 END > $3"#
        );
        assert_eq!(
            values(&json),
            [list(&["first name"]), list(&["first name"]), Value::Int(1)]
        );
    }

    #[test]
    fn a_path_groups_by_its_text_and_is_refused_as_a_text_of_select() {
        let grouped = table("events")
            .select([col("*").count()])
            .group_by(["kind", "meta->kind"]);
        let not_plain = table("events")
            .select([col("*").count()])
            .group_by(["meta->first name"]);
        let every = table("events")
            .select([col("*").count()])
            .group_by(["meta->*->kind"]);
        let selected = table("events").select(["id", "meta->kind as kind"]);

        assert_eq!(
            sql(&grouped),
            r#"SELECT count(*) FROM "events" GROUP BY "kind", "meta" #>> '{"kind"}'"#
        );
        assert!(
            sql(&not_plain).contains("group by the alias"),
            "{}",
            sql(&not_plain)
        );
        assert!(sql(&every).contains("with `*`"), "{}", sql(&every));
        assert!(
            sql(&selected).contains(r#"col("meta->kind")"#),
            "{}",
            sql(&selected)
        );
    }

    #[test]
    fn a_number_a_bool_or_json_compares_as_json_and_a_text_as_text() {
        let read = |key: &str| format!(r#"nullif("meta"::jsonb #> '{{"{key}"}}', 'null'::jsonb)"#);
        let typed = |kind: &str| {
            format!(
                r#"CASE WHEN jsonb_typeof("meta"::jsonb #> '{{"age"}}') = '{kind}' THEN "meta"::jsonb #> '{{"age"}}' END"#
            )
        };
        let cases = [
            (col("meta->age").eq(20), format!("{} = $1", read("age"))),
            (col("meta->ok").ne(true), format!("{} <> $1", read("ok"))),
            (
                col("meta->tags").eq(json!({ "a": 1 })),
                format!("{} = $1", read("tags")),
            ),
            (
                col("meta->age").is_in([18, 20]),
                format!("{} = ANY($1)", read("age")),
            ),
            // An order compares values of the same type only.
            (
                col("meta->age").gt(18.5),
                format!("{} > $1", typed("number")),
            ),
            (col("meta->age").lt(18), format!("{} < $1", typed("number"))),
            (
                col("meta->age").le(u64::MAX),
                format!("{} <= $1", typed("number")),
            ),
            (
                col("meta->age").ge(true),
                format!("{} >= $1", typed("boolean")),
            ),
            (
                col("meta->age").lt(json!(7)),
                format!("{} < $1", typed("number")),
            ),
            (
                col("meta->age").gt(json!([1])),
                format!("{} > $1", typed("array")),
            ),
            (
                col("meta->age").gt(vec![1]),
                format!("{} > $1", typed("array")),
            ),
            (
                col("meta->age").gt(json!({ "a": 1 })),
                format!("{} > $1", typed("object")),
            ),
            (
                !col("meta->age").lt(18),
                format!("NOT ({} < $1)", typed("number")),
            ),
            (
                col("meta->age").between(18, 30.5),
                format!("{} BETWEEN $1 AND $2", typed("number")),
            ),
            (
                col("meta->age").not_between(false, true),
                format!("{} NOT BETWEEN $1 AND $2", typed("boolean")),
            ),
            (
                col("meta->age").eq("20"),
                r#""meta" #>> '{"age"}' = $1"#.to_string(),
            ),
            (
                col("meta->age").lt("20"),
                r#""meta" #>> '{"age"}' < $1"#.to_string(),
            ),
            (
                col("meta->name").is_in(["Ana", "Lima"]),
                r#""meta" #>> '{"name"}' = ANY($1)"#.to_string(),
            ),
            (
                col("meta->age").is_in(json!([1, "a"])),
                r#""meta" #>> '{"age"}' = ANY($1)"#.to_string(),
            ),
            (
                col("meta->name").between("a", "m"),
                r#""meta" #>> '{"name"}' BETWEEN $1 AND $2"#.to_string(),
            ),
            (
                col("meta->age").between(1, "9"),
                r#""meta" #>> '{"age"}' BETWEEN $1 AND $2"#.to_string(),
            ),
            (
                col("meta->age").eq(None::<i64>),
                r#""meta" #>> '{"age"}' IS NULL"#.to_string(),
            ),
            (
                col("meta->a").lt(col("meta->b")),
                r#""meta" #>> '{"a"}' < "meta" #>> '{"b"}'"#.to_string(),
            ),
        ];

        for (condition, expected) in cases {
            assert_eq!(
                filtered(condition),
                format!(r#"SELECT * FROM "events" WHERE {expected}"#)
            );
        }

        for refused in [
            col("meta->age").between(1, true),
            col("meta->age").between(1.5, false),
            col("meta->age").not_between(json!({ "a": 1 }), 9),
            col("meta->age").between(json!([1]), json!({ "a": 1 })),
        ] {
            let refused = filtered(refused);

            assert!(refused.contains("two ends of the same type"), "{refused}");
        }

        let query = table("events").filter(col("events.meta->age").eq(20));

        assert_eq!(values(&query), [Value::Int(20)]);
        assert!(sql(&query).contains(r#""events"."meta"::jsonb #> '{"age"}'"#));
    }

    #[test]
    fn a_path_with_a_star_asks_whether_one_item_matches() {
        let query = table("events").filter(col(r#"meta->*->na"me\,x"#).eq("member"));

        assert_eq!(
            sql(&query),
            r#"SELECT * FROM "events" WHERE jsonb_path_exists("meta"::jsonb, ($1::text)::jsonpath, $2)"#
        );
        assert_eq!(
            values(&query),
            [
                Value::Text(r#"$[*]."na\"me\\,x" ? (@ == $value)"#.into()),
                Value::Json(json!({ "value": "member" })),
            ]
        );

        let query = table("events").filter(!col("meta->1->*->n").gt(2));

        assert!(sql(&query).contains("WHERE NOT (jsonb_path_exists("));
        assert_eq!(
            values(&query)[0],
            Value::Text(r#"$[1][*]."n" ? (@ > $value)"#.into())
        );

        for refused in [
            table("events").filter(col("meta->*->n").contains("a")),
            table("events").filter(col("meta->*->n").is_null()),
            table("events").filter(col("meta->*->n").eq(None::<i64>)),
            table("events").filter(col("meta->*->n").is_in([1])),
            table("events").filter(col("meta->*->n").between(1, 2)),
            table("events").filter(col("meta->*->n").eq(col("id"))),
            table("events").order_by("meta->*->n"),
        ] {
            assert!(sql(&refused).contains("with `*`"), "{}", sql(&refused));
        }
    }

    #[test]
    fn a_path_needs_a_column_and_keys() {
        for name in ["meta->", "meta->->a", "a b->x", "meta.*->a", "->a"] {
            assert!(
                filtered(col(name).eq(1)).starts_with("error:"),
                "{name}: {}",
                filtered(col(name).eq(1))
            );
        }
    }

    #[test]
    fn a_path_counts_but_neither_sums_nor_averages() {
        assert_eq!(
            sql(&table("events").select([col("meta->n").count()])),
            r#"SELECT count("meta" #>> '{"n"}') FROM "events""#
        );

        for refused in [col("meta->n").sum(), col("meta->n").avg()] {
            assert!(sql(&table("events").select([refused])).contains("JSON path"));
        }

        let limited = compile::aggregate(
            &table("events").limit(10).query,
            "sum",
            crate::query::condition::Aggregate {
                function: crate::query::condition::Function::Sum,
                distinct: false,
            },
            "meta->n",
        );

        assert!(limited.is_err_and(|error| error.to_string().contains("JSON path")));
    }

    #[test]
    fn a_write_names_its_columns_without_paths() {
        let update = table("events").update(json!({ "meta->a": 1 }));
        let set = table("events").update(json!({})).set("meta->a", 1);
        let increment = compile::increment(
            &table("events").query,
            "increment",
            "meta->a",
            Value::Int(1),
            false,
        );

        assert!(update.to_sql().is_err());
        assert!(set.to_sql().is_err());
        assert!(increment.is_err());
    }

    #[test]
    fn full_text_joins_the_words_of_each_column_in_its_language() {
        let search = full_text(["title", "meta->body"], "query builder");
        let query = table("articles").filter(search);

        assert_eq!(
            sql(&query),
            r#"SELECT * FROM "articles" WHERE (to_tsvector('english', coalesce("title", '')) || to_tsvector('english', coalesce("meta" #>> '{"body"}', ''))) @@ plainto_tsquery('english', $1)"#
        );
        assert_eq!(values(&query), [Value::Text("query builder".into())]);

        let modes = [
            (
                full_text(["t"], "a").phrase(),
                "phraseto_tsquery('english', $1)",
            ),
            (
                full_text(["t"], "a").websearch(),
                "websearch_to_tsquery('english', $1)",
            ),
            (
                full_text(["t"], "a").language("portuguese").phrase(),
                "phraseto_tsquery('portuguese', $1)",
            ),
        ];

        for (search, expected) in modes {
            assert!(filtered(search.into()).ends_with(expected));
        }

        assert!(
            filtered(full_text(["t"], "a").language("portuguese").into())
                .contains("to_tsvector('portuguese', coalesce(\"t\", ''))")
        );
    }

    #[test]
    fn full_text_orders_and_selects_by_its_relevance() {
        let search = full_text(["title"], "rust");
        let rank = r#"ts_rank(to_tsvector('english', coalesce("title", '')), plainto_tsquery('english', $N))"#;
        let query = table("articles")
            .select(["title"])
            .select([search.relevance().alias("score")])
            .filter(search.clone())
            .order_by(search.clone());

        assert_eq!(
            sql(&query),
            format!(
                r#"SELECT "title", {} AS "score" FROM "articles" WHERE (to_tsvector('english', coalesce("title", ''))) @@ plainto_tsquery('english', $2) ORDER BY {} DESC"#,
                rank.replace("$N", "$1"),
                rank.replace("$N", "$3")
            )
        );
        assert_eq!(
            sql(&table("a").order_by_desc(search.clone())),
            sql(&table("a").order_by(search))
        );
    }

    #[test]
    fn full_text_refuses_a_language_that_is_not_a_name_and_no_column() {
        for language in [
            "english'; DROP TABLE users; --",
            "",
            "1english",
            "por tuguese",
        ] {
            let query = table("a").filter(full_text(["t"], "x").language(language));

            assert!(
                sql(&query).contains("text search configuration"),
                "{language}"
            );
        }

        assert!(
            sql(&table("a").filter(full_text(Vec::<String>::new(), "x")))
                .contains("at least one column")
        );
    }

    #[test]
    fn debug_of_a_search_never_shows_its_text() {
        let search = full_text(["title"], "a secret text");
        let condition: Condition = search.clone().into();
        let ordered: Ordered = search.clone().into();

        for debug in [
            format!("{search:?}"),
            format!("{condition:?}"),
            format!("{ordered:?}"),
            format!("{:?}", search.relevance()),
            format!("{:?}", table("a").filter(search.clone())),
        ] {
            assert!(!debug.contains("secret"), "{debug}");
        }

        assert!(format!("{search:?}").contains("english"));
    }

    #[test]
    fn the_sql_of_a_path_and_of_unaccent_is_a_read() {
        let query = table("users")
            .filter(col("meta->into->for").eq("key") & col("meta->nextval").lt(1))
            .search(["name", "meta->title"], "cafe")
            .unaccent();
        let read = sql(&query);

        assert!(read.contains(r"E'\\'"), "{read}");
        assert!(crate::sql::is_read(&read), "{read}");
        assert!(!crate::sql::is_read(&format!("{read} FOR UPDATE")));
    }

    #[test]
    fn search_is_one_group_of_contains_and_an_empty_text_adds_nothing() {
        let query = table("users")
            .filter(col("active").eq(true))
            .search(["name", "meta->title"], "50%_off");

        assert_eq!(
            sql(&query),
            r#"SELECT * FROM "users" WHERE "active" = $1 AND ("name" ILIKE $2 OR "meta" #>> '{"title"}' ILIKE $3)"#
        );
        assert_eq!(values(&query)[1], Value::Text(r"%50\%\_off%".into()));
        assert_eq!(
            sql(&table("users").search(["name"], "")),
            r#"SELECT * FROM "users""#
        );
        assert_eq!(
            sql(&table("users").search(Vec::<String>::new(), "ana")),
            r#"SELECT * FROM "users""#
        );
    }

    /// The pattern of `contains()` under `unaccent()`, escaped after `unaccent`.
    fn contains(n: usize) -> String {
        format!(
            r"('%' || replace(replace(replace(unaccent(${n}), E'\\', E'\\\\'), '%', E'\\%'), '_', E'\\_') || '%')"
        )
    }

    #[test]
    fn unaccent_changes_the_search_just_before_it() {
        let query = table("users")
            .search(["name", "email"], "50%_café")
            .unaccent();

        assert_eq!(
            sql(&query),
            format!(
                r#"SELECT * FROM "users" WHERE (unaccent("name") ILIKE {} OR unaccent("email") ILIKE {})"#,
                contains(1),
                contains(2)
            )
        );
        // The text without its escapes: they are made after `unaccent`.
        assert_eq!(values(&query)[0], Value::Text("50%_café".into()));
        assert_eq!(
            sql(&table("users").search(["name"], "").unaccent()),
            r#"SELECT * FROM "users""#
        );
        // The group keeps its parentheses next to another condition.
        assert_eq!(
            sql(&table("users")
                .filter(col("active").eq(true))
                .search(["name", "email"], "cafe")
                .unaccent()
                .filter(col("id").gt(1))),
            format!(
                r#"SELECT * FROM "users" WHERE "active" = $1 AND (unaccent("name") ILIKE {} OR unaccent("email") ILIKE {}) AND "id" > $4"#,
                contains(2),
                contains(3)
            )
        );

        for refused in [
            table("users").unaccent(),
            table("users")
                .search(["name"], "cafe")
                .filter(col("a").eq(1))
                .unaccent(),
            table("users")
                .search(["name"], "")
                .filter(col("a").eq(1))
                .unaccent(),
            table("users")
                .search(["name"], "cafe")
                .unaccent()
                .unaccent(),
        ] {
            assert!(sql(&refused).contains("`unaccent()`"), "{}", sql(&refused));
        }
    }

    #[test]
    fn unaccent_of_a_condition_changes_its_patterns_only() {
        let escaped =
            r"replace(replace(replace(unaccent($N), E'\\', E'\\\\'), '%', E'\\%'), '_', E'\\_')";

        assert_eq!(
            filtered(col("name").contains("cafe").unaccent()),
            format!(
                r#"SELECT * FROM "events" WHERE unaccent("name") ILIKE {}"#,
                contains(1)
            )
        );
        assert_eq!(
            filtered((col("a").like("J%") | col("meta->b").ends_with("y")).unaccent()),
            format!(
                r#"SELECT * FROM "events" WHERE (unaccent("a") LIKE ({} || '%') OR unaccent("meta" #>> '{{"b"}}') ILIKE ('%' || {}))"#,
                escaped.replace("$N", "$1"),
                escaped.replace("$N", "$2")
            )
        );
        // A wildcard inside the text: the pattern goes as it is.
        assert_eq!(
            filtered(col("a").like("J_n%").unaccent()),
            r#"SELECT * FROM "events" WHERE unaccent("a") LIKE unaccent($1)"#
        );
        assert_eq!(
            filtered(col("a").like(col("b")).unaccent()),
            r#"SELECT * FROM "events" WHERE unaccent("a") LIKE unaccent("b")"#
        );

        // A subquery keeps its own conditions.
        let patterns = table("patterns")
            .select(["text"])
            .filter(col("id").eq(1) & col("name").contains("x"));

        assert_eq!(
            filtered(col("name").ilike(patterns).unaccent()),
            r#"SELECT * FROM "events" WHERE unaccent("name") ILIKE unaccent((SELECT "text" FROM "patterns" WHERE "id" = $1 AND "name" ILIKE $2))"#
        );
        assert!(filtered(col("name").ilike(None::<String>).unaccent()).contains("`None`"));

        for refused in [
            col("name").eq("a").unaccent(),
            col("name").is_null().unaccent(),
            col("id").is_in([1]).unaccent(),
            Condition::from(full_text(["t"], "x")).unaccent(),
            (col("a").contains("x") & col("id").gt(1)).unaccent(),
        ] {
            assert!(filtered(refused).contains("`unaccent()`"));
        }
    }

    #[test]
    fn merge_json_adds_the_keys_of_an_object_in_the_update() {
        let merge = table("events")
            .filter(col("id").eq(1))
            .merge_json("meta", json!({ "a": 1 }));
        let statement = merge.to_sql().unwrap();

        assert_eq!(
            statement.sql(),
            r#"UPDATE "events" SET "meta" = (coalesce(nullif("meta"::jsonb, 'null'::jsonb), '{}'::jsonb) || $1::jsonb) WHERE "id" = $2 RETURNING *"#
        );
        assert_eq!(
            statement.values(),
            [Value::Json(json!({ "a": 1 })), Value::Int(1)]
        );

        let with_row = table("users")
            .update(json!({ "name": "Lima", "meta": { "x": 1 } }))
            .merge_json("meta", json!({ "plan": "pro" }));

        assert_eq!(
            with_row.to_sql().unwrap().sql(),
            r#"UPDATE "users" SET "name" = $1, "meta" = (coalesce(nullif("meta"::jsonb, 'null'::jsonb), '{}'::jsonb) || $2::jsonb) RETURNING *"#
        );
    }

    #[test]
    fn set_replaces_a_json_change_and_the_first_mistake_stays() {
        let replaced = table("events")
            .merge_json("meta", json!({ "a": 1 }))
            .set("meta", json!({}))
            .merge_json("meta", json!({ "b": 2 }));
        // A row that is no object fails first, whatever comes after it.
        let first = table("events").update(json!([1])).to_sql();
        let twice = table("events")
            .update(json!([1]))
            .merge_json("meta", json!({}))
            .merge_json("meta", json!({}));

        assert!(replaced.to_sql().unwrap().sql().contains("|| $1::jsonb"));
        assert!(first.is_err());
        assert_eq!(
            twice.to_sql().err().map(|error| error.to_string()),
            first.err().map(|error| error.to_string())
        );

        let twice = table("events")
            .increment_json("meta->a", 1)
            .increment_json("meta->b", 1)
            .merge_json("meta", json!({}));

        assert!(
            twice
                .to_sql()
                .is_err_and(|error| error.to_string().contains("`increment_json()`"))
        );
    }

    #[test]
    fn debug_of_a_json_write_never_shows_its_values() {
        let merge = table("events").merge_json("meta", json!({ "token": "a secret" }));
        let increment = table("events")
            .update(json!({ "name": "a secret" }))
            .increment_json("meta->secret_count", 7);

        for debug in [format!("{merge:?}"), format!("{increment:?}")] {
            assert!(
                !debug.contains("a secret") && !debug.contains("token"),
                "{debug}"
            );
        }
    }

    #[test]
    fn increment_json_makes_the_objects_of_its_path() {
        let statement = table("events")
            .increment_json("meta->stats->count", 2)
            .to_sql()
            .unwrap();

        assert_eq!(
            statement.sql(),
            r#"UPDATE "events" SET "meta" = (jsonb_set(jsonb_set(coalesce(nullif("meta"::jsonb, 'null'::jsonb), '{}'::jsonb), $1, coalesce(nullif("meta"::jsonb #> $2, 'null'::jsonb), '{}'::jsonb), true), $3, to_jsonb(coalesce(("meta"::jsonb #>> $4)::numeric, 0) + $5), true)) RETURNING *"#
        );
        assert_eq!(
            statement.values(),
            [
                list(&["stats"]),
                list(&["stats"]),
                list(&["stats", "count"]),
                list(&["stats", "count"]),
                Value::Int(2),
            ]
        );
        assert!(
            table("events")
                .decrement_json("meta->credits", 5)
                .to_sql()
                .unwrap()
                .sql()
                .contains("0) - $3), true)")
        );
    }

    #[test]
    fn a_json_write_refuses_what_it_cannot_change() {
        let refused = [
            table("events").merge_json("meta", json!([1])),
            table("events").merge_json("bad name", json!({})),
            table("events").increment_json("views", 1),
            table("events").increment_json("meta->*->n", 1),
            table("events")
                .merge_json("meta", json!({}))
                .increment_json("meta->n", 1),
            table("events")
                .update(json!({}))
                .increment_json("meta->a", 1)
                .decrement_json("meta->b", 1),
            table("events").increment_json("meta->a", None::<i64>),
            table("events").decrement_json("meta->a", None::<i64>),
        ];

        for update in refused {
            assert!(
                matches!(update.to_sql(), Err(DatabaseError::InvalidSql { .. })),
                "{update:?}"
            );
        }
    }
}

mod locks {
    use serde_json::json;

    use super::*;
    use crate::query::compile::{self, Conflict, Rows};
    use crate::query::condition::{Aggregate, Expr, Function};

    fn aggregate(query: &QueryBuilder, function: Function, column: &str) -> String {
        let aggregate = Aggregate {
            function,
            distinct: false,
        };

        match compile::aggregate(&query.query, "aggregate", aggregate, column) {
            Ok(sql) => sql.text,
            Err(error) => format!("error: {error}"),
        }
    }

    #[test]
    fn each_lock_has_its_clause_after_the_limit() {
        let jobs = || table("jobs").filter(col("id").eq(7)).limit(1).offset(2);

        assert_eq!(
            sql(&jobs().for_update()),
            r#"SELECT * FROM "jobs" WHERE "id" = $1 LIMIT $2 OFFSET $3 FOR UPDATE"#
        );
        assert!(sql(&jobs().for_no_key_update()).ends_with(" OFFSET $3 FOR NO KEY UPDATE"));
        assert!(sql(&jobs().for_share()).ends_with(" OFFSET $3 FOR SHARE"));
        assert!(sql(&jobs().for_update().no_wait()).ends_with(" FOR UPDATE NOWAIT"));
        assert!(sql(&jobs().for_share().skip_locked()).ends_with(" FOR SHARE SKIP LOCKED"));
        assert_eq!(values(&jobs().for_update()).len(), 3);
    }

    #[test]
    fn the_lock_methods_go_in_any_order_and_lock_for_update_alone() {
        let jobs = || table("jobs");
        let same = [
            (
                jobs().skip_locked().for_share(),
                jobs().for_share().skip_locked(),
            ),
            (
                jobs().no_wait().for_no_key_update(),
                jobs().for_no_key_update().no_wait(),
            ),
            (
                jobs().lock_only(["jobs"]).skip_locked().for_share(),
                jobs().for_share().skip_locked().lock_only(["jobs"]),
            ),
        ];

        for (one, other) in same {
            assert_eq!(sql(&one), sql(&other));
        }

        assert_eq!(
            sql(&jobs().skip_locked()),
            r#"SELECT * FROM "jobs" FOR UPDATE SKIP LOCKED"#
        );
        assert!(sql(&jobs().no_wait()).ends_with(" FOR UPDATE NOWAIT"));
        assert!(sql(&jobs().lock_only(["jobs"])).ends_with(r#" FOR UPDATE OF "jobs""#));
        // The last of `skip_locked()` and `no_wait()` counts, and so does the last strength.
        assert!(sql(&jobs().skip_locked().no_wait()).ends_with(" FOR UPDATE NOWAIT"));
        assert!(sql(&jobs().no_wait().skip_locked()).ends_with(" FOR UPDATE SKIP LOCKED"));
        assert!(sql(&jobs().for_share().for_update()).ends_with(" FOR UPDATE"));
        assert!(sql(&jobs().for_update().for_share()).ends_with(" FOR SHARE"));
        assert_eq!(sql(&jobs()), r#"SELECT * FROM "jobs""#);
    }

    #[test]
    fn lock_only_names_the_tables_of_a_join_by_their_alias() {
        let order = table("orders as o")
            .join("customers as c", col("c.id").eq(col("o.customer_id")))
            .for_update()
            .lock_only(["o", "c"])
            .no_wait();

        assert_eq!(
            sql(&order),
            r#"SELECT * FROM "orders" AS "o" INNER JOIN "customers" AS "c" ON "c"."id" = "o"."customer_id" FOR UPDATE OF "o", "c" NOWAIT"#
        );
        assert!(
            sql(&order.clone().lock_only(Vec::<String>::new())).ends_with(" FOR UPDATE NOWAIT")
        );

        for name in ["", "public.users", "o; DROP TABLE users", "\"o\""] {
            assert!(
                sql(&table("orders").for_update().lock_only([name])).starts_with("error:"),
                "{name}"
            );
        }
    }

    #[test]
    fn a_subquery_keeps_its_lock() {
        let next = table("jobs")
            .select(["id"])
            .filter(col("reserved_at").is_null())
            .order_by("id")
            .limit(1)
            .skip_locked();
        let update = table("jobs")
            .filter(col("id").eq(next))
            .update(json!({ "reserved_at": "2027-01-01T10:00:00Z" }));

        assert_eq!(
            update
                .to_sql()
                .map(|statement| statement.sql().to_string())
                .unwrap_or_default(),
            r#"UPDATE "jobs" SET "reserved_at" = $1 WHERE "id" = (SELECT "id" FROM "jobs" WHERE "reserved_at" IS NULL ORDER BY "id" ASC LIMIT $2 FOR UPDATE SKIP LOCKED) RETURNING *"#
        );
    }

    #[test]
    fn an_aggregate_of_a_lock_reads_the_locked_rows_from_a_subquery() {
        let pending = table("orders")
            .select(["id", "total as t"])
            .filter(col("status").eq("pending"))
            .order_by("id")
            .for_update();

        // The order chooses the rows that the lock takes, and it may use an alias of the
        // select, so both stay.
        assert_eq!(
            aggregate(&pending, Function::Count, "*"),
            r#"SELECT count(*) AS "aggregate" FROM (SELECT "id", "total" AS "t" FROM "orders" WHERE "status" = ? ORDER BY "id" ASC FOR UPDATE) AS "rows""#
        );
        assert_eq!(
            aggregate(&table("orders").for_update(), Function::Count, "*"),
            r#"SELECT count(*) AS "aggregate" FROM (SELECT 1 FROM "orders" FOR UPDATE) AS "rows""#
        );
        assert_eq!(
            aggregate(&pending, Function::Sum, "total"),
            r#"SELECT sum("athenna_aggregate") AS "aggregate" FROM (SELECT "id", "total" AS "t", "total" AS "athenna_aggregate" FROM "orders" WHERE "status" = ? ORDER BY "id" ASC FOR UPDATE) AS "rows""#
        );
        assert_eq!(
            aggregate(&pending.clone().limit(5), Function::Max, "total"),
            r#"SELECT max("athenna_aggregate") AS "aggregate" FROM (SELECT "id", "total" AS "t", "total" AS "athenna_aggregate" FROM "orders" WHERE "status" = ? ORDER BY "id" ASC LIMIT ? FOR UPDATE) AS "rows""#
        );

        let distinct = Aggregate {
            function: Function::Count,
            distinct: true,
        };

        assert_eq!(
            compile::aggregate(&pending.query, "count_distinct", distinct, "user_id")
                .map(|sql| sql.text)
                .unwrap_or_default(),
            r#"SELECT count(DISTINCT "athenna_aggregate") AS "aggregate" FROM (SELECT "id", "total" AS "t", "user_id" AS "athenna_aggregate" FROM "orders" WHERE "status" = ? ORDER BY "id" ASC FOR UPDATE) AS "rows""#
        );
    }

    #[test]
    fn an_aggregate_of_a_lock_names_the_lock_in_its_errors() {
        let locked = table("orders").for_update();

        assert!(
            aggregate(&locked, Function::Max, "orders.*")
                .contains("`aggregate()` with a lock reads one column")
        );
        assert!(
            aggregate(&locked.clone().limit(5), Function::Max, "*")
                .contains("with `limit()`, `offset()` or a lock reads one column")
        );
        assert!(
            aggregate(&table("orders").limit(5), Function::Max, "*")
                .contains("with `limit()` or `offset()` reads one column")
        );
        assert!(
            aggregate(
                &locked.clone().having(col("*").count().gt(1)),
                Function::Sum,
                "total"
            )
            .contains("reads every row: remove the lock")
        );
        assert!(
            aggregate(
                &table("orders").having(col("*").count().gt(1)).limit(5),
                Function::Sum,
                "total"
            )
            .contains("reads every row: remove `limit()` and `offset()`")
        );
        assert!(
            aggregate(
                &locked.having(col("*").count().gt(1)).limit(5),
                Function::Sum,
                "total"
            )
            .contains("reads every row: remove `limit()`, `offset()` and the lock")
        );
    }

    #[test]
    fn a_write_refuses_a_lock() {
        let locked = || table("jobs").filter(col("id").eq(7)).skip_locked();
        let sets = [("name".to_string(), Expr::Value(Value::Text("Ana".into())))];
        let rows = [crate::query::write::tests_row(json!({ "name": "Ana" }))];
        let refused = [
            text(locked().update(json!({ "a": 1 })).to_sql()),
            text(locked().create(json!({ "a": 1 })).to_sql()),
            text(locked().merge_json("meta", json!({ "a": 1 })).to_sql()),
            compile::delete(&locked().query).map_or_else(|error| error.to_string(), |sql| sql.text),
            compile::increment(&locked().query, "increment", "views", Value::Int(1), false)
                .map_or_else(|error| error.to_string(), |sql| sql.text),
            compile::update(&locked().query, "create_or_update", &sets, Rows::First)
                .map_or_else(|error| error.to_string(), |sql| sql.text),
            compile::insert(
                &locked().query,
                "upsert",
                &rows,
                &[],
                &Conflict::Ignore,
                false,
            )
            .map_or_else(|error| error.to_string(), |sql| sql.text),
            compile::writable(&table("jobs").for_share().query, "create_or_first")
                .map_or_else(|error| error.to_string(), str::to_string),
        ];

        for error in refused {
            let changes = error.contains("locks the rows it changes already")
                && error.contains("a subquery that locks");
            let inserts = error.contains("takes no lock: remove `for_update()`");

            assert!(changes || inserts, "{error}");
            assert_eq!(
                inserts,
                [
                    "`create()`",
                    "`upsert()`",
                    "`create_or_first()`",
                    "`create_or_update()`"
                ]
                .iter()
                .any(|method| error.contains(method)),
                "{error}"
            );
        }
    }

    fn text(statement: Result<Statement, DatabaseError>) -> String {
        match statement {
            Ok(statement) => statement.sql().to_string(),
            Err(error) => error.to_string(),
        }
    }

    #[test]
    fn a_lock_goes_to_the_primary_and_shows_in_debug() {
        let locked = [
            table("jobs").for_update(),
            table("jobs").for_no_key_update(),
            table("jobs").for_share().skip_locked(),
            table("jobs").no_wait(),
        ];

        for query in locked {
            let text = compile::select(&query.query)
                .map(|sql| sql.text)
                .unwrap_or_default();

            assert!(!text.is_empty() && !crate::sql::is_read(&text), "{text}");
            assert!(format!("{query:?}").contains(" FOR "), "{query:?}");
        }

        let count = aggregate(&table("jobs").for_share(), Function::Count, "*");
        let subquery =
            sql(&table("users")
                .filter(col("id").is_in(table("jobs").select(["user_id"]).for_share())));

        assert!(!crate::sql::is_read(&count), "{count}");
        assert!(!crate::sql::is_read(&subquery), "{subquery}");
    }
}
