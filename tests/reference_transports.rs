#[path = "support/mcp.rs"]
mod mcp;
mod support;

use axum::body::to_bytes;
use axum::http::StatusCode;
use mcp::Mcp;
use mywardrobehelper::db;
use serde_json::{Value, json};
use support::{Rest, Sandbox};

fn id(value: &Value) -> &str {
    value["id"].as_str().unwrap()
}

fn tag(identifier: &str, kind: &str, target: &str) -> Value {
    json!({
        "tag_type":"nfc", "external_identifier":identifier,
        "bound_entity_type":kind, "bound_entity_id":target
    })
}

fn tool_success(mcp: &mut Mcp, tool: &str, args: Value) -> Value {
    let reply = mcp.tool(tool, args);
    assert_ne!(reply["isError"], true, "{tool}: {reply}");
    reply["structuredContent"].clone()
}

fn assert_tool_error(reply: &Value, code: &str) {
    assert_eq!(reply["isError"], true, "{reply}");
    let error = &reply["structuredContent"]["error"];
    assert_eq!(error["code"], code, "{error}");
    assert!(
        error["request_id"]
            .as_str()
            .is_some_and(|id| !id.is_empty())
    );
}

#[derive(Clone, Copy)]
enum Rejection<'a> {
    Invalid(&'a str),
    Missing(&'a str),
    Conflict,
}

impl Rejection<'_> {
    fn status_and_code(self) -> (StatusCode, &'static str) {
        match self {
            Self::Invalid(_) => (StatusCode::BAD_REQUEST, "INVALID_REQUEST"),
            Self::Conflict => (StatusCode::CONFLICT, "CONFLICT"),
            Self::Missing(resource) => (
                StatusCode::NOT_FOUND,
                match resource {
                    "item" => "ITEM_NOT_FOUND",
                    "location" => "LOCATION_NOT_FOUND",
                    "trip" => "TRIP_NOT_FOUND",
                    "tag" => "TAG_NOT_FOUND",
                    _ => unreachable!("fixture resource {resource}"),
                },
            ),
        }
    }
}

struct Mutation<'a> {
    method: &'a str,
    path: &'a str,
    tool: &'a str,
    path_args: Value,
}

impl Mutation<'_> {
    async fn assert_error(&self, rest: &Rest, mcp: &mut Mcp, body: Value, reject: Rejection<'_>) {
        let mut args = body.as_object().unwrap().clone();
        args.extend(self.path_args.as_object().unwrap().clone());
        let (status, code) = reject.status_and_code();
        let http = rest.json(self.method, self.path, body, status).await;
        let tool = mcp.tool(self.tool, Value::Object(args));
        assert_eq!(http["error"]["code"], code, "{http}");
        assert_tool_error(&tool, code);
        if let Rejection::Invalid(field) = reject {
            assert_eq!(http["error"]["details"]["field"], field, "{http}");
            assert_eq!(
                tool["structuredContent"]["error"]["details"]["field"], field,
                "{tool}"
            );
        }
    }
}

#[tokio::test]
async fn rest_and_mcp_validate_expected_resource_kinds_and_stable_errors() {
    let sandbox = Sandbox::new();
    let context = sandbox.context().await;
    let data = context.config.data_dir.clone();
    let rest = Rest::new(context).await;
    let mut mcp = Mcp::new(&data);

    let location = tool_success(
        &mut mcp,
        "wardrobe.create_location",
        json!({"name":"Fixture wardrobe","location_type":"closet"}),
    );
    let location = id(&location["location"]);
    let shelf = rest
        .json(
            "POST",
            "/locations",
            json!({"name":"Fixture shelf","location_type":"shelf","parent_id":location}),
            StatusCode::CREATED,
        )
        .await;
    assert_eq!(shelf["parent_id"], location);

    let item = tool_success(
        &mut mcp,
        "wardrobe.create_item",
        json!({"name":"Fixture garment","current_location_id":id(&shelf)}),
    );
    assert_eq!(item["item"]["current_location_id"], id(&shelf));
    let item = id(&item["item"]);

    let move_path = format!("/items/{item}/move");
    let movement = rest
        .json(
            "POST",
            &move_path,
            json!({"to_location_id":location}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(movement["from_location_id"], id(&shelf));
    assert_eq!(movement["to_location_id"], location);
    let history_path = format!("/items/{item}/movements");

    let trip = rest
        .json(
            "POST",
            "/trips",
            json!({"name":"Fixture trip"}),
            StatusCode::CREATED,
        )
        .await;
    let trip = id(&trip);
    let trip_path = format!("/trips/{trip}/items");
    let entry = tool_success(
        &mut mcp,
        "wardrobe.add_trip_item",
        json!({"trip_id":trip,"item_id":item}),
    );
    assert_eq!(entry["trip_item"]["trip_id"], trip);
    assert_eq!(entry["trip_item"]["item_id"], item);

    let register_tag = Mutation {
        method: "POST",
        path: "/tags",
        tool: "wardrobe.register_physical_tag",
        path_args: json!({}),
    };
    let registered_tag = rest
        .json(
            "POST",
            "/tags",
            tag("fixture-tag", "item", item),
            StatusCode::CREATED,
        )
        .await;
    let tag_id = id(&registered_tag);
    let tag_path = format!("/tags/{tag_id}");
    let update_tag = Mutation {
        method: "PATCH",
        path: &tag_path,
        tool: "wardrobe.update_physical_tag",
        path_args: json!({"tag_id":tag_id}),
    };
    let rebound = tool_success(
        &mut mcp,
        update_tag.tool,
        json!({"tag_id":tag_id,"bound_entity_type":"location","bound_entity_id":location}),
    );
    assert_eq!(rebound["tag"]["bound_entity_id"], location);
    assert_eq!(rebound["tag"]["bound_entity_type"], "location");

    for (mutation, mut body, field, target, incompatible) in [
        (
            Mutation {
                method: "POST",
                path: "/items",
                tool: "wardrobe.create_item",
                path_args: json!({}),
            },
            json!({"name":"Invalid fixture garment"}),
            "current_location_id",
            "location",
            item,
        ),
        (
            Mutation {
                method: "POST",
                path: "/locations",
                tool: "wardrobe.create_location",
                path_args: json!({}),
            },
            json!({"name":"Invalid fixture shelf","location_type":"shelf"}),
            "parent_id",
            "location",
            item,
        ),
        (
            Mutation {
                method: "POST",
                path: &move_path,
                tool: "wardrobe.move_item",
                path_args: json!({"item_id":item}),
            },
            json!({}),
            "to_location_id",
            "location",
            item,
        ),
        (
            Mutation {
                method: "POST",
                path: &trip_path,
                tool: "wardrobe.add_trip_item",
                path_args: json!({"trip_id":trip}),
            },
            json!({}),
            "item_id",
            "item",
            location,
        ),
        (
            Mutation {
                path_args: json!({}),
                ..register_tag
            },
            tag("invalid-item-tag", "item", item),
            "bound_entity_id",
            "item",
            location,
        ),
        (
            Mutation {
                path_args: json!({}),
                ..register_tag
            },
            tag("invalid-location-tag", "location", location),
            "bound_entity_id",
            "location",
            item,
        ),
        (update_tag, json!({}), "bound_entity_id", "location", item),
    ] {
        for (reference, rejection) in [
            ("absent-fixture-reference", Rejection::Missing(target)),
            (" \t ", Rejection::Invalid(field)),
            (incompatible, Rejection::Conflict),
        ] {
            body[field] = json!(reference);
            mutation
                .assert_error(&rest, &mut mcp, body.clone(), rejection)
                .await;
        }
    }
    for (trip_id, path_segment, reject) in [
        (
            "missing-fixture-trip",
            "missing-fixture-trip",
            Rejection::Missing("trip"),
        ),
        (" \t ", "%20%09%20", Rejection::Invalid("trip_id")),
    ] {
        Mutation {
            method: "POST",
            path: &format!("/trips/{path_segment}/items"),
            tool: "wardrobe.add_trip_item",
            path_args: json!({"trip_id":trip_id}),
        }
        .assert_error(&rest, &mut mcp, json!({"item_id":item}), reject)
        .await;
    }

    register_tag
        .assert_error(
            &rest,
            &mut mcp,
            tag("fixture-tag", "location", location),
            Rejection::Conflict,
        )
        .await;
    register_tag
        .assert_error(
            &rest,
            &mut mcp,
            tag("invalid-type", "trip", trip),
            Rejection::Invalid("bound_entity_type"),
        )
        .await;
    Mutation {
        method: "POST",
        path: "/tags/resolve",
        tool: "wardrobe.resolve_physical_tag",
        path_args: json!({}),
    }
    .assert_error(
        &rest,
        &mut mcp,
        json!({"tag_type":"nfc","external_identifier":"missing-fixture-tag"}),
        Rejection::Missing("tag"),
    )
    .await;

    let saved_tag = rest
        .json("GET", &tag_path, Value::Null, StatusCode::OK)
        .await;
    assert_eq!(saved_tag["bound_entity_id"], location);
    let history = rest
        .json("GET", &history_path, Value::Null, StatusCode::OK)
        .await;
    assert_eq!(history["movements"].as_array().unwrap().len(), 1);
    let entries = rest
        .json("GET", &trip_path, Value::Null, StatusCode::OK)
        .await;
    assert_eq!(entries["trip_items"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn competing_reference_writes_and_item_deletes_leave_no_dangling_rows() {
    let sandbox = Sandbox::new();
    let context = sandbox.context().await;
    let database = context.layout.database_file.clone();
    let data = context.config.data_dir.clone();
    let rest = Rest::new(context).await;
    let mut mcp = Mcp::new(&data);
    let trip = rest
        .json(
            "POST",
            "/trips",
            json!({"name":"Fixture trip"}),
            StatusCode::CREATED,
        )
        .await;
    let trip_path = format!("/trips/{}/items", id(&trip));

    for trial in 0..8 {
        let item = rest
            .json(
                "POST",
                "/items",
                json!({"name":"Race fixture item"}),
                StatusCode::CREATED,
            )
            .await;
        let item_id = id(&item);
        if trial % 2 == 0 {
            let item_args = json!({"item_id":item_id});
            let mcp_delete = item_args.clone();
            let delete = tokio::task::spawn_blocking(move || {
                let reply = tool_success(&mut mcp, "wardrobe.delete_item", mcp_delete);
                (mcp, reply)
            });
            let (add, deleted) = tokio::join!(rest.exchange("POST", &trip_path, item_args), delete);
            let result;
            (mcp, result) = deleted.unwrap();
            assert_eq!(result["removed"], true);
            match add.status() {
                StatusCode::CREATED => {}
                StatusCode::NOT_FOUND => {
                    let bytes = to_bytes(add.into_body(), 65_536).await.unwrap();
                    let error: Value = serde_json::from_slice(&bytes).unwrap();
                    assert_eq!(error["error"]["code"], "ITEM_NOT_FOUND");
                }
                status => panic!("REST item reference race returned {status}"),
            }
        } else {
            let bindings = tag(&format!("race-tag-{trial}"), "item", item_id);
            let register = tokio::task::spawn_blocking(move || {
                let reply = mcp.tool("wardrobe.register_physical_tag", bindings);
                (mcp, reply)
            });
            let item_path = format!("/items/{item_id}");
            let (deleted, registered) =
                tokio::join!(rest.exchange("DELETE", &item_path, Value::Null), register);
            assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
            let reply;
            (mcp, reply) = registered.unwrap();
            if reply["isError"] == true {
                assert_tool_error(&reply, "ITEM_NOT_FOUND");
            } else {
                assert_eq!(
                    reply["structuredContent"]["tag"]["bound_entity_id"],
                    item_id
                );
            }
        }
    }

    // Read the stored tables directly to prove no stale relationship is hidden
    // by a presentation-layer filter.
    let mut connection = db::open_connection(&database).await.unwrap();
    for table in ["trip_items", "physical_tags", "items"] {
        let count: i64 =
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM {table}")))
                .fetch_one(&mut connection)
                .await
                .unwrap();
        assert_eq!(count, 0, "rows left in {table} after concurrent deletes");
    }
}
