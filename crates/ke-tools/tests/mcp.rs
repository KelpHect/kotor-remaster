//! `ke mcp` as an agent's client uses it: one line of JSON for each message.

use std::io::{BufRead as _, BufReader, Write as _};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use ke_reflect::json::{Json, JsonValue};

struct Client {
    child: Child,
    input: Option<ChildStdin>,
    lines: Receiver<String>,
}

impl Client {
    fn start(options: &[&str]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_ke"))
            .args(["--engine", "test"])
            .args(options)
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("ke starts");
        let output = BufReader::new(child.stdout.take().expect("it is a pipe"));
        let (sender, lines) = mpsc::channel();
        thread::spawn(move || output.lines().map_while(Result::ok).try_for_each(|line| sender.send(line)));
        Self { input: child.stdin.take(), child, lines }
    }

    fn send(&mut self, message: &str) {
        writeln!(self.input.as_mut().expect("it is open"), "{message}").expect("ke is listening");
    }

    fn receive(&self) -> String {
        self.lines.recv_timeout(Duration::from_secs(30)).expect("ke answers every request")
    }

    /// Sends a request of the current revision and gives the answer.
    fn ask(&mut self, id: u32, method: &str, parameters: &str) -> String {
        self.send(&request(id, method, parameters));
        self.receive()
    }

    /// Calls a tool and gives the result.
    fn call(&mut self, id: u32, name: &str, arguments: &str) -> String {
        self.ask(id, "tools/call", &format!(r#""name": "{name}", "arguments": {arguments}, "#))
    }

    /// Closes the client's end and waits for the server.
    fn end(mut self) {
        self.input = None;
        assert!(self.child.wait().expect("it can be waited for").success());
    }
}

fn request(id: u32, method: &str, parameters: &str) -> String {
    format!(
        r#"{{"jsonrpc": "2.0", "id": {id}, "method": "{method}", "params": {{{parameters}"_meta": {{"io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientCapabilities": {{}}}}}}}}"#
    )
}

/// Follows names and positions into a message.
fn at<'a>(message: &'a Json<'a>, path: &[&str]) -> &'a Json<'a> {
    path.iter().fold(message, |json, step| match step.parse::<usize>() {
        Ok(position) => &json.items()[position],
        Err(_) => json.get(step).unwrap_or_else(|| panic!("no `{step}` in {json:?}")),
    })
}

fn parse(message: &str) -> Json<'_> {
    Json::parse(message).expect("every line is JSON")
}

#[test]
fn an_agent_lists_the_tools_and_calls_them() {
    let mut client = Client::start(&[]);
    let discovered = client.ask(1, "server/discover", "");
    let discovered = parse(&discovered);
    assert_eq!(at(&discovered, &["result", "supportedVersions", "0"]).as_text(), Some("2026-07-28"));
    at(&discovered, &["result", "capabilities", "tools"]);

    let list = client.ask(2, "tools/list", "");
    let list = parse(&list);
    let tools = at(&list, &["result", "tools"]).items();
    let names: Vec<_> = tools.iter().map(|tool| at(tool, &["name"]).as_text().expect("a name")).collect();
    assert_eq!(names[..4], ["describe", "read", "parts", "change"]);
    let water = &tools[names.iter().position(|name| *name == "water").expect("the garden has it")];
    assert_eq!(
        at(water, &["description"]).as_text(),
        Some("Waters all plants, so that they grow. It takes a litre for each.")
    );
    assert_eq!(at(water, &["inputSchema", "properties", "factor", "maximum"]).value, JsonValue::Number("2"));
    assert_eq!(at(water, &["annotations", "readOnlyHint"]).value, JsonValue::Bool(false));
    for tool in tools {
        for schema in ["inputSchema", "outputSchema"] {
            assert_eq!(at(tool, &[schema, "type"]).as_text(), Some("object"), "older clients refuse anything else");
        }
    }

    // An agent's loop: look, change, look, take back.
    let read = r#"{"target": "garden", "path": "plants[0].height"}"#;
    let height = |client: &mut Client, id| {
        let answer = client.call(id, "read", read);
        let answer = parse(&answer);
        assert_eq!(at(&answer, &["result", "isError"]).value, JsonValue::Bool(false));
        let JsonValue::Number(height) = at(&answer, &["result", "structuredContent", "value"]).value else { panic!() };
        height.to_owned()
    };
    assert_eq!(height(&mut client, 3), "0.8");
    client.call(4, "water", r#"{"factor": 2}"#);
    assert_eq!(height(&mut client, 5), "1.6");
    let undone = client.call(6, "undo", "{}");
    let text = at(&parse(&undone), &["result", "content", "0", "text"]).as_text().expect("a text").to_owned();
    assert_eq!(text, r#"{"command": "water {\"factor\": 2}", "parts": 3}"#);
    assert_eq!(height(&mut client, 7), "0.8");
    client.end();
}

#[test]
fn an_older_client_starts_with_a_handshake() {
    let mut client = Client::start(&[]);
    client.send(r#"{"jsonrpc": "2.0", "id": "a", "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}}"#);
    let answer = client.receive();
    let answer = parse(&answer);
    assert_eq!(at(&answer, &["id"]).as_text(), Some("a"));
    assert_eq!(at(&answer, &["result", "protocolVersion"]).as_text(), Some("2025-06-18"));
    assert_eq!(at(&answer, &["result", "serverInfo", "name"]).as_text(), Some("kotor-remaster"));
    client.send(r#"{"jsonrpc": "2.0", "method": "notifications/initialized"}"#);
    client.send(r#"{"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "echo", "arguments": {"text": "ção"}}}"#);
    let answer = client.receive();
    assert_eq!(at(&parse(&answer), &["result", "structuredContent", "text"]).as_text(), Some("ção"));
    client.send(r#"{"jsonrpc": "2.0", "id": 3, "method": "ping"}"#);
    at(&parse(&client.receive()), &["result"]);
    client.end();
}

#[test]
fn failures_reach_the_agent() {
    let mut client = Client::start(&["--time-limit", "0.5"]);
    let error = |message: &str| {
        let message = parse(message);
        let JsonValue::Number(code) = at(&message, &["error", "code"]).value else { panic!() };
        (code.to_owned(), at(&message, &["error", "message"]).as_text().expect("a text").to_owned())
    };
    let told = |message: &str| {
        let message = parse(message);
        assert_eq!(at(&message, &["result", "isError"]).value, JsonValue::Bool(true));
        at(&message, &["result", "content", "0", "text"]).as_text().expect("a text").to_owned()
    };
    client.send("{");
    let unread = client.receive();
    assert_eq!((error(&unread).0.as_str(), parse(&unread).get("id")), ("-32700", None));
    client.send(r#"{"jsonrpc": "2.0", "id": 1, "method": "tools/list"}"#);
    assert_eq!(error(&client.receive()).0, "-32602", "the request names no revision");
    client.send(&request(2, "tools/list", "").replace("2026-07-28", "1900-01-01"));
    let refused = client.receive();
    assert_eq!(error(&refused).0, "-32022");
    assert_eq!(at(&parse(&refused), &["error", "data", "supported", "0"]).as_text(), Some("2026-07-28"));
    assert_eq!(error(&client.ask(3, "prompts/list", "")).0, "-32601");
    assert_eq!(
        error(&client.call(4, "dance", "{}")),
        ("-32602".into(), "there is no command `dance`; `describe` lists all".into())
    );
    assert_eq!(
        told(&client.call(5, "water", r#"{"factor": 9}"#)),
        "line 1: factor: 9 isn't allowed; allowed are 1 to 2"
    );

    // The engine is started again after each of these.
    client.call(6, "water", "{}");
    assert!(told(&client.call(7, "crash", "{}")).contains("this crash was asked for"));
    assert!(told(&client.call(8, "hang", r#"{"seconds": 50}"#)).contains("the engine was stopped"));
    assert!(told(&client.call(9, "undo", "{}")).contains("nothing was changed"), "this engine is new");
    client.end();
}

#[test]
fn a_cancelled_call_gets_no_answer() {
    let mut client = Client::start(&[]);
    client.send(&request(1, "tools/call", r#""name": "wait", "arguments": {"seconds": 1}, "#));
    client.send(&request(2, "tools/call", r#""name": "echo", "arguments": {"text": "two"}, "#));
    client.send(&request(3, "tools/call", r#""name": "echo", "arguments": {"text": "three"}, "#));
    client.send(r#"{"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 1}}"#);
    client.send(r#"{"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 2}}"#);
    let answer = client.receive();
    assert_eq!(at(&parse(&answer), &["result", "structuredContent", "text"]).as_text(), Some("three"));
    client.end();
}

#[test]
fn the_server_ends_with_its_client_even_when_the_engine_hangs() {
    let mut client = Client::start(&[]);
    client.send(&request(1, "tools/call", r#""name": "hang", "arguments": {"seconds": 50}, "#));
    thread::sleep(Duration::from_millis(300));
    client.end();
    // The engine notices it, too, and ends two seconds later. The test waits, so that it leaves nothing behind.
    thread::sleep(Duration::from_millis(2500));
}
