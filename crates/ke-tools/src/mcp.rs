//! The Model Context Protocol over standard input and output: the commands of the engine as tools for agents.
//!
//! It serves revision 2026-07-28, in which every request names its revision, and the older ones that start with a
//! handshake. <https://modelcontextprotocol.io/specification/2026-07-28>

use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use ke_reflect::json::{AnyJson, Json, JsonValue, JsonWriter};
use ke_tools::{Engine, Failure, FailureKind, Request, Response};

/// The revision whose requests stand for themselves.
const MODERN: &str = "2026-07-28";
/// Revisions with a handshake, the newest first.
const LEGACY: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "Commands and queries of the KOTOR Remaster engine. `describe` without arguments lists them \
    all, together with the targets whose content `read`, `parts` and `change` reach by path; with a name it describes one \
    thing with units and allowed values. Every change can be taken back with `undo`. The engine starts with the first call. \
    When it crashes, the answer says so, and the next call starts a new one.";

/// Error codes of JSON-RPC and of the protocol.
const NOT_JSON: i32 = -32700;
const NOT_A_REQUEST: i32 = -32600;
const NO_SUCH_METHOD: i32 = -32601;
const WRONG_PARAMETERS: i32 = -32602;
const INTERNAL: i32 = -32603;
const OTHER_REVISION: i32 = -32022;

/// Something the server waits for.
enum Event {
    /// A line from the client.
    Line(String),
    /// The client has gone.
    End,
    /// The engine is done with the call.
    Answered(Response),
    /// The engine has described its commands.
    Listed(Result<Vec<Tool>, Failure>),
}

/// What the thread with the engine does.
enum Job {
    Call(Request),
    List,
}

/// A request that waits for the engine, by the JSON of its id.
struct Waiting {
    id: String,
    /// `None` for the list of tools.
    call: Option<Request>,
    cancelled: bool,
}

/// A command as the engine describes it.
#[derive(Clone)]
struct Tool {
    name: String,
    about: String,
    changes: bool,
    arguments: AnyJson,
    answer: AnyJson,
}

/// Serves until the client closes its end. `open` starts an engine; it is called again after a crash.
pub fn serve(
    input: impl Read + Send + 'static,
    output: impl Write,
    open: impl Fn() -> Result<Engine, Failure> + Send + 'static,
    time_limit: f32,
) -> io::Result<()> {
    let (events, happened) = mpsc::channel();
    let (jobs, work) = mpsc::channel();
    let lines = events.clone();
    thread::Builder::new().name("client".into()).spawn(move || {
        for line in BufReader::new(input).lines().map_while(Result::ok) {
            if lines.send(Event::Line(line)).is_err() {
                return;
            }
        }
        let _ = lines.send(Event::End);
    })?;
    let engine =
        thread::Builder::new().name("engine".into()).spawn(move || run_jobs(&work, &events, open, time_limit))?;
    let mut server = Server { output, jobs, waiting: VecDeque::new(), tools: None, time_limit, handshake_done: false };
    for event in happened {
        match event {
            Event::Line(line) if line.trim().is_empty() => {}
            Event::Line(line) => server.message(&line)?,
            Event::Answered(response) => server.answered(&response)?,
            Event::Listed(tools) => server.listed(tools)?,
            Event::End => break,
        }
    }
    // Without jobs the thread ends, and with it the engine. One that hangs ends by itself, because its input has ended.
    let is_idle = server.waiting.is_empty();
    drop(server);
    if is_idle {
        let _ = engine.join();
    }
    Ok(())
}

/// Keeps the engine and does one job after the other.
fn run_jobs(work: &Receiver<Job>, events: &Sender<Event>, open: impl Fn() -> Result<Engine, Failure>, time_limit: f32) {
    let mut engine: Option<Engine> = None;
    for job in work {
        if engine.as_ref().is_some_and(|engine| !engine.is_usable()) {
            engine = None;
        }
        let running = match &mut engine {
            Some(engine) => Ok(engine),
            None => open().map(|started| engine.insert(started)),
        };
        let event = match (job, running) {
            (Job::Call(request), Ok(engine)) => Event::Answered(engine.call(&request)),
            (Job::Call(_), Err(failure)) => Event::Answered(Response::Failure(failure)),
            (Job::List, Ok(engine)) => Event::Listed(list_tools(engine, time_limit)),
            (Job::List, Err(failure)) => Event::Listed(Err(failure)),
        };
        if events.send(event).is_err() {
            return;
        }
    }
}

/// Asks the engine for all its commands, and for the description of each.
fn list_tools(engine: &mut Engine, time_limit: f32) -> Result<Vec<Tool>, Failure> {
    let mut ask =
        |arguments: AnyJson| match engine.call(&Request { command: "describe".to_owned(), arguments, time_limit }) {
            Response::Answer(answer) => Ok(answer),
            Response::Failure(failure) => Err(failure),
        };
    let text = |json: &Json<'_>, name: &str| json.get(name).and_then(Json::as_text).unwrap_or_default().to_owned();
    let copy = |json: &Json<'_>, name: &str| {
        let mut writer = JsonWriter::one_line();
        json.get(name).inspect(|part| writer.json(part));
        AnyJson::new(writer.finish()).unwrap_or_default()
    };
    let mut tools = Vec::new();
    let mut cursor = Some("0".to_owned());
    while let Some(start) = cursor {
        let page = AnyJson::new(format!(r#"{{"cursor": "{start}"}}"#)).expect("a cursor is a number");
        let list = ask(page)?;
        let list = list.parse();
        let Some(list) = list.get("All") else { break };
        cursor = list.get("next").and_then(Json::as_text).map(str::to_owned);
        for entry in list.get("entries").map(Json::items).unwrap_or_default() {
            if text(entry, "kind") == "Target" {
                continue;
            }
            let about = ask(crate::named(&text(entry, "name")))?;
            let about = about.parse();
            let Some(about) = about.get("Command") else { continue };
            tools.push(Tool {
                name: text(about, "name"),
                about: text(about, "about"),
                changes: about.get("changes").is_some_and(|changes| changes.value == JsonValue::Bool(true)),
                arguments: copy(about, "arguments"),
                answer: copy(about, "answer"),
            });
        }
    }
    Ok(tools)
}

struct Server<W> {
    output: W,
    jobs: Sender<Job>,
    /// The first one is with the engine.
    waiting: VecDeque<Waiting>,
    tools: Option<Vec<Tool>>,
    time_limit: f32,
    /// Whether the client has started with `initialize`, so that its requests don't name a revision.
    handshake_done: bool,
}

impl<W: Write> Server<W> {
    fn message(&mut self, line: &str) -> io::Result<()> {
        let message = match Json::parse(line) {
            Ok(message) => message,
            Err(error) => return self.error(None, NOT_JSON, &format!("not JSON: {error}"), None),
        };
        let id = message.get("id").map(|id| {
            let mut writer = JsonWriter::one_line();
            writer.json(id);
            writer.finish()
        });
        let Some(method) = message.get("method").and_then(Json::as_text) else {
            return self.error(id.as_deref(), NOT_A_REQUEST, "a request has a `method`", None);
        };
        let nothing = Json { line: 1, value: JsonValue::Object(Vec::new()) };
        let parameters = message.get("params").unwrap_or(&nothing);
        match id {
            Some(id) => self.request(id, method, parameters),
            None if method == "notifications/cancelled" => {
                self.cancel(parameters);
                Ok(())
            }
            None => Ok(()),
        }
    }

    fn request(&mut self, id: String, method: &str, parameters: &Json<'_>) -> io::Result<()> {
        let revision = parameters.get("_meta").and_then(|meta| meta.get("io.modelcontextprotocol/protocolVersion"));
        match revision.and_then(Json::as_text) {
            Some(MODERN) => {}
            Some(other) => {
                let mut data = JsonWriter::one_line();
                data.object();
                data.name("supported");
                data.list();
                [MODERN].iter().chain(&LEGACY).for_each(|revision| data.text(revision));
                data.end();
                data.name("requested");
                data.text(other);
                data.end();
                return self.error(Some(&id), OTHER_REVISION, "Unsupported protocol version", Some(&data.finish()));
            }
            None if method == "initialize" => return self.initialize(&id, parameters),
            None if self.handshake_done => {}
            None => {
                let text = format!("the request doesn't name its protocol version in `_meta`; {MODERN} needs that");
                return self.error(Some(&id), WRONG_PARAMETERS, &text, None);
            }
        }
        match method {
            "server/discover" => self.result(&id, |result| {
                result.name("supportedVersions");
                result.list();
                [MODERN].iter().chain(&LEGACY).for_each(|revision| result.text(revision));
                result.end();
                capabilities(result);
                may_be_kept(result);
            }),
            "ping" => self.result(&id, |_| {}),
            "tools/list" if self.tools.is_some() => self.list(&id),
            "tools/list" => self.wait_for_engine(id, None),
            "tools/call" => {
                let Some(name) = parameters.get("name").and_then(Json::as_text) else {
                    return self.error(Some(&id), WRONG_PARAMETERS, "`name` says which tool to call", None);
                };
                let mut arguments = JsonWriter::one_line();
                parameters.get("arguments").inspect(|given| arguments.json(given));
                let arguments = AnyJson::new(arguments.finish()).unwrap_or_default();
                let request = Request { command: name.to_owned(), arguments, time_limit: self.time_limit };
                self.wait_for_engine(id, Some(request))
            }
            _ => self.error(Some(&id), NO_SUCH_METHOD, &format!("there is no method `{method}`"), None),
        }
    }

    fn initialize(&mut self, id: &str, parameters: &Json<'_>) -> io::Result<()> {
        self.handshake_done = true;
        let asked = parameters.get("protocolVersion").and_then(Json::as_text);
        let revision = LEGACY.into_iter().find(|revision| Some(*revision) == asked).unwrap_or(LEGACY[0]);
        self.result(id, |result| {
            result.name("protocolVersion");
            result.text(revision);
            result.name("serverInfo");
            server_info(result);
            capabilities(result);
        })
    }

    fn wait_for_engine(&mut self, id: String, call: Option<Request>) -> io::Result<()> {
        self.waiting.push_back(Waiting { id, call, cancelled: false });
        if self.waiting.len() == 1 { self.start_next() } else { Ok(()) }
    }

    /// Hands the first request that waits to the engine.
    fn start_next(&mut self) -> io::Result<()> {
        while self.waiting.front().is_some_and(|waiting| waiting.cancelled) {
            self.waiting.pop_front();
        }
        let Some(waiting) = self.waiting.front() else { return Ok(()) };
        let job = waiting.call.clone().map_or(Job::List, Job::Call);
        self.jobs.send(job).map_err(|_| io::Error::other("the thread with the engine has ended"))
    }

    fn cancel(&mut self, parameters: &Json<'_>) {
        let mut id = JsonWriter::one_line();
        parameters.get("requestId").inspect(|given| id.json(given));
        let id = id.finish();
        self.waiting.iter_mut().filter(|waiting| waiting.id == id).for_each(|waiting| waiting.cancelled = true);
    }

    /// Takes the request that was with the engine off the queue. Gives its id unless it was cancelled.
    fn finish_first(&mut self) -> Option<String> {
        self.waiting.pop_front().filter(|waiting| !waiting.cancelled).map(|waiting| waiting.id)
    }

    fn answered(&mut self, response: &Response) -> io::Result<()> {
        if let Some(id) = self.finish_first() {
            match response {
                Response::Failure(Failure { kind: FailureKind::UnknownCommand, message }) => {
                    self.error(Some(&id), WRONG_PARAMETERS, message, None)?;
                }
                Response::Failure(failure) => self.result(&id, |result| {
                    content(result, &failure.message);
                    result.name("isError");
                    result.raw("true");
                })?,
                Response::Answer(answer) => self.result(&id, |result| {
                    content(result, answer.as_str());
                    result.name("structuredContent");
                    result.raw(answer.as_str());
                    result.name("isError");
                    result.raw("false");
                })?,
            }
        }
        self.start_next()
    }

    fn listed(&mut self, tools: Result<Vec<Tool>, Failure>) -> io::Result<()> {
        let id = self.finish_first();
        match tools {
            Ok(tools) => {
                self.tools = Some(tools);
                id.map_or(Ok(()), |id| self.list(&id))?;
            }
            Err(failure) => id.map_or(Ok(()), |id| self.error(Some(&id), INTERNAL, &failure.message, None))?,
        }
        self.start_next()
    }

    fn list(&mut self, id: &str) -> io::Result<()> {
        let tools = self.tools.clone().unwrap_or_default();
        self.result(id, |result| {
            result.name("tools");
            result.list();
            for tool in &tools {
                result.object();
                result.name("name");
                result.text(&tool.name);
                result.name("description");
                result.text(&tool.about);
                result.name("inputSchema");
                result.raw(tool.arguments.as_str());
                result.name("outputSchema");
                result.raw(tool.answer.as_str());
                result.name("annotations");
                result.object();
                for (hint, holds) in [("readOnlyHint", !tool.changes), ("openWorldHint", false)] {
                    result.name(hint);
                    result.raw(if holds { "true" } else { "false" });
                }
                result.end();
                result.end();
            }
            result.end();
            may_be_kept(result);
        })
    }

    fn result(&mut self, id: &str, fields: impl FnOnce(&mut JsonWriter)) -> io::Result<()> {
        let mut message = JsonWriter::one_line();
        message.object();
        message.name("jsonrpc");
        message.text("2.0");
        message.name("id");
        message.raw(id);
        message.name("result");
        message.object();
        message.name("resultType");
        message.text("complete");
        fields(&mut message);
        message.name("_meta");
        message.object();
        message.name("io.modelcontextprotocol/serverInfo");
        server_info(&mut message);
        message.end();
        message.end();
        message.end();
        self.send(&message.finish())
    }

    fn error(&mut self, id: Option<&str>, code: i32, text: &str, data: Option<&str>) -> io::Result<()> {
        let mut message = JsonWriter::one_line();
        message.object();
        message.name("jsonrpc");
        message.text("2.0");
        // Left out when the request couldn't be read.
        if let Some(id) = id {
            message.name("id");
            message.raw(id);
        }
        message.name("error");
        message.object();
        message.name("code");
        message.raw(&code.to_string());
        message.name("message");
        message.text(text);
        if let Some(data) = data {
            message.name("data");
            message.raw(data);
        }
        message.end();
        message.end();
        self.send(&message.finish())
    }

    fn send(&mut self, line: &str) -> io::Result<()> {
        writeln!(self.output, "{line}")?;
        self.output.flush()
    }
}

fn server_info(writer: &mut JsonWriter) {
    writer.object();
    writer.name("name");
    writer.text("kotor-remaster");
    writer.name("version");
    writer.text(env!("CARGO_PKG_VERSION"));
    writer.end();
}

fn capabilities(writer: &mut JsonWriter) {
    writer.name("capabilities");
    writer.object();
    writer.name("tools");
    writer.object();
    writer.end();
    writer.end();
    writer.name("instructions");
    writer.text(INSTRUCTIONS);
}

/// The commands stay the same for as long as the engine's program does.
fn may_be_kept(writer: &mut JsonWriter) {
    writer.name("ttlMs");
    writer.raw("300000");
    writer.name("cacheScope");
    writer.text("private");
}

fn content(writer: &mut JsonWriter, text: &str) {
    writer.name("content");
    writer.list();
    writer.object();
    writer.name("type");
    writer.text("text");
    writer.name("text");
    writer.text(text);
    writer.end();
    writer.end();
}
