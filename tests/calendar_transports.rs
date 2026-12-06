#[path = "support/mcp.rs"]
mod mcp;
mod support;

use axum::http::StatusCode;
use mcp::Mcp;
use mywardrobehelper::db;
use serde_json::{Value, json};
use support::{Rest, Sandbox};

#[derive(Clone, Copy)]
struct Mutation<'a> {
    path: &'a str,
    method: &'a str,
    tool: &'a str,
    identifier: Option<(&'a str, &'a str)>,
}

impl Mutation<'_> {
    fn request(self, mcp: &mut Mcp, mut fields: Value) -> Value {
        if let Some((key, id)) = self.identifier {
            fields[key] = json!(id);
        }
        mcp.tool(self.tool, fields)
    }

    async fn assert_invalid(self, rest: &Rest, mcp: &mut Mcp, field: &str, body: Value) {
        let api = rest
            .json(
                self.method,
                self.path,
                body.clone(),
                StatusCode::BAD_REQUEST,
            )
            .await;
        let reply = self.request(mcp, body);
        assert_eq!(reply["isError"], true, "{}: {reply}", self.tool);
        let mcp_error = &reply["structuredContent"]["error"];
        assert!(
            mcp_error["request_id"]
                .as_str()
                .is_some_and(|id| !id.is_empty())
        );
        for error in [&api["error"], mcp_error] {
            assert_eq!(error["code"], "INVALID_REQUEST", "{error}");
            assert_eq!(error["details"]["field"], field, "{error}");
        }
    }
}

fn assert_fields(response: &Value, expected: Value) {
    for (field, value) in expected.as_object().unwrap() {
        assert_eq!(response.get(field), Some(value), "field {field}");
    }
}

fn id(value: &Value) -> &str {
    value["id"].as_str().unwrap()
}

fn call_ok(mcp: &mut Mcp, tool: &str, fields: Value) -> Value {
    let reply = mcp.tool(tool, fields);
    assert_ne!(reply["isError"], true, "{tool}: {reply}");
    reply["structuredContent"].clone()
}

#[tokio::test]
async fn item_calendar_dates_round_trip_and_legacy_values_can_be_repaired_independently() {
    let sandbox = Sandbox::new();
    let context = sandbox.context().await;
    let database = context.layout.database_file.clone();
    let data = context.config.data_dir.clone();
    let rest = Rest::new(context).await;
    let mut mcp = Mcp::new(&data);

    let item = rest
        .json(
            "POST",
            "/items",
            json!({
                "name":"Calendar fixture garment", "production_date":"2024",
                "acquired_on":"2000-02-29", "last_cleaned_on":"2024-02-29",
                "last_repaired_on":"2024-04-30", "remembered_last_used":"last winter",
                "recorded_use_dates":["2028-02-29","2000-02-29","2028-02-29"]
            }),
            StatusCode::CREATED,
        )
        .await;
    let item_id = id(&item);
    let path = format!("/items/{item_id}");
    assert_fields(
        &item,
        json!({
            "production_date":"2024", "acquired_on":"2000-02-29", "last_cleaned_on":"2024-02-29",
            "last_repaired_on":"2024-04-30", "remembered_last_used":"last winter",
            "recorded_use_dates":["2000-02-29","2028-02-29"]
        }),
    );
    let mcp_item = call_ok(&mut mcp, "wardrobe.get_item", json!({"item_id":item_id}));
    assert_eq!(mcp_item["item"], item);

    let create = Mutation {
        path: "/items",
        method: "POST",
        tool: "wardrobe.create_item",
        identifier: None,
    };
    let patch = Mutation {
        path: &path,
        method: "PATCH",
        tool: "wardrobe.update_item",
        identifier: Some(("item_id", item_id)),
    };
    for (field, value) in [
        ("production_date", json!("0000")),
        ("production_date", json!("2024-02-30")),
        ("acquired_on", json!("1900-02-29")),
        ("acquired_on", json!("2024")),
        ("last_cleaned_on", json!("2024-04-31")),
        ("last_repaired_on", json!("2024-02-29T00:00:00Z")),
        ("recorded_use_dates", json!(["2000-02-29", "2026-02-29"])),
    ] {
        create
            .assert_invalid(
                &rest,
                &mut mcp,
                field,
                json!({"name":"Invalid fixture garment",(field):value}),
            )
            .await;
        patch
            .assert_invalid(&rest, &mut mcp, field, json!({(field):value}))
            .await;
    }
    let unchanged = rest.json("GET", &path, Value::Null, StatusCode::OK).await;
    assert_eq!(unchanged, item);
    let items = rest
        .json("GET", "/items", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(items["items"].as_array().unwrap().len(), 1);

    let response = call_ok(
        &mut mcp,
        patch.tool,
        json!({
            "item_id":item_id, "production_date":"2400-02-29", "last_cleaned_on":null
        }),
    );
    assert_fields(
        &response["item"],
        json!({
            "production_date":"2400-02-29", "last_cleaned_on":null, "acquired_on":"2000-02-29"
        }),
    );
    let saved = rest.json("GET", &path, Value::Null, StatusCode::OK).await;
    assert_eq!(saved, response["item"]);

    // These values were possible before validation and must stay editable.
    sqlx::query(
        "UPDATE items SET production_date = '2000-02-30', acquired_on = 'legacy',
         recorded_use_dates_json = '[\"2026-02-29\",\"1996-02-29\"]' WHERE id = ?",
    )
    .bind(item_id)
    .execute(&mut db::open_connection(&database).await.unwrap())
    .await
    .unwrap();
    let edited = rest
        .json(
            "PATCH",
            &path,
            json!({"notes":"Retain unedited dates"}),
            StatusCode::OK,
        )
        .await;
    assert_fields(
        &edited,
        json!({
            "production_date":"2000-02-30", "acquired_on":"legacy",
            "recorded_use_dates":["2026-02-29","1996-02-29"]
        }),
    );
    let repaired = call_ok(
        &mut mcp,
        patch.tool,
        json!({"item_id":item_id,"production_date":"1984"}),
    );
    assert_fields(
        &repaired["item"],
        json!({
            "production_date":"1984", "acquired_on":"legacy",
            "recorded_use_dates":["2026-02-29","1996-02-29"]
        }),
    );
    let cleared = rest
        .json(
            "PATCH",
            &path,
            json!({"acquired_on":null,"recorded_use_dates":["1996-02-29"]}),
            StatusCode::OK,
        )
        .await;
    assert_fields(
        &cleared,
        json!({
            "production_date":"1984","acquired_on":null,"recorded_use_dates":["1996-02-29"]
        }),
    );
    let mcp_saved = call_ok(&mut mcp, "wardrobe.get_item", json!({"item_id":item_id}));
    assert_eq!(mcp_saved["item"], cleared);
}

#[tokio::test]
async fn trips_validate_the_effective_date_range_and_keep_packing_days_as_free_text() {
    let sandbox = Sandbox::new();
    let context = sandbox.context().await;
    let database = context.layout.database_file.clone();
    let data = context.config.data_dir.clone();
    let rest = Rest::new(context).await;
    let mut mcp = Mcp::new(&data);

    let create = Mutation {
        path: "/trips",
        method: "POST",
        tool: "wardrobe.create_trip",
        identifier: None,
    };
    for (field, body) in [
        (
            "start_date",
            json!({"name":"Invalid start","start_date":"1900-02-29"}),
        ),
        (
            "end_date",
            json!({"name":"Invalid end","end_date":"2024-06-31"}),
        ),
        (
            "end_date",
            json!({
                "name":"Invalid range","start_date":"2024-03-01","end_date":"2024-02-29"
            }),
        ),
    ] {
        create.assert_invalid(&rest, &mut mcp, field, body).await;
    }
    let listed = rest
        .json("GET", "/trips", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(listed["trips"], json!([]));
    let trip = rest
        .json(
            "POST",
            "/trips",
            json!({"name":"Same-day fixture","start_date":"2000-02-29","end_date":"2000-02-29"}),
            StatusCode::CREATED,
        )
        .await;
    let trip_id = id(&trip);
    let path = format!("/trips/{trip_id}");
    let trip_from_mcp = call_ok(&mut mcp, "wardrobe.get_trip", json!({"trip_id":trip_id}));
    assert_eq!(trip_from_mcp["trip"], trip);
    let patch = Mutation {
        path: &path,
        method: "PATCH",
        tool: "wardrobe.update_trip",
        identifier: Some(("trip_id", trip_id)),
    };
    for (field, body) in [
        ("start_date", json!({"start_date":"2026-02-29"})),
        ("end_date", json!({"end_date":"2000-02-28"})),
        ("end_date", json!({"start_date":"2000-03-01"})),
    ] {
        patch.assert_invalid(&rest, &mut mcp, field, body).await;
    }
    assert_eq!(
        rest.json("GET", &path, Value::Null, StatusCode::OK).await,
        trip
    );

    let cleared = rest
        .json(
            "PATCH",
            &path,
            json!({"start_date":"2000-03-05","end_date":null}),
            StatusCode::OK,
        )
        .await;
    assert_fields(&cleared, json!({"start_date":"2000-03-05","end_date":null}));
    let restored = call_ok(
        &mut mcp,
        patch.tool,
        json!({"trip_id":trip_id,"end_date":"2000-03-05"}),
    );
    assert_fields(
        &restored["trip"],
        json!({"start_date":"2000-03-05","end_date":"2000-03-05"}),
    );
    let legacy_start = "1900-02-29";
    let legacy_end = "before records";
    sqlx::query("UPDATE trips SET start_date = ?, end_date = ? WHERE id = ?")
        .bind(legacy_start)
        .bind(legacy_end)
        .bind(trip_id)
        .execute(&mut db::open_connection(&database).await.unwrap())
        .await
        .unwrap();

    let notes = call_ok(
        &mut mcp,
        patch.tool,
        json!({"trip_id":trip_id,"notes":"Unrelated edit"}),
    );
    assert_fields(
        &notes["trip"],
        json!({"start_date":legacy_start,"end_date":legacy_end}),
    );
    let repaired = rest
        .json(
            "PATCH",
            &path,
            json!({"start_date":"2000-02-29"}),
            StatusCode::OK,
        )
        .await;
    assert_fields(
        &repaired,
        json!({"start_date":"2000-02-29","end_date":legacy_end}),
    );
    patch
        .assert_invalid(
            &rest,
            &mut mcp,
            "end_date",
            json!({"end_date":"2000-02-28"}),
        )
        .await;
    assert_eq!(
        rest.json("GET", &path, Value::Null, StatusCode::OK).await,
        repaired
    );
    let repaired_end = call_ok(
        &mut mcp,
        patch.tool,
        json!({"trip_id":trip_id,"end_date":"2000-03-01"}),
    );
    assert_fields(
        &repaired_end["trip"],
        json!({"start_date":"2000-02-29","end_date":"2000-03-01"}),
    );
    assert_eq!(
        rest.json("GET", &path, Value::Null, StatusCode::OK).await,
        repaired_end["trip"]
    );

    let item = rest
        .json(
            "POST",
            "/items",
            json!({"name":"Packing fixture garment"}),
            StatusCode::CREATED,
        )
        .await;
    let entries_path = format!("{path}/items");
    let entry = rest
        .json(
            "POST",
            &entries_path,
            json!({"item_id":id(&item),"planned_day":"after lunch / Gate B"}),
            StatusCode::CREATED,
        )
        .await;
    assert_eq!(entry["planned_day"], "after lunch / Gate B");
    let updated = call_ok(
        &mut mcp,
        "wardrobe.update_trip_item",
        json!({
            "trip_id":trip_id,"trip_item_id":id(&entry),"planned_day":"train ride (evening)"
        }),
    );
    assert_eq!(updated["trip_item"]["planned_day"], "train ride (evening)");
    let saved = rest
        .json("GET", &entries_path, Value::Null, StatusCode::OK)
        .await;
    assert_eq!(saved["trip_items"], json!([updated["trip_item"]]));
}
