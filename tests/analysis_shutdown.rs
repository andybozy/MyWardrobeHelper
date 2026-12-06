#![cfg(unix)]

mod support;

use std::fs;
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use axum::http::StatusCode;
use serde_json::Value;
use support::{Rest, Sandbox, fixture_command};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::time::{sleep, timeout};

const FAKE: &str = r#"#!/bin/sh
set -eu
case "$1" in
    --version) printf 'codex-cli 0.120.0\n'; exit 0 ;;
    login) exit 0 ;;
    exec) for option do [ "$option" != --help ] || exit 0; done ;;
    *) exit 91 ;;
esac
control="${0%/*}/../control"
/bin/sleep 15 &
printf '%s %s\n' "$$" "$!" > "$control/ready.tmp"
/bin/mv "$control/ready.tmp" "$control/ready"
wait
"#;

struct CliChild(Child);

impl CliChild {
    async fn terminate(&mut self) {
        let pid = libc::pid_t::try_from(self.0.id()).unwrap();
        // SAFETY: this PID belongs to the disposable CLI that this test
        // spawned and still owns. Send its ordinary shutdown signal.
        assert_eq!(unsafe { libc::kill(pid, libc::SIGTERM) }, 0);
        let status = timeout(Duration::from_secs(7), async {
            loop {
                if let Some(status) = self.0.try_wait().unwrap() {
                    return status;
                }
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("CLI did not exit after SIGTERM");
        assert!(
            status.success(),
            "CLI did not shut down gracefully: {status}"
        );
    }
}

impl Drop for CliChild {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

async fn wait_until(mut done: impl FnMut() -> bool) {
    timeout(Duration::from_secs(10), async {
        while !done() {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("disposable service did not reach the expected state");
}

fn reserve_adjacent_ports() -> u16 {
    for _ in 0..50 {
        let first = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = first.local_addr().unwrap().port();
        if port < u16::MAX && TcpListener::bind(("127.0.0.1", port + 1)).is_ok() {
            return port;
        }
    }
    panic!("no adjacent disposable ports available");
}

fn cli(data: &Path) -> Command {
    let mut command = fixture_command(
        env!("CARGO_BIN_EXE_mywardrobehelper"),
        data.parent().unwrap(),
    );
    command
        .arg("--data-dir")
        .arg(data)
        .args(["--log-level", "info"])
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

fn running(pid: &str) -> bool {
    let output = Command::new("/bin/ps")
        .args(["-p", pid, "-o", "stat="])
        .output()
        .unwrap();
    let state = std::str::from_utf8(&output.stdout).unwrap().trim();
    !state.is_empty() && !state.starts_with('Z')
}

#[tokio::test]
async fn run_on_sigterm_cancels_and_cleans_live_analysis_before_exit() {
    let sandbox = Sandbox::new();
    let context = sandbox.context().await;
    let data = context.config.data_dir.clone();
    let root = sandbox.path().canonicalize().unwrap();
    let bin = root.join("bin");
    let control = root.join("control");
    fs::create_dir(&bin).unwrap();
    fs::create_dir(&control).unwrap();
    let fake = bin.join("codex");
    fs::write(&fake, FAKE).unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o700)).unwrap();
    let rest = Rest::new(context).await;
    rest.json("GET", "/server-info", Value::Null, StatusCode::OK)
        .await;

    let port = reserve_adjacent_ports();
    let ready_log = root.join("cli-ready.log");
    let mut server = CliChild(
        cli(&data)
            .env("PATH", &bin)
            .args(["--host", "127.0.0.1", "--port", &port.to_string(), "run"])
            .stdout(fs::File::create(&ready_log).unwrap())
            .spawn()
            .unwrap(),
    );
    wait_until(|| {
        fs::read_to_string(&ready_log)
            .is_ok_and(|log| log.contains("Local UI:") && log.contains("Codex MCP:"))
    })
    .await;

    let address = format!("127.0.0.1:{port}");
    let mut connection = TcpStream::connect(&address).await.unwrap();
    let mut multipart = b"--fixture\r\nContent-Disposition: form-data; name=\"file\"; filename=\"fixture.png\"\r\nContent-Type: image/png\r\n\r\n".to_vec();
    multipart.extend_from_slice(include_bytes!("fixtures/media/swatch.png"));
    multipart.extend_from_slice(b"\r\n--fixture--\r\n");
    connection.write_all(format!(
        "POST /api/v1/items/analyze-photo HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {}\r\nContent-Type: multipart/form-data; boundary=fixture\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        rest.lease.session_token, multipart.len(),
    ).as_bytes()).await.unwrap();
    connection.write_all(&multipart).await.unwrap();
    let receipt = control.join("ready");
    wait_until(|| receipt.exists()).await;
    let receipt = fs::read_to_string(receipt).unwrap();
    let (leader, descendant) = receipt.trim().split_once(' ').unwrap();
    assert!(running(leader) && running(descendant));

    server.terminate().await;
    assert!(!running(leader) && !running(descendant));
    assert!(fs::read_dir(data.join("codex")).unwrap().all(|entry| {
        !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("analysis-")
    }));
    drop(connection);
}

#[tokio::test]
async fn idle_stdio_mcp_exits_on_sigterm_with_stdin_still_open() {
    let sandbox = Sandbox::new();
    let context = sandbox.context().await;
    let mut server = CliChild(
        cli(&context.config.data_dir)
            .args(["mcp", "serve"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    wait_until(|| {
        fs::read_to_string(&context.layout.operations_log_file)
            .is_ok_and(|log| log.contains("Starting embedded MCP server over STDIO"))
    })
    .await;
    assert!(server.0.stdin.is_some());
    server.terminate().await;
}
