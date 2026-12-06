use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Stdio};

use serde_json::{Value, json};

use crate::support::{Sandbox, fixture_command};

pub struct Mcp {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    request_id: u64,
    _working_dir: Sandbox,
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
        let mut child = fixture_command(private_executable, working_dir.path())
            .arg("--data-dir")
            .arg(data)
            .args(["mcp", "serve"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start local MCP STDIO");
        let mut fixture = Self {
            input: child.stdin.take().unwrap(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
            request_id: 0,
            _working_dir: working_dir,
        };
        let initialize = fixture.request(
            "initialize",
            json!({
                "protocolVersion":"2025-06-18", "capabilities":{},
                "clientInfo":{"name":"transport-fixture","version":"1.0"}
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
        if self.output.read_line(&mut line).unwrap() == 0 {
            let status = self.child.wait().unwrap();
            let mut diagnostic = String::new();
            self.child
                .stderr
                .take()
                .unwrap()
                .take(65_536)
                .read_to_string(&mut diagnostic)
                .unwrap();
            panic!("MCP STDIO exited during {method} ({status}): {diagnostic}");
        }
        let response: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(response["id"], self.request_id);
        assert!(response.get("result").is_some(), "{response}");
        response["result"].clone()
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
