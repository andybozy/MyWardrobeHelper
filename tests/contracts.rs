use std::collections::BTreeMap;

use mywardrobehelper::domain::{
    ItemPhotoAnalysisSuggestion, OpenDeviceSessionRequest, RefreshDeviceSessionRequest,
    SessionChallengeRequest, SessionChallengeResponse,
    patch::{PatchItemRequest, PatchPhysicalTagRequest, PatchTripItemRequest, PatchTripRequest},
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const SPEC: &str = include_str!("../openapi/openapi.json");
const CASES: &str = include_str!("fixtures/contracts/v1.json");
const SURFACES: &str = include_str!("fixtures/contracts/surfaces.json");

fn round_trip<T: DeserializeOwned + Serialize>(data: &Value) -> Value {
    serde_json::to_value(serde_json::from_value::<T>(data.clone()).unwrap()).unwrap()
}

fn check_references(node: &Value, spec: &Value) {
    match node {
        Value::Object(object) => {
            if let Some(reference) = object.get("$ref") {
                let pointer = reference.as_str().unwrap().strip_prefix('#').unwrap();
                assert!(spec.pointer(pointer).is_some(), "unresolved {pointer}");
            }
            if let Some(required) = object.get("required").and_then(Value::as_array) {
                for key in required {
                    assert!(
                        node["properties"].get(key.as_str().unwrap()).is_some(),
                        "undeclared required key {key}"
                    );
                }
            }
            for value in object.values() {
                check_references(value, spec);
            }
        }
        Value::Array(values) => values.iter().for_each(|v| check_references(v, spec)),
        _ => {}
    }
}

#[test]
fn contract_routes_methods_auth_and_references() {
    let spec: Value = serde_json::from_str(SPEC).unwrap();
    let manifest: BTreeMap<String, Vec<String>> = serde_json::from_str(SURFACES).unwrap();
    let mut actual = BTreeMap::<String, Vec<String>>::new();
    check_references(&spec, &spec);
    for (path, methods) in spec["paths"].as_object().unwrap() {
        for (method, op) in methods.as_object().unwrap() {
            let access = op["x-access"].as_str().unwrap();
            let security = op.get("security").unwrap_or(&spec["security"]);
            let browser_read = path == "/items/suggestion-bootstrap";
            let browser_write = matches!(
                path.as_str(),
                "/items/analyze-photo" | "/items/import-suggestion"
            );
            let required = match access {
                "public" | "enrollment" | "proof" => json!([]),
                "operator" if method == "get" => json!([{"operatorSession": []}]),
                "operator" => json!([{"operatorSession": [], "operatorCSRF": []}]),
                "device" if browser_read => json!([{"deviceSession": []}, {"operatorSession": []}]),
                "device" if browser_write => {
                    json!([{"deviceSession": []}, {"operatorSession": [], "operatorCSRF": []}])
                }
                "device" | "session-owner" => json!([{"deviceSession": []}]),
                _ => panic!("unspecified access class {access}"),
            };
            assert_eq!(security, &required, "{method} {path}");
            if required != json!([]) {
                assert!(op["responses"].get("401").is_some());
            }
            actual
                .entry(access.into())
                .or_default()
                .push(format!("{} {path}", method.to_uppercase()));
        }
    }
    for entries in actual.values_mut() {
        entries.sort();
    }
    let expected = manifest
        .into_iter()
        .filter(|(k, _)| k != "mcp_operator")
        .collect();
    assert_eq!(actual, expected);
}

#[test]
fn contract_patch_member_presence_and_nullability() {
    let cases: Value = serde_json::from_str(CASES).unwrap();
    let input = &cases["patch"];
    assert_eq!(round_trip::<PatchItemRequest>(input), *input);
    assert_eq!(round_trip::<PatchItemRequest>(&json!({})), json!({}));
    for field in [
        "name",
        "needs_repair",
        "usage_contexts",
        "condition_issues",
        "recorded_use_dates",
    ] {
        assert!(
            serde_json::from_value::<PatchItemRequest>(json!({field: null})).is_err(),
            "{field}"
        );
    }
    assert_eq!(
        round_trip::<PatchTripRequest>(&json!({"end_date":null})),
        json!({"end_date":null})
    );
    assert_eq!(
        round_trip::<PatchTripItemRequest>(&json!({"notes":null})),
        json!({"notes":null})
    );
    assert_eq!(
        round_trip::<PatchPhysicalTagRequest>(&json!({"label":null})),
        json!({"label":null})
    );
    assert!(serde_json::from_value::<PatchPhysicalTagRequest>(json!({"tag_type":null})).is_err());
}

fn check_fixture(value: &Value, schema: &Value, spec: &Value, path: &str) {
    if let Some(reference) = schema["$ref"].as_str() {
        let target = spec.pointer(reference.strip_prefix('#').unwrap()).unwrap();
        check_fixture(value, target, spec, path);
        return;
    }
    let type_matches = |kind: &str| match kind {
        "null" => value.is_null(),
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "integer" => value.is_i64() || value.is_u64(),
        "number" => value.is_number(),
        _ => panic!("unknown schema type {kind} for {path}"),
    };
    match &schema["type"] {
        Value::String(kind) => assert!(type_matches(kind), "wrong type at {path}, expected {kind}"),
        Value::Array(kinds) => assert!(
            kinds.iter().any(|k| type_matches(k.as_str().unwrap())),
            "wrong type at {path}"
        ),
        Value::Null => (),
        kind => panic!("invalid type declaration at {path}: {kind}"),
    }
    if let Some(constant) = schema.get("const") {
        assert_eq!(value, constant, "{path}");
    }
    if let Some(choices) = schema["enum"].as_array() {
        assert!(choices.contains(value), "invalid enum at {path}");
    }
    if let Some(object) = value.as_object() {
        if let Some(keys) = schema["required"].as_array() {
            for key in keys {
                assert!(
                    object.contains_key(key.as_str().unwrap()),
                    "missing {path}.{key}"
                );
            }
        }
        for (key, member) in object {
            if let Some(property) = schema["properties"].get(key) {
                check_fixture(member, property, spec, &format!("{path}.{key}"));
            } else {
                assert_ne!(
                    schema["additionalProperties"], false,
                    "unexpected {path}.{key}"
                );
                if schema["additionalProperties"].is_object() {
                    check_fixture(
                        member,
                        &schema["additionalProperties"],
                        spec,
                        &format!("{path}.{key}"),
                    );
                }
            }
        }
    }
    if let Some(members) = value.as_array() {
        for (index, member) in members.iter().enumerate() {
            check_fixture(member, &schema["items"], spec, &format!("{path}[{index}]"));
        }
    }
}

#[test]
fn contract_fixture_types_match_the_published_schemas() {
    let spec: Value = serde_json::from_str(SPEC).unwrap();
    let cases: Value = serde_json::from_str(CASES).unwrap();
    for (name, schema) in [
        ("health", "HealthResponse"),
        ("items", "ItemsListResponse"),
        ("media", "ItemMediaListResponse"),
        ("suggestion", "ItemPhotoAnalysisResponse"),
        ("error", "ErrorEnvelope"),
        ("patch", "PatchItemRequest"),
        ("server_info", "ServerInfoResponse"),
        ("item_before_edit", "Item"),
        ("edited_item", "CreateItemRequest"),
        ("challenge_request", "SessionChallengeRequest"),
        ("challenge_response", "SessionChallengeResponse"),
        ("open_request", "OpenDeviceSessionRequest"),
        ("lease", "DeviceSessionLeaseResponse"),
        ("heartbeat", "RefreshDeviceSessionRequest"),
    ] {
        check_fixture(
            &cases[name],
            &spec["components"]["schemas"][schema],
            &spec,
            name,
        );
    }
    assert_eq!(
        round_trip::<RefreshDeviceSessionRequest>(&cases["heartbeat"]),
        cases["heartbeat"]
    );
    assert!(
        serde_json::from_value::<RefreshDeviceSessionRequest>(cases["invalid_heartbeat"].clone())
            .is_err()
    );
}

#[test]
fn contract_suggestion_and_session_serialization() {
    let spec: Value = serde_json::from_str(SPEC).unwrap();
    let cases: Value = serde_json::from_str(CASES).unwrap();
    let schemas = &spec["components"]["schemas"];
    let suggestion = round_trip::<ItemPhotoAnalysisSuggestion>(&cases["suggestion"]["suggestion"]);
    assert_eq!(
        suggestion.as_object().unwrap().keys().collect::<Vec<_>>(),
        schemas["ItemPhotoAnalysisSuggestion"]["properties"]
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>()
    );
    assert_eq!(suggestion["recorded_use_dates"], json!(["2024-02-29"]));
    assert_eq!(suggestion["needs_repair"], false);
    assert_eq!(
        round_trip::<SessionChallengeRequest>(&cases["challenge_request"]),
        cases["challenge_request"]
    );
    assert_eq!(
        round_trip::<SessionChallengeResponse>(&cases["challenge_response"]),
        cases["challenge_response"]
    );
    assert_eq!(
        round_trip::<OpenDeviceSessionRequest>(&cases["open_request"]),
        cases["open_request"]
    );
    assert!(
        serde_json::from_value::<OpenDeviceSessionRequest>(
            json!({"device_id":"old","certificate_pem":"fixture","transport_kind":"http"})
        )
        .is_err()
    );
    for field in schemas["OpenDeviceSessionRequest"]["required"]
        .as_array()
        .unwrap()
    {
        assert!(cases["open_request"].get(field.as_str().unwrap()).is_some());
    }
    let upload = &spec["paths"]["/items/{id}/media"]["post"]["x-media-policy"];
    let limits = &cases["media_policy"];
    for (schema_key, fixture_key) in [
        ("maxFiles", "max_files"),
        ("imageBytes", "image_bytes"),
        ("videoBytes", "video_bytes"),
        ("fileBytesPerRequest", "file_bytes_per_request"),
        ("bodyBytes", "body_bytes"),
        ("types", "types"),
    ] {
        assert_eq!(upload[schema_key], limits[fixture_key], "{schema_key}");
    }
    let analysis = &spec["paths"]["/items/analyze-photo"]["post"]["x-media-policy"];
    assert_eq!(analysis["maxFiles"], 1);
    assert_eq!(analysis["imageBytes"], limits["image_bytes"]);
    assert_eq!(analysis["bodyBytes"], limits["analysis_body_bytes"]);
    assert_eq!(analysis["maxOverheadBytes"], 1_048_576);
    assert_eq!(analysis["types"], json!(["image/jpeg", "image/png"]));
    let download = &spec["x-media-download"];
    assert_eq!(download["disposition"], "inline");
    assert_eq!(download["contentTypeOptions"], "nosniff");
    assert_eq!(
        download["contentSecurityPolicy"],
        "default-src 'none'; sandbox"
    );
}
