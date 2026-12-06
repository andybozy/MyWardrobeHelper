#![cfg(unix)]

mod support;

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use serde_json::{Value, json};
use support::{Rest, Sandbox, fixture_command};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{Mutex, MutexGuard};
use tokio::time::{sleep, timeout};

const PNG: &[u8] = include_bytes!("fixtures/media/swatch.png");
const DIAGNOSTIC: &str = "synthetic-private-analyzer-output";
const ENV_VALUE: &str = "synthetic-private-analyzer-environment";
const JSON_LIMIT: usize = 262_144;
static CLI_FIXTURE: Mutex<()> = Mutex::const_new(());
const FAKE: &str = r#"#!/bin/sh
set -eu
control="${0%/*}/../control"
case "$1" in
    --version) printf 'codex-cli 0.120.0\n'; exit 0 ;;
    login) printf 'Synthetic status\n'; exit 0 ;;
    exec)
        for option do
            if [ "$option" = --help ]; then
                IFS= read -r mode < "$control/mode"
                if [ "$mode" = unsupported ]; then exit 73; fi
                exit 0
            fi
        done
        shift
        ;;
    *) exit 91 ;;
esac
image=
schema=
output=
while [ "$#" -gt 0 ]; do
    case "$1" in
        --image) image=$2; shift ;;
        --output-schema) schema=$2; shift ;;
        --output-last-message) output=$2; shift ;;
    esac
    shift
done
[ -r "$image" ] && [ -r "$schema" ] && [ -n "$output" ]
case "$image" in /*) ;; *) image="$(pwd)/$image" ;; esac
if [ "${OPENAI_API_KEY+x}" = x ] || [ "${SSH_AUTH_SOCK+x}" = x ] || [ "${MWH_ANALYSIS_FIXTURE_ENV+x}" = x ] || [ "${LLVM_PROFILE_FILE+x}" = x ]; then
    printf 'unexpected environment\n' > "$control/environment-leak"
fi
IFS= read -r mode < "$control/mode"
printf 'synthetic-private-analyzer-output\n'
printf 'synthetic-private-analyzer-output\n' >&2
printf '{"name":"Synthetic photo suggestion","production_date":"2024","summary":"A fixture garment.","warnings":[]}\n' > "$output"
if [ "$mode" = success ] && [ -f "$control/require-stopped" ]; then
    while IFS= read -r managed_pid; do
        managed_state=$(/bin/ps -p "$managed_pid" -o stat= 2>/dev/null || :)
        case "$managed_state" in
            ""|*Z*) ;;
            *) printf 'overlap\n' > "$control/overlap" ;;
        esac
    done < "$control/require-stopped"
fi
if [ "$mode" = hold ]; then
    /bin/sh -c 'while [ -d "$1" ]; do /bin/sleep 1; done' fixture-descendant "$control" &
    descendant=$!
    printf '%s\n%s\n%s\n%s\n%s\n' "$$" "$descendant" "$image" "$schema" "$output" > "$control/receipt-$$"
    printf '' > "$control/running-$$"
    while [ -d "$control" ] && [ ! -e "$control/release-$$" ]; do /bin/sleep 0.03; done
fi
printf 'invoked\n' >> "$control/invocations"
case "$mode" in
    invalid) printf 'invalid JSON\n' > "$output" ;;
    oversize)
        padding=x
        repetitions=0
        while [ "$repetitions" -lt 18 ]; do
            padding=$padding$padding
            repetitions=$((repetitions + 1))
        done
        printf '{"summary":"%s","warnings":[]}\n' "$padding" > "$output"
        ;;
    failure) exit 7 ;;
esac
exit 0
"#;

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Fixture {
    server: Process,
    port: u16,
    bearer: String,
    executable: PathBuf,
    data: PathBuf,
    control: PathBuf,
    bin: PathBuf,
    _sandbox: Sandbox,
    _fixture_lock: MutexGuard<'static, ()>,
}

impl Fixture {
    async fn start() -> Self {
        let fixture_lock = CLI_FIXTURE.lock().await;
        let sandbox = Sandbox::new();
        let root = sandbox.path().canonicalize().unwrap();
        let context = sandbox.context().await;
        let data = context.config.data_dir.canonicalize().unwrap();
        let generated = Rest::new(context).await;
        let info = generated
            .json("GET", "/server-info", Value::Null, StatusCode::OK)
            .await;
        assert!(info.is_object());

        let bin = root.join("bin");
        let control = root.join("control");
        fs::create_dir(&bin).unwrap();
        fs::create_dir(&control).unwrap();
        fs::write(control.join("mode"), b"success\n").unwrap();
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o700)
            .open(bin.join("codex"))
            .unwrap()
            .write_all(FAKE.as_bytes())
            .unwrap();
        let executable = root.join("wardrobe-fixture");
        fs::copy(env!("CARGO_BIN_EXE_mywardrobehelper"), &executable).unwrap();
        let port = reserve_adjacent_ports();
        let child = fixture_command(&executable, &root)
            .env("PATH", &bin)
            .env("OPENAI_API_KEY", ENV_VALUE)
            .env("SSH_AUTH_SOCK", root.join("synthetic-agent.sock"))
            .env("MWH_ANALYSIS_FIXTURE_ENV", ENV_VALUE)
            .args([
                "--host",
                "127.0.0.1",
                "--port",
                &port.to_string(),
                "--data-dir",
            ])
            .arg(&data)
            .args(["--log-level", "debug", "run"])
            .stdout(fs::File::create(control.join("server.out")).unwrap())
            .stderr(fs::File::create(control.join("server.err")).unwrap())
            .spawn()
            .unwrap();
        let mut fixture = Self {
            server: Process(child),
            port,
            bearer: generated.lease.session_token,
            executable,
            data,
            control,
            bin,
            _sandbox: sandbox,
            _fixture_lock: fixture_lock,
        };
        timeout(Duration::from_secs(10), async {
            loop {
                let output = fs::read_to_string(fixture.control.join("server.out")).unwrap();
                if output.contains("Local UI:") && output.contains("Codex MCP:") {
                    break;
                }
                if let Some(status) = fixture.server.0.try_wait().unwrap() {
                    let stderr = fs::read_to_string(fixture.control.join("server.err")).unwrap();
                    panic!("temporary CLI server exited ({status}): {stderr}");
                }
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("temporary HTTP/MCP listeners did not announce readiness");
        fixture
    }

    fn set_mode(&self, mode: &str) {
        fs::write(self.control.join("mode"), format!("{mode}\n")).unwrap();
    }

    fn addr(&self) -> SocketAddr {
        ([127, 0, 0, 1], self.port).into()
    }

    async fn start_request(&self, route: &str, content_type: &str, body: &[u8]) -> TcpStream {
        let address = self.addr();
        let mut socket = TcpStream::connect(address).await.unwrap();
        socket.write_all(format!(
            "POST /api/v1/items/{route} HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            self.bearer, body.len()
        ).as_bytes()).await.unwrap();
        socket.write_all(body).await.unwrap();
        socket
    }

    async fn start_photo(&self) -> TcpStream {
        let mut multipart =
            b"--fixture\r\nContent-Disposition: form-data; name=\"file\"; filename=\"fixture.png\"\r\nContent-Type: image/png\r\n\r\n".to_vec();
        multipart.extend_from_slice(PNG);
        multipart.extend_from_slice(b"\r\n--fixture--\r\n");
        self.start_request(
            "analyze-photo",
            "multipart/form-data; boundary=fixture",
            &multipart,
        )
        .await
    }

    async fn import_suggestion(&self) -> (u16, Value) {
        let suggestion = json!({
            "format":"MWH_ITEM_SUGGESTION_V1",
            "suggestion":{"name":"Manually imported fixture","summary":"A fixture garment.","warnings":[]}
        });
        let body = json!({"content":suggestion.to_string()}).to_string();
        read_response(
            self.start_request("import-suggestion", "application/json", body.as_bytes())
                .await,
        )
        .await
    }

    async fn await_fakes(&self, count: usize) -> Vec<Receipt> {
        timeout(Duration::from_secs(8), async {
            loop {
                let receipts: Vec<_> = fs::read_dir(&self.control)
                    .unwrap()
                    .map(|entry| entry.unwrap().file_name().to_string_lossy().to_string())
                    .filter_map(|name| name.strip_prefix("running-").map(str::to_owned))
                    .map(|pid| Receipt::parse(&self.control.join(format!("receipt-{pid}"))))
                    .collect();
                if receipts.len() == count {
                    return receipts;
                }
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("synthetic analyzer children did not start")
    }

    fn release(&self, receipt: &Receipt) {
        fs::write(
            self.control.join(format!("release-{}", receipt.parent)),
            b"",
        )
        .unwrap();
    }

    async fn clean_scratch(&self) {
        let work = self.data.join("codex");
        timeout(Duration::from_secs(8), async {
            loop {
                if !work.exists()
                    || fs::read_dir(&work).unwrap().all(|entry| {
                        let name = entry.unwrap().file_name().to_string_lossy().to_string();
                        !name.starts_with("analysis-") && !name.starts_with(".upload-")
                    })
                {
                    break;
                }
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("analysis workspace not cleaned");
    }

    fn assert_confidential_output(&self) {
        assert!(
            !self.control.join("environment-leak").exists(),
            "analyzer inherited a disallowed parent variable"
        );
        for name in ["server.out", "server.err"] {
            let text = fs::read_to_string(self.control.join(name)).unwrap();
            assert!(
                !text.contains(DIAGNOSTIC),
                "{name} contained child diagnostics"
            );
            assert!(
                !text.contains(ENV_VALUE),
                "{name} contained a disallowed variable"
            );
            assert!(
                !text.contains(&self.bearer),
                "{name} contained the device bearer"
            );
        }
    }

    fn bridge(&self) -> Bridge {
        let working_dir = Sandbox::new();
        let mut child = fixture_command(&self.executable, working_dir.path())
            .env("PATH", &self.bin)
            .args([
                "--host",
                "127.0.0.1",
                "--port",
                &self.port.to_string(),
                "--data-dir",
            ])
            .arg(&self.data)
            .args(["mcp", "connect"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut bridge = Bridge {
            input: child.stdin.take().unwrap(),
            output: BufReader::new(child.stdout.take().unwrap()),
            _process: Process(child),
            _working_dir: working_dir,
        };
        bridge.send(json!({
            "jsonrpc":"2.0","id":1,"method":"initialize","params":{
                "protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"analysis-fixture","version":"1"}
            }
        }));
        let initialized = bridge.read();
        assert_eq!(initialized["result"]["protocolVersion"], "2025-06-18");
        bridge.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
        bridge
    }
}

fn reserve_adjacent_ports() -> u16 {
    for _ in 0..50 {
        let first = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = first.local_addr().unwrap().port();
        if port < u16::MAX && TcpListener::bind(("127.0.0.1", port + 1)).is_ok() {
            return port;
        }
    }
    panic!("no two adjacent loopback test ports available");
}

async fn read_response(socket: TcpStream) -> (u16, Value) {
    let mut buffer = Vec::new();
    socket
        .take(JSON_LIMIT as u64)
        .read_to_end(&mut buffer)
        .await
        .unwrap();
    let boundary = buffer
        .windows(4)
        .position(|bytes| bytes == b"\r\n\r\n")
        .expect("HTTP response headers");
    let headers = std::str::from_utf8(&buffer[..boundary]).unwrap();
    let status = headers.split_whitespace().nth(1).unwrap().parse().unwrap();
    let body = std::str::from_utf8(&buffer[boundary + 4..]).unwrap();
    assert!(!body.contains(DIAGNOSTIC));
    assert!(!body.contains(ENV_VALUE));
    (status, serde_json::from_str(body).unwrap())
}

fn assert_http(result: (u16, Value), status: u16, code: &str) {
    assert_eq!(result.0, status, "{}", result.1);
    assert_eq!(result.1["error"]["code"], code, "{}", result.1);
    assert!(
        result.1["error"]["request_id"]
            .as_str()
            .is_some_and(|id| !id.is_empty())
    );
}

struct Bridge {
    _process: Process,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    _working_dir: Sandbox,
}

impl Bridge {
    fn send(&mut self, value: Value) {
        writeln!(self.input, "{value}").unwrap();
        self.input.flush().unwrap();
    }

    fn read(&mut self) -> Value {
        let mut line = String::new();
        assert_ne!(
            self.output.read_line(&mut line).unwrap(),
            0,
            "MCP bridge ended before responding"
        );
        assert!(!line.contains(DIAGNOSTIC));
        assert!(!line.contains(ENV_VALUE));
        serde_json::from_str(&line).unwrap()
    }

    fn analyze(&mut self, request_id: u64, photo: &Path) -> Value {
        self.send(json!({
            "jsonrpc":"2.0","id":request_id,"method":"tools/call","params":{
                "name":"wardrobe.analyze_item_photo","arguments":{"image_path":photo}
            }
        }));
        let response = self.read();
        assert_eq!(response["id"], request_id);
        assert!(response.get("result").is_some(), "{response}");
        response["result"].clone()
    }
}

struct Receipt {
    parent: u32,
    descendant: u32,
    image: PathBuf,
    schema: PathBuf,
    result: PathBuf,
}

impl Receipt {
    fn parse(path: &Path) -> Self {
        let text = fs::read_to_string(path).unwrap();
        let fields = text.lines().collect::<Vec<_>>();
        assert_eq!(fields.len(), 5);
        Self {
            parent: fields[0].parse().unwrap(),
            descendant: fields[1].parse().unwrap(),
            image: fields[2].into(),
            schema: fields[3].into(),
            result: fields[4].into(),
        }
    }

    fn assert_private(&self, data: &Path) {
        let scratch = self.result.parent().unwrap();
        assert!(scratch.starts_with(data.join("codex")));
        assert_eq!(
            fs::metadata(scratch).unwrap().permissions().mode() & 0o777,
            0o700
        );
        for path in [&self.image, &self.schema, &self.result] {
            assert_eq!(path.parent(), Some(scratch));
            assert_eq!(
                fs::metadata(path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        assert_eq!(fs::read(&self.image).unwrap(), PNG);
    }

    fn assert_stopped_and_cleaned(&self) {
        assert!(
            !is_running(self.parent),
            "analyzer PID {} is still running",
            self.parent
        );
        assert!(
            !is_running(self.descendant),
            "analyzer descendant PID {} is still running",
            self.descendant
        );
        for path in [&self.image, &self.schema, &self.result] {
            assert!(!path.exists(), "analyzer scratch file was not removed");
        }
    }
}

fn is_running(pid: u32) -> bool {
    let status = Command::new("/bin/ps")
        .args(["-p", &pid.to_string(), "-o", "stat="])
        .output()
        .unwrap();
    // A dead Linux orphan may temporarily retain a zombie entry if PID 1 has
    // not reaped it. It cannot run any analyzer work.
    status.status.success()
        && !String::from_utf8_lossy(&status.stdout)
            .trim_start()
            .starts_with('Z')
}

#[tokio::test]
async fn successful_and_failed_analysis_are_shared_by_http_and_actual_mcp() {
    let fixture = Fixture::start().await;
    let photo = fixture.control.join("local-fixture.png");
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&photo)
        .unwrap()
        .write_all(PNG)
        .unwrap();
    let mut mcp = fixture.bridge();

    let (status, success) = timeout(
        Duration::from_secs(8),
        read_response(fixture.start_photo().await),
    )
    .await
    .unwrap();
    assert_eq!(
        status,
        200,
        "{success}, fake completed: {}",
        fixture.control.join("invocations").exists()
    );
    assert_eq!(success["suggestion"]["name"], "Synthetic photo suggestion");
    assert_eq!(success["suggestion"]["production_date"], "2024");
    let result = mcp.analyze(2, &photo);
    assert_ne!(result["isError"], true, "{result}");
    assert_eq!(
        result["structuredContent"]["suggestion"],
        success["suggestion"]
    );
    fixture.clean_scratch().await;

    for (request_id, mode) in [(3, "invalid"), (4, "oversize"), (5, "failure")] {
        fixture.set_mode(mode);
        let result = timeout(
            Duration::from_secs(8),
            read_response(fixture.start_photo().await),
        )
        .await
        .unwrap();
        assert_http(result, 502, "ANALYSIS_FAILED");
        let result = mcp.analyze(request_id, &photo);
        assert_eq!(result["isError"], true, "{result}");
        assert_eq!(
            result["structuredContent"]["error"]["code"],
            "ANALYSIS_FAILED"
        );
        fixture.clean_scratch().await;
    }
    let invocations = fs::read_to_string(fixture.control.join("invocations")).unwrap();
    fixture.set_mode("unsupported");
    let unavailable = timeout(
        Duration::from_secs(8),
        read_response(fixture.start_photo().await),
    )
    .await
    .unwrap();
    assert_http(unavailable, 503, "ANALYSIS_UNAVAILABLE");
    let unavailable = mcp.analyze(6, &photo);
    assert_eq!(unavailable["isError"], true, "{unavailable}");
    assert_eq!(
        unavailable["structuredContent"]["error"]["code"],
        "ANALYSIS_UNAVAILABLE"
    );
    assert_eq!(
        fs::read_to_string(fixture.control.join("invocations")).unwrap(),
        invocations
    );
    fixture.clean_scratch().await;
    fixture.assert_confidential_output();
}

#[tokio::test]
async fn overload_and_cancellation_keep_permits_until_the_process_group_and_workspace_are_gone() {
    let fixture = Fixture::start().await;
    fixture.set_mode("hold");

    let first_http = fixture.start_photo().await;
    let first = fixture.await_fakes(1).await.pop().unwrap();
    first.assert_private(&fixture.data);
    assert!(is_running(first.parent));
    assert!(is_running(first.descendant));

    let second_http = fixture.start_photo().await;
    let second = fixture
        .await_fakes(2)
        .await
        .into_iter()
        .find(|receipt| receipt.parent != first.parent)
        .unwrap();
    second.assert_private(&fixture.data);
    assert!(is_running(first.parent));
    assert!(is_running(second.parent));
    assert!(is_running(second.descendant));

    let overloaded = timeout(
        Duration::from_secs(5),
        read_response(fixture.start_photo().await),
    )
    .await
    .expect("overloaded HTTP request must return without waiting for a running analyzer");
    assert_http(overloaded, 429, "ANALYSIS_BUSY");
    let photo = fixture.control.join("valid-mcp-photo.png");
    fs::write(&photo, PNG).unwrap();
    let mut bridge = fixture.bridge();
    let (bridge, overloaded) = timeout(
        Duration::from_secs(5),
        tokio::task::spawn_blocking(move || {
            let response = bridge.analyze(2, &photo);
            (bridge, response)
        }),
    )
    .await
    .expect("overloaded MCP request must return immediately")
    .unwrap();
    assert_eq!(overloaded["isError"], true, "{overloaded}");
    assert_eq!(
        overloaded["structuredContent"]["error"]["code"],
        "ANALYSIS_BUSY"
    );
    drop(bridge);

    let (status, imported) = timeout(Duration::from_secs(5), fixture.import_suggestion())
        .await
        .unwrap();
    assert_eq!(status, 200, "{imported}");
    assert_eq!(imported["suggestion"]["name"], "Manually imported fixture");
    assert!(
        !fixture.control.join("invocations").exists(),
        "busy/manual requests spawned an analyzer"
    );

    fixture.set_mode("success");
    fs::write(
        fixture.control.join("require-stopped"),
        format!("{}\n{}\n", first.parent, first.descendant),
    )
    .unwrap();
    drop(first_http);
    let next = timeout(Duration::from_secs(8), async {
        loop {
            let result = read_response(fixture.start_photo().await).await;
            if result.0 == 200 {
                break result.1;
            }
            assert_http(result, 429, "ANALYSIS_BUSY");
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("disconnect must clean the first permit before the normal execution deadline");
    assert_eq!(next["suggestion"]["name"], "Synthetic photo suggestion");
    assert!(
        !fixture.control.join("overlap").exists(),
        "a replacement started before the cancelled process group stopped"
    );
    first.assert_stopped_and_cleaned();
    assert!(is_running(second.parent));
    assert!(is_running(second.descendant));

    fixture.release(&second);
    let (status, result) = timeout(Duration::from_secs(8), read_response(second_http))
        .await
        .unwrap();
    assert_eq!(status, 200, "{result}");
    second.assert_stopped_and_cleaned();
    fixture.clean_scratch().await;
    fixture.assert_confidential_output();
}

#[tokio::test]
#[ignore = "takes the production analyzer's full 60-second deadline"]
async fn production_analysis_deadline_returns_504_and_cleans_the_process_group() {
    let fixture = Fixture::start().await;
    fixture.set_mode("hold");
    let started = Instant::now();
    let request = fixture.start_photo().await;
    let receipt = fixture.await_fakes(1).await.pop().unwrap();
    receipt.assert_private(&fixture.data);
    let result = timeout(Duration::from_secs(80), read_response(request))
        .await
        .expect("production analyzer deadline expired without a response");
    assert_http(result, 504, "ANALYSIS_TIMEOUT");
    assert!(started.elapsed() >= Duration::from_secs(59));
    receipt.assert_stopped_and_cleaned();
    fixture.clean_scratch().await;

    fixture.set_mode("success");
    let (status, next) = timeout(
        Duration::from_secs(8),
        read_response(fixture.start_photo().await),
    )
    .await
    .unwrap();
    assert_eq!(status, 200, "{next}");
    fixture.clean_scratch().await;
    fixture.assert_confidential_output();
}
