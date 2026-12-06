#![cfg(unix)]

mod support;

use std::fs;
use std::io::Write;
use std::net::SocketAddr;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{Method, Request, StatusCode, header};
use axum::response::Response;
use mywardrobehelper::api::PairingRateLimit;
use mywardrobehelper::app::AppContext;
use mywardrobehelper::db;
use mywardrobehelper::infra::{LogLevel, init_global_logger, log_operation};
use mywardrobehelper::services::operator_login;
use mywardrobehelper::web::loopback_router;
use serde_json::{Value, json};
use support::{Rest, Sandbox, fixture_command};
use tower::ServiceExt;

const SYNTHETIC_ISSUE: &str = "Synthetic historical maintenance warning";
const PRIVATE_SQL: &str = "synthetic-store-internal-trigger-message";
const ITEM: &str = "item-web-error-fixture";

struct Operator {
    app: Router,
    host: String,
    cookie: String,
    csrf: String,
}

impl Operator {
    async fn sign_in(context: AppContext) -> Self {
        let host = format!("{}:{}", context.config.host, context.config.port);
        let fixture_db = context.layout.database_file.clone();
        let mut operator = Self {
            app: loopback_router(context, PairingRateLimit::default()),
            host,
            cookie: String::new(),
            csrf: String::new(),
        };
        let login = operator.send(Method::GET, "/login", "").await;
        assert_eq!(login.status(), StatusCode::OK);
        operator.cookie = browser_cookie(&login, "mwh_login");
        let body = response_html(login).await;
        let csrf = csrf_token(&body);
        let issued = operator_login::issue(&fixture_db).await.unwrap();
        let response = operator
            .send(
                Method::POST,
                "/login",
                &format!("csrf_token={csrf}&credential={issued}"),
            )
            .await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        operator.cookie = browser_cookie(&response, "mwh_operator");
        let trips = operator.send(Method::GET, "/trips", "").await;
        assert_eq!(trips.status(), StatusCode::OK);
        operator.csrf = csrf_token(&response_html(trips).await).to_owned();
        operator
    }

    async fn send(&self, method: Method, path: &str, body: &str) -> Response {
        let peer: SocketAddr = ([127, 0, 0, 1], 54110).into();
        let mut request = Request::builder()
            .method(method.clone())
            .uri(path)
            .header(header::HOST, &self.host)
            .extension(ConnectInfo(peer));
        if !self.cookie.is_empty() {
            request = request.header(header::COOKIE, &self.cookie);
        }
        if method == Method::POST {
            request = request
                .header(header::ORIGIN, format!("http://{}", self.host))
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
        }
        self.app
            .clone()
            .oneshot(request.body(Body::from(body.to_owned())).unwrap())
            .await
            .unwrap()
    }

    async fn form(&self, path: &str, encoded_fields: &str) -> Response {
        self.send(
            Method::POST,
            path,
            &format!("csrf_token={}&{encoded_fields}", self.csrf),
        )
        .await
    }
}

fn browser_cookie(response: &Response, name: &str) -> String {
    response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .filter_map(|value| value.split_once(';').map(|(cookie, _)| cookie))
        .find(|cookie| {
            cookie
                .split_once('=')
                .is_some_and(|(key, value)| key == name && !value.is_empty())
        })
        .expect("browser received the expected fixture cookie")
        .to_owned()
}

fn csrf_token(html: &str) -> &str {
    let (_, tail) = html
        .split_once(r#"name="csrf_token" value=""#)
        .expect("form CSRF input");
    let (token, _) = tail.split_once('"').unwrap();
    assert_eq!(token.len(), 64);
    token
}

async fn response_html(response: Response) -> String {
    assert!(
        response.headers()[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/html")
    );
    let body = to_bytes(response.into_body(), 262_144).await.unwrap();
    String::from_utf8(body.to_vec()).unwrap()
}

fn request_id(response: &Response) -> String {
    response.headers()["x-request-id"]
        .to_str()
        .unwrap()
        .to_owned()
}

async fn check_operator_surfaces(codex_marker: &Path) {
    let sandbox = Sandbox::new();
    let context = sandbox.context().await;
    let layout = context.layout.clone();
    init_global_logger(&layout.root, LogLevel::Info).unwrap();
    let browser = Operator::sign_in(context.clone()).await;
    let rest = Rest::new(context).await;
    let mut connection = db::open_connection(&layout.database_file).await.unwrap();
    sqlx::query("INSERT INTO items (id, name) VALUES (?, 'Synthetic move target')")
        .bind(ITEM)
        .execute(&mut connection)
        .await
        .unwrap();
    drop(connection);

    let invalid = browser
        .form("/trips", "name=Fixture+trip&start_date=1900-02-29")
        .await;
    assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);
    let invalid_id = request_id(&invalid);
    let html = response_html(invalid).await;
    assert!(html.contains("INVALID_REQUEST"));
    assert!(html.contains("start_date"));
    assert!(html.contains("correct the input"));
    assert!(html.contains(r#"href="/trips""#));
    assert!(html.contains(&invalid_id));

    let corrected = browser
        .form("/trips", "name=Fixture+trip&start_date=2000-02-29")
        .await;
    assert_eq!(corrected.status(), StatusCode::SEE_OTHER);
    let corrected_path = corrected.headers()[header::LOCATION].to_str().unwrap();
    assert!(corrected_path.starts_with("/trips/"));
    let trip = browser.send(Method::GET, corrected_path, "").await;
    assert_eq!(trip.status(), StatusCode::OK);
    let trip = response_html(trip).await;
    assert!(trip.contains("Fixture trip"));
    assert!(trip.contains("2000-02-29"));

    let missing = browser
        .send(Method::GET, "/not-a-wardrobe-page-fixture", "")
        .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    let html = response_html(missing).await;
    assert!(html.contains("NOT_FOUND"));
    assert!(html.contains(r#"href="/""#));

    let conflict = browser
        .form(
            &format!("/items/{ITEM}/move"),
            &format!("to_location_id={ITEM}"),
        )
        .await;
    assert_eq!(conflict.status(), StatusCode::CONFLICT);
    let html = response_html(conflict).await;
    assert!(html.contains("CONFLICT"));
    assert!(html.contains("review the current values"));
    assert!(html.contains(r#"href="/items""#));
    let item = rest
        .json(
            "GET",
            &format!("/items/{ITEM}"),
            Value::Null,
            StatusCode::OK,
        )
        .await;
    assert!(item["current_location_id"].is_null());

    sqlx::query(sqlx::AssertSqlSafe(format!(
        "CREATE TRIGGER reject_fixture_trip BEFORE INSERT ON trips
         BEGIN SELECT RAISE(ABORT, '{PRIVATE_SQL}'); END"
    )))
    .execute(&mut db::open_connection(&layout.database_file).await.unwrap())
    .await
    .unwrap();
    let failure = browser.form("/trips", "name=Rejected+fixture").await;
    assert_eq!(failure.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let web_id = request_id(&failure);
    let html = response_html(failure).await;
    assert!(html.contains("Internal server error"));
    assert!(html.contains(&web_id));
    assert!(!html.contains(PRIVATE_SQL));
    assert!(!html.contains(layout.root.to_str().unwrap()));

    let failure = rest
        .exchange("POST", "/trips", json!({"name":"Rejected API fixture"}))
        .await;
    assert_eq!(failure.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let api_id = request_id(&failure);
    let body = to_bytes(failure.into_body(), 32_768).await.unwrap();
    let text = std::str::from_utf8(&body).unwrap();
    assert!(!text.contains(PRIVATE_SQL));
    assert!(!text.contains(layout.root.to_str().unwrap()));
    let failure: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(failure["error"]["code"], "INTERNAL_ERROR");
    assert_eq!(failure["error"]["request_id"], api_id);
    assert_ne!(web_id, api_id);
    sqlx::query("DROP TRIGGER reject_fixture_trip")
        .execute(&mut db::open_connection(&layout.database_file).await.unwrap())
        .await
        .unwrap();
    let trips = rest
        .json("GET", "/trips", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(trips["trips"].as_array().unwrap().len(), 1);

    log_operation(
        LogLevel::Warn,
        "fixture.previous",
        SYNTHETIC_ISSUE,
        json!({"request_id":"past-web-fixture"}),
    );
    let log = fs::read_to_string(&layout.operations_log_file).unwrap();
    assert!(log.contains(SYNTHETIC_ISSUE));
    let records = log
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    let validation = records
        .iter()
        .find(|record| record["request_id"] == invalid_id)
        .expect("matching validation log");
    assert_eq!(validation["error_code"], "INVALID_REQUEST");
    assert!(validation["sanitized_cause"].is_null());
    for (surface, id) in [("web", &web_id), ("api", &api_id)] {
        let record = records
            .iter()
            .find(|record| record["request_id"] == *id)
            .expect("matching local log");
        assert_eq!(record["target"], "http.request");
        assert_eq!(record["surface"], surface);
        assert_eq!(record["status"], 500);
        assert_eq!(record["error_code"], "INTERNAL_ERROR");
        let cause = record["sanitized_cause"]
            .as_str()
            .expect("expected structured cause");
        let numeric = cause
            .strip_prefix("database.sqlite.")
            .expect("expected safe database cause");
        assert!(!numeric.is_empty());
        assert!(numeric.bytes().all(|byte| byte.is_ascii_digit()));
        let serialized = record.to_string();
        assert!(!serialized.contains(PRIVATE_SQL));
        assert!(!serialized.contains(layout.root.to_str().unwrap()));
    }

    for path in ["/", "/status", "/status", "/status"] {
        let response = browser.send(Method::GET, path, "").await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = response_html(response).await;
        for private in [
            layout.root.to_str().unwrap(),
            layout.database_file.to_str().unwrap(),
            SYNTHETIC_ISSUE,
            "past-web-fixture",
            &web_id,
            &api_id,
        ] {
            assert!(
                !body.contains(private),
                "private fixture value reached {path}"
            );
        }
    }
    assert!(
        !codex_marker.exists(),
        "status invoked the synthetic Codex command"
    );
}

#[test]
fn operator_errors_are_actionable_and_ordinary_pages_keep_diagnostics_local() {
    const MARKER_ENV: &str = "MWH_WEB_TEST_FAKE_CODEX_MARKER";
    const CODEX_SHIM: &[u8] = b"#!/bin/sh\nprintf 'invoked\\n' >> \"$MWH_WEB_TEST_FAKE_CODEX_MARKER\"\nprintf 'Synthetic Codex status\\n'\n";
    if let Some(marker) = std::env::var_os(MARKER_ENV) {
        let marker = PathBuf::from(marker);
        let bin = marker.parent().unwrap().join("bin");
        assert_eq!(std::env::var_os("PATH").as_deref(), Some(bin.as_os_str()));
        assert_eq!(fs::read(bin.join("codex")).unwrap(), CODEX_SHIM);
        tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(check_operator_surfaces(&marker));
        return;
    }

    // The test child can only find this harmless shim, even if a status
    // regression starts Codex before the test can detect the invocation.
    let sandbox = Sandbox::new();
    let bin = sandbox.path().join("bin");
    fs::create_dir(&bin).unwrap();
    let marker: PathBuf = sandbox.path().join("fake-codex-invoked");
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o700)
        .open(bin.join("codex"))
        .unwrap()
        .write_all(CODEX_SHIM)
        .unwrap();
    let output = fixture_command(std::env::current_exe().unwrap(), sandbox.path())
        .env("PATH", &bin)
        .env(MARKER_ENV, &marker)
        .args([
            "--exact",
            "operator_errors_are_actionable_and_ordinary_pages_keep_diagnostics_local",
            "--nocapture",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
