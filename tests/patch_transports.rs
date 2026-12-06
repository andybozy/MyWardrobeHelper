use std::fmt::Write as _;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode, header};
use mywardrobehelper::api::PairingRateLimit;
use mywardrobehelper::app::{AppContext, init_app, open_context};
use mywardrobehelper::config::{AppConfig, DEFAULT_HOST, DEFAULT_PORT};
use mywardrobehelper::domain::{
    CompletePairingInput, NewPairingApproval, OpenDeviceSessionRequest,
};
use mywardrobehelper::infra::LogLevel;
use mywardrobehelper::web::external_device_router;
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair};
use serde_json::{Value, json};
use tower::ServiceExt;

struct Sandbox(PathBuf);

impl Sandbox {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "mwh-patch-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }

    async fn context(&self) -> AppContext {
        let config = AppConfig {
            host: DEFAULT_HOST.into(),
            port: DEFAULT_PORT,
            data_dir: self.0.join("data"),
            log_level: LogLevel::Warn,
        };
        init_app(&config).await.unwrap();
        open_context(config).await.unwrap()
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Rest {
    router: Router,
    bearer: String,
}

impl Rest {
    async fn new(context: AppContext) -> Self {
        let service = &context.service;
        let approval = service
            .create_pairing_approval(NewPairingApproval {
                requested_device_name: None,
            })
            .await
            .unwrap();
        let device = service
            .complete_pairing(CompletePairingInput {
                pairing_code: approval.pairing_code,
                display_name: "PATCH transport fixture".into(),
            })
            .await
            .unwrap();
        let device_id = device.device.id;
        let challenge = service
            .issue_session_challenge(&device_id)
            .await
            .unwrap()
            .challenge;
        let (_, pem) = x509_parser::pem::parse_x509_pem(device.private_key_pem.as_bytes())
            .expect("fixture key is PEM");
        let random = SystemRandom::new();
        let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &pem.contents, &random)
            .expect("fixture key is valid P-256");
        let payload = format!("MyWardrobeHelper/v1/session\n{device_id}\n{challenge}");
        let signature = key.sign(&random, payload.as_bytes()).unwrap();
        let mut signature_der_hex = String::new();
        for byte in signature.as_ref() {
            write!(signature_der_hex, "{byte:02x}").unwrap();
        }
        let lease = service
            .open_device_session(OpenDeviceSessionRequest {
                device_id,
                challenge,
                signature_der_hex,
                transport_kind: "https".into(),
                transport_address: None,
            })
            .await
            .unwrap();

        Self {
            router: external_device_router(context, PairingRateLimit::default()),
            bearer: lease.session_token,
        }
    }

    async fn request(&self, method: &str, path: &str, body: Value, status: StatusCode) -> Value {
        let peer: SocketAddr = ([127, 0, 0, 1], 12345).into();
        let response = self
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(format!("/api/v1{path}"))
                    .extension(ConnectInfo(peer))
                    .header(header::AUTHORIZATION, format!("Bearer {}", self.bearer))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), status, "{method} {path}");
        let request_id = response.headers()["x-request-id"].clone();
        let response = to_bytes(response.into_body(), 65_536).await.unwrap();
        let value: Value = serde_json::from_slice(&response).unwrap();
        if status.is_client_error() {
            assert_eq!(value["error"]["request_id"], request_id.to_str().unwrap());
        }
        value
    }

    async fn create(&self, path: &str, body: Value) -> Value {
        self.request("POST", path, body, StatusCode::CREATED).await
    }

    async fn patch(&self, path: &str, body: Value) -> Value {
        self.request("PATCH", path, body, StatusCode::OK).await
    }
}

struct Mcp {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    request_id: u64,
}

impl Mcp {
    fn new(data: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_mywardrobehelper"))
            .env_clear()
            .arg("--data-dir")
            .arg(data)
            .args(["mcp", "serve"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("start local MCP STDIO");
        let mut fixture = Self {
            input: child.stdin.take().unwrap(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
            request_id: 0,
        };
        let initialize = fixture.request(
            "initialize",
            json!({
                "protocolVersion":"2025-06-18", "capabilities":{},
                "clientInfo":{"name":"patch-fixture","version":"1.0"}
            }),
        );
        assert_eq!(initialize["protocolVersion"], "2025-06-18");
        fixture.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
        fixture
    }

    fn send(&mut self, message: Value) {
        writeln!(self.input, "{message}").unwrap();
        self.input.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.request_id += 1;
        self.send(json!({
            "jsonrpc":"2.0","id":self.request_id,"method":method,"params":params
        }));
        let mut line = String::new();
        assert_ne!(self.output.read_line(&mut line).unwrap(), 0, "{method}");
        let response: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(response["id"], self.request_id);
        assert!(response.get("result").is_some(), "{response}");
        response["result"].clone()
    }

    fn patch(&mut self, tool: &str, identifiers: &Value, body: Value) -> Value {
        let mut arguments = identifiers.as_object().unwrap().clone();
        arguments.extend(body.as_object().unwrap().clone());
        self.request("tools/call", json!({"name":tool, "arguments":arguments}))
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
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
    fn patch_mcp(&self, mcp: &mut Mcp, body: Value) -> Value {
        let response = mcp.patch(self.tool, &self.identifiers, body);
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
        let api = rest
            .request("PATCH", &self.path, body.clone(), status)
            .await;
        let mcp = mcp.patch(self.tool, &self.identifiers, body);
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

    let other_trip = rest
        .create("/trips", json!({"name":"Other fixture trip"}))
        .await;
    let wrong_parent = Resource {
        path: format!(
            "/trips/{}/items/{}",
            id(&other_trip),
            entry.identifiers["trip_item_id"].as_str().unwrap()
        ),
        identifiers: json!({"trip_id":id(&other_trip), "trip_item_id":entry.identifiers["trip_item_id"]}),
        ..entry
    };
    wrong_parent
        .assert_error(
            &rest,
            &mut mcp,
            json!({"notes":"Wrong parent"}),
            StatusCode::NOT_FOUND,
            "TRIP_ITEM_NOT_FOUND",
            None,
        )
        .await;
}
