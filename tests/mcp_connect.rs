#![cfg(unix)]

#[allow(dead_code)]
mod support;

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use support::{Sandbox, fixture_command};

const WAIT: Duration = Duration::from_secs(8);

struct Process(Child);

impl Process {
    fn wait(&mut self) -> ExitStatus {
        let deadline = Instant::now() + WAIT;
        loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                return status;
            }
            assert!(Instant::now() < deadline, "fixture did not exit");
            thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn adjacent_port() -> u16 {
    for _ in 0..50 {
        let first = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = first.local_addr().unwrap().port();
        if port < u16::MAX && TcpListener::bind((Ipv4Addr::LOCALHOST, port + 1)).is_ok() {
            return port;
        }
    }
    panic!("no adjacent disposable ports available");
}

fn cli(data: &Path, workdir: &Path, port: u16) -> Command {
    let mut command = fixture_command(env!("CARGO_BIN_EXE_mywardrobehelper"), workdir);
    command.arg("--data-dir").arg(data).args([
        "--host",
        "127.0.0.1",
        "--port",
        &port.to_string(),
        "--log-level",
        "warn",
    ]);
    command
}

fn bridge(data: &Path, workdir: &Path, port: u16) -> (Process, Receiver<String>) {
    let mut child = cli(data, workdir, port)
        .args(["mcp", "connect"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let (send, receive) = mpsc::sync_channel(2);
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if send.send(line).is_err() {
                break;
            }
        }
    });
    (Process(child), receive)
}

fn initialize(bridge: &mut Process) {
    let request = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "fixture", "version": "1"}
        }
    });
    writeln!(bridge.0.stdin.as_mut().unwrap(), "{request}").unwrap();
}

fn response(output: &Receiver<String>, id: u64) {
    let line = output.recv_timeout(WAIT).expect("bridge did not respond");
    let value: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(value["id"], id);
    assert!(value["result"].is_object());
}

#[tokio::test]
async fn connector_flushes_replies_and_exits_on_eof_from_either_side() {
    let sandbox = Sandbox::new();
    let context = sandbox.context().await;
    let root = sandbox.path().canonicalize().unwrap();
    let data = context.config.data_dir.canonicalize().unwrap();
    let port = adjacent_port();
    let mut server = Process(
        cli(&data, &root, port)
            .arg("run")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port + 1).into();
    let deadline = Instant::now() + WAIT;
    while TcpStream::connect_timeout(&address, Duration::from_millis(100)).is_err() {
        assert!(Instant::now() < deadline, "MCP listener did not start");
        thread::sleep(Duration::from_millis(20));
    }

    let (mut local_eof, output) = bridge(&data, &root, port);
    initialize(&mut local_eof);
    let ping = json!({"jsonrpc": "2.0", "id": 2, "method": "ping"});
    writeln!(local_eof.0.stdin.as_mut().unwrap(), "{ping}").unwrap();
    drop(local_eof.0.stdin.take());
    response(&output, 1);
    response(&output, 2);
    assert!(local_eof.wait().success());

    let mut broken_output = Process(
        cli(&data, &root, port)
            .args(["mcp", "connect"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    drop(broken_output.0.stdout.take());
    initialize(&mut broken_output);
    assert!(broken_output.0.stdin.is_some());
    assert_eq!(broken_output.wait().code(), Some(1));

    let (mut remote_eof, output) = bridge(&data, &root, port);
    initialize(&mut remote_eof);
    response(&output, 1);
    assert!(remote_eof.0.stdin.is_some());
    let pid = libc::pid_t::try_from(server.0.id()).unwrap();
    // SAFETY: this test owns the disposable CLI child and has not reaped it.
    assert_eq!(unsafe { libc::kill(pid, libc::SIGTERM) }, 0);
    assert!(server.wait().success());
    assert!(remote_eof.wait().success());
}
