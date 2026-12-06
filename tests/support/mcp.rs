use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::support::{Sandbox, fixture_command};

const IO_LIMIT: Duration = Duration::from_secs(8);
const MESSAGE_LIMIT: usize = 262_144;

pub struct Mcp {
    child: Child,
    commands: Sender<PipeRequest>,
    stderr: PathBuf,
    request_id: u64,
    check_frame: Option<fn(&[u8])>,
    _working_dir: Sandbox,
}

struct PipeRequest {
    wire: String,
    wants_reply: bool,
    events: Sender<PipeEvent>,
}

enum PipeEvent {
    Reading,
    Finished(io::Result<Vec<u8>>),
}

impl Mcp {
    pub fn new(data: &Path) -> Self {
        let executable = Path::new(env!("CARGO_BIN_EXE_mywardrobehelper"));
        let private_executable = data.parent().unwrap().join(executable.file_name().unwrap());
        // Preserve the pinned executable inode across restarts. Rewriting an
        // executed file can invalidate its cached code signature on macOS.
        if !private_executable.is_file() {
            std::fs::copy(executable, &private_executable)
                .expect("copy the MCP fixture executable");
        }
        let working_dir = Sandbox::new();
        let mut command = fixture_command(private_executable, working_dir.path());
        command.arg("--data-dir").arg(data).args(["mcp", "serve"]);
        Self::spawn(command, working_dir, None)
    }

    pub fn spawn(
        mut command: Command,
        working_dir: Sandbox,
        check_frame: Option<fn(&[u8])>,
    ) -> Self {
        let stderr = working_dir.path().join("mcp-stderr.log");
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(File::create(&stderr).expect("create isolated MCP fixture diagnostic log"))
            .spawn()
            .expect("start local MCP fixture");
        let input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        let (commands, requests) = mpsc::channel();
        let mut fixture = Self {
            child,
            commands,
            stderr,
            request_id: 0,
            check_frame,
            _working_dir: working_dir,
        };
        // A std thread keeps blocking pipe reads independent of Tokio teardown.
        // On timeout the test drops the fixture, which kills and reaps this child.
        std::thread::Builder::new()
            .name("mcp-fixture-pipes".into())
            .spawn(move || exchange_frames(input, output, requests))
            .expect("start MCP fixture pipe worker");

        let initialize = fixture.request(
            "initialize",
            json!({
                "protocolVersion":"2025-06-18", "capabilities":{},
                "clientInfo":{"name":"transport-fixture","version":"1.0"}
            }),
        );
        assert_eq!(initialize["protocolVersion"], "2025-06-18");
        fixture.exchange(
            "notifications/initialized",
            json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
            false,
        );
        fixture
    }

    fn exchange(&mut self, stage: &str, message: Value, wants_reply: bool) -> Vec<u8> {
        let (events, replies) = mpsc::channel();
        let request = PipeRequest {
            wire: format!("{message}\n"),
            wants_reply,
            events,
        };
        if self.commands.send(request).is_err() {
            self.io_error(stage, "queue", "pipe worker stopped");
        }

        let deadline = Instant::now() + IO_LIMIT;
        let mut phase = "write";
        loop {
            let time_left = deadline.saturating_duration_since(Instant::now());
            match replies.recv_timeout(time_left) {
                Ok(PipeEvent::Reading) => phase = "read",
                Ok(PipeEvent::Finished(Ok(frame))) => return frame,
                Ok(PipeEvent::Finished(Err(error))) => self.io_error(stage, phase, error),
                Err(error) => self.io_error(stage, phase, error),
            }
        }
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.request_id += 1;
        let stage = params
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(method)
            .to_owned();
        let frame = self.exchange(
            &stage,
            json!({
                "jsonrpc":"2.0","id":self.request_id,"method":method,"params":params
            }),
            true,
        );
        if let Some(check) = self.check_frame {
            check(&frame);
        }
        let response: Value = serde_json::from_slice(&frame).unwrap_or_else(|error| {
            panic!("MCP fixture returned invalid JSON during {stage}: {error}")
        });
        assert_eq!(response["id"], self.request_id);
        assert!(response.get("result").is_some(), "{response}");
        response["result"].clone()
    }

    fn io_error(&mut self, stage: &str, phase: &str, error: impl std::fmt::Display) -> ! {
        let status = self.child.try_wait().expect("query MCP fixture process");
        let stderr_bytes = self.stderr.metadata().ok().map(|file| file.len());
        panic!(
            "MCP fixture {phase} failed during {stage}: {error}; child status: {status:?}; stderr bytes: {stderr_bytes:?}"
        );
    }

    pub fn tool(&mut self, tool: &str, arguments: Value) -> Value {
        self.request("tools/call", json!({"name":tool, "arguments":arguments}))
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn exchange_frames(mut input: ChildStdin, output: ChildStdout, requests: Receiver<PipeRequest>) {
    let mut output = BufReader::new(output);
    for request in requests {
        let result = input
            .write_all(request.wire.as_bytes())
            .and_then(|()| input.flush());
        let reply = match result {
            Ok(()) if request.wants_reply => {
                if request.events.send(PipeEvent::Reading).is_err() {
                    break;
                }
                read_frame(&mut output)
            }
            Ok(()) => Ok(Vec::new()),
            Err(error) => Err(error),
        };
        if request.events.send(PipeEvent::Finished(reply)).is_err() {
            break;
        }
    }
}

fn read_frame(output: &mut BufReader<ChildStdout>) -> io::Result<Vec<u8>> {
    let mut frame = Vec::new();
    output
        .take(MESSAGE_LIMIT as u64)
        .read_until(b'\n', &mut frame)?;
    if frame.last() == Some(&b'\n') {
        return Ok(frame);
    }
    if frame.len() == MESSAGE_LIMIT {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "MCP fixture JSON-RPC frame exceeds the limit",
        ));
    }
    Err(io::ErrorKind::UnexpectedEof.into())
}
