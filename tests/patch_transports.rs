#[path = "support/mcp.rs"]
mod mcp;
mod support;

use axum::body::to_bytes;
use axum::http::StatusCode;
use mcp::Mcp;
use serde_json::{Value, json};
use support::{Rest, Sandbox};

impl Rest {
    async fn create(&self, path: &str, body: Value) -> Value {
        self.json("POST", path, body, StatusCode::CREATED).await
    }

    async fn patch(&self, path: &str, body: Value) -> Value {
        self.json("PATCH", path, body, StatusCode::OK).await
    }
}

fn assert_fields(response: &Value, expected: Value) {
    for (field, expected) in expected.as_object().unwrap() {
        assert_eq!(response.get(field), Some(expected), "field {field}");
    }
}

struct Resource<'a> {
    path: String,
    tool: &'a str,
    key: &'a str,
    identifiers: Value,
}

impl Resource<'_> {
    fn send_patch(&self, mcp: &mut Mcp, body: Value) -> Value {
        let mut arguments = self.identifiers.as_object().unwrap().clone();
        arguments.extend(body.as_object().unwrap().clone());
        mcp.tool(self.tool, Value::Object(arguments))
    }

    fn patch_mcp(&self, mcp: &mut Mcp, body: Value) -> Value {
        let response = self.send_patch(mcp, body);
        assert_ne!(response["isError"], true, "{response}");
        assert!(response["structuredContent"][self.key].is_object());
        response["structuredContent"][self.key].clone()
    }

    async fn assert_error(
        &self,
        rest: &Rest,
        mcp: &mut Mcp,
        body: Value,
        status: StatusCode,
        code: &str,
        field: Option<&str>,
    ) {
        let api = rest.json("PATCH", &self.path, body.clone(), status).await;
        let mcp = self.send_patch(mcp, body);
        assert_eq!(mcp["isError"], true);
        for error in [&api["error"], &mcp["structuredContent"]["error"]] {
            assert_eq!(error["code"], code);
            if let Some(field) = field {
                assert_eq!(error["details"]["field"], field);
            }
        }
    }
}

fn id(value: &Value) -> &str {
    value["id"].as_str().unwrap()
}

#[tokio::test]
async fn rest_and_mcp_share_partial_update_semantics() {
    let sandbox = Sandbox::new();
    let context = sandbox.context().await;
    let data = context.config.data_dir.clone();
    let rest = Rest::new(context).await;

    let item = rest
        .create(
            "/items",
            json!({
                "name":"Test sweater", "brand":"Original", "notes":"Keep folded",
                "usage_contexts":["winter", "work, formal"],
                "condition_issues":["loose button, left cuff"]
            }),
        )
        .await;
    let trip = rest
        .create(
            "/trips",
            json!({
                "name":"Test trip", "destination":"Rome", "notes":"Window seat"
            }),
        )
        .await;
    let trip_items_path = format!("/trips/{}/items", id(&trip));
    let entry = rest.create(&trip_items_path, json!({
        "item_id":id(&item), "planned_day":"day-1", "status":"planned", "notes":"Wear on train"
    })).await;
    let tag = rest
        .create(
            "/tags",
            json!({
                "tag_type":"nfc", "external_identifier":"fixture-tag", "label":"Original label",
                "bound_entity_type":"item", "bound_entity_id":id(&item), "notes":"Inside the box"
            }),
        )
        .await;
    let item = Resource {
        path: format!("/items/{}", id(&item)),
        tool: "wardrobe.update_item",
        key: "item",
        identifiers: json!({"item_id":id(&item)}),
    };
    let trip = Resource {
        path: format!("/trips/{}", id(&trip)),
        tool: "wardrobe.update_trip",
        key: "trip",
        identifiers: json!({"trip_id":id(&trip)}),
    };
    let entry = Resource {
        path: format!("{trip_items_path}/{}", id(&entry)),
        tool: "wardrobe.update_trip_item",
        key: "trip_item",
        identifiers: json!({"trip_id":trip.identifiers["trip_id"],"trip_item_id":id(&entry)}),
    };
    let tag = Resource {
        path: format!("/tags/{}", id(&tag)),
        tool: "wardrobe.update_physical_tag",
        key: "tag",
        identifiers: json!({"tag_id":id(&tag)}),
    };
    let mut mcp = Mcp::new(&data);

    // Every resource must retain a populated notes field when only a neighboring field changes.
    for (resource, change, clear, cleared, notes) in [
        (
            &item,
            json!({"brand":"New label"}),
            json!({"brand":null}),
            "brand",
            "Keep folded",
        ),
        (
            &trip,
            json!({"destination":"Milan"}),
            json!({"destination":null}),
            "destination",
            "Window seat",
        ),
        (
            &entry,
            json!({"planned_day":"day-2"}),
            json!({"planned_day":null}),
            "planned_day",
            "Wear on train",
        ),
        (
            &tag,
            json!({"label":"New label"}),
            json!({"label":null}),
            "label",
            "Inside the box",
        ),
    ] {
        let from_rest = rest.patch(&resource.path, change.clone()).await;
        assert_fields(&from_rest, change.clone());
        assert_eq!(from_rest["notes"], notes);

        let from_mcp = resource.patch_mcp(&mut mcp, json!({}));
        assert_fields(&from_mcp, change.clone());
        assert_eq!(from_mcp["notes"], notes);

        let from_mcp = resource.patch_mcp(&mut mcp, clear.clone());
        assert_fields(&from_mcp, clear.clone());
        assert_eq!(from_mcp["notes"], notes);

        let from_rest = rest.patch(&resource.path, json!({})).await;
        assert_fields(&from_rest, clear);
        assert_eq!(from_rest["notes"], notes);

        let from_mcp = resource.patch_mcp(&mut mcp, change.clone());
        assert_fields(&from_mcp, change);
        assert_eq!(from_mcp["notes"], notes);

        let from_rest = rest.patch(&resource.path, json!({"notes":null})).await;
        assert_fields(&from_rest, json!({"notes":null}));
        assert!(from_rest.get(cleared).is_some_and(|value| !value.is_null()));
        assert_fields(
            &resource.patch_mcp(&mut mcp, json!({})),
            json!({"notes":null}),
        );
    }

    for (resource, fields) in [
        (
            &item,
            &[
                "name",
                "needs_repair",
                "usage_contexts",
                "recorded_use_dates",
                "condition_issues",
            ][..],
        ),
        (&trip, &["name"][..]),
        (
            &tag,
            &[
                "tag_type",
                "external_identifier",
                "bound_entity_type",
                "bound_entity_id",
            ][..],
        ),
    ] {
        for field in fields {
            resource
                .assert_error(
                    &rest,
                    &mut mcp,
                    json!({(*field):null}),
                    StatusCode::BAD_REQUEST,
                    "INVALID_REQUEST",
                    Some(field),
                )
                .await;
        }
    }

    item.assert_error(
        &rest,
        &mut mcp,
        json!({"current_location_id":null}),
        StatusCode::BAD_REQUEST,
        "USE_MOVE_ENDPOINT",
        None,
    )
    .await;

    assert_fields(
        &rest.patch(&item.path, json!({"season":"summer"})).await,
        json!({
            "season":"summer", "condition_issues":["loose button, left cuff"]
        }),
    );
    let seasonal = item.patch_mcp(&mut mcp, json!({}));
    let contexts = seasonal["usage_contexts"].as_array().unwrap();
    assert_eq!(contexts.len(), 2);
    assert!(contexts.contains(&json!("summer")));
    assert!(contexts.contains(&json!("work, formal")));

    assert_fields(
        &item.patch_mcp(&mut mcp, json!({"season":null})),
        json!({"season":null, "usage_contexts":["work, formal"]}),
    );
    assert_fields(
        &rest
            .patch(&item.path, json!({"season":"winter","usage_contexts":[]}))
            .await,
        json!({"season":null, "usage_contexts":[], "condition_issues":["loose button, left cuff"]}),
    );
}

async fn assert_missing_trip_item(
    rest: &Rest,
    mcp: &mut Mcp,
    trip_id: &str,
    trip_item_id: &str,
    code: &str,
) {
    let path = format!("/trips/{trip_id}/items/{trip_item_id}");
    for (method, tool, body) in [
        (
            "PATCH",
            "wardrobe.update_trip_item",
            json!({"notes":"Unexpected change"}),
        ),
        ("DELETE", "wardrobe.remove_trip_item", json!({})),
    ] {
        let response = rest
            .json(method, &path, body.clone(), StatusCode::NOT_FOUND)
            .await;
        assert_eq!(response["error"]["code"], code, "{method} {path}");
        assert_fields(
            &response["error"]["details"],
            json!({
                "trip_id":trip_id, "trip_item_id":trip_item_id
            }),
        );

        let mut arguments = body;
        arguments["trip_id"] = json!(trip_id);
        arguments["trip_item_id"] = json!(trip_item_id);
        let reply = mcp.tool(tool, arguments);
        assert_eq!(reply["isError"], true, "{tool}: {reply}");
        let error = &reply["structuredContent"]["error"];
        assert_eq!(error["code"], code, "{tool}: {error}");
        assert!(
            error["request_id"]
                .as_str()
                .is_some_and(|id| !id.is_empty())
        );
    }
}

#[tokio::test]
async fn nested_trip_mutations_respect_the_parent_and_affected_row_count() {
    let sandbox = Sandbox::new();
    let context = sandbox.context().await;
    let data = context.config.data_dir.clone();
    let rest = Rest::new(context).await;
    let mut mcp = Mcp::new(&data);

    let item = rest
        .create("/items", json!({"name":"Fixture garment"}))
        .await;
    let trip = rest.create("/trips", json!({"name":"Fixture trip"})).await;
    let other = rest
        .create("/trips", json!({"name":"Unrelated fixture trip"}))
        .await;
    let trip_id = id(&trip);
    let other_id = id(&other);
    let trip_path = format!("/trips/{trip_id}");
    let other_path = format!("/trips/{other_id}");
    let entries_path = format!("{trip_path}/items");
    let other_entries_path = format!("{other_path}/items");

    // The same garment belongs to both trips, with distinct packing entries.
    let entry = rest
        .create(
            &entries_path,
            json!({"item_id":id(&item),"notes":"Original note"}),
        )
        .await;
    let other_entry = rest
        .create(
            &other_entries_path,
            json!({"item_id":id(&item),"notes":"Unrelated note"}),
        )
        .await;
    let entry_id = id(&entry);
    let other_entry_id = id(&other_entry);
    let entry_path = format!("{entries_path}/{entry_id}");

    let updated = rest
        .patch(&entry_path, json!({"notes":"Updated over REST"}))
        .await;
    assert_fields(
        &updated,
        json!({"id":entry_id,"trip_id":trip_id,"notes":"Updated over REST"}),
    );
    let reply = mcp.tool(
        "wardrobe.update_trip_item",
        json!({"trip_id":trip_id,"trip_item_id":entry_id,"planned_day":"day-2"}),
    );
    assert_ne!(reply["isError"], true, "{reply}");
    let updated = &reply["structuredContent"]["trip_item"];
    assert_fields(
        updated,
        json!({
            "id":entry_id,"trip_id":trip_id,"notes":"Updated over REST","planned_day":"day-2"
        }),
    );

    for (parent, child, code) in [
        ("absent-fixture-trip", entry_id, "TRIP_NOT_FOUND"),
        (trip_id, "absent-fixture-entry", "TRIP_ITEM_NOT_FOUND"),
        (other_id, entry_id, "TRIP_ITEM_NOT_FOUND"),
        (trip_id, other_entry_id, "TRIP_ITEM_NOT_FOUND"),
    ] {
        assert_missing_trip_item(&rest, &mut mcp, parent, child, code).await;
    }
    let entries = rest
        .json("GET", &entries_path, Value::Null, StatusCode::OK)
        .await;
    assert_eq!(entries["trip_items"], json!([updated]));
    let unrelated = rest
        .json("GET", &other_entries_path, Value::Null, StatusCode::OK)
        .await;
    assert_eq!(unrelated["trip_items"], json!([other_entry]));
    let unrelated_trip = rest
        .json("GET", &other_path, Value::Null, StatusCode::OK)
        .await;
    assert_eq!(unrelated_trip, other);

    let removed = rest.exchange("DELETE", &entry_path, Value::Null).await;
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);
    assert!(to_bytes(removed.into_body(), 1).await.unwrap().is_empty());
    assert_missing_trip_item(&rest, &mut mcp, trip_id, entry_id, "TRIP_ITEM_NOT_FOUND").await;
    let entries = rest
        .json("GET", &entries_path, Value::Null, StatusCode::OK)
        .await;
    assert_eq!(entries["trip_items"], json!([]));
    let unrelated = rest
        .json("GET", &other_entries_path, Value::Null, StatusCode::OK)
        .await;
    assert_eq!(unrelated["trip_items"], json!([other_entry]));

    let removed = mcp.tool(
        "wardrobe.remove_trip_item",
        json!({"trip_id":other_id,"trip_item_id":other_entry_id}),
    );
    assert_ne!(removed["isError"], true, "{removed}");
    assert_fields(
        &removed["structuredContent"],
        json!({
            "removed":true,"trip_id":other_id,"trip_item_id":other_entry_id
        }),
    );
    assert_missing_trip_item(
        &rest,
        &mut mcp,
        other_id,
        other_entry_id,
        "TRIP_ITEM_NOT_FOUND",
    )
    .await;
    let entries = rest
        .json("GET", &other_entries_path, Value::Null, StatusCode::OK)
        .await;
    assert_eq!(entries["trip_items"], json!([]));
    let saved_item = rest
        .json(
            "GET",
            &format!("/items/{}", id(&item)),
            Value::Null,
            StatusCode::OK,
        )
        .await;
    assert_eq!(saved_item, item);
}
