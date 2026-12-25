//! `ke`: gives commands to the engine from the command line, and serves them to agents.

mod mcp;
mod options;
mod test_engine;

use std::env;
use std::io::{self, IsTerminal as _, Read as _};
use std::process::ExitCode;

use ke_reflect::json::{AnyJson, Json, JsonWriter};
use ke_tools::{Engine, Failure, FailureKind, Request, Response};

use options::{Options, Task, USAGE, Which};

fn main() -> ExitCode {
    let arguments = env::args_os().skip(1).map(|argument| argument.to_string_lossy().into_owned());
    let options = match Options::parse(arguments) {
        Ok(options) => options,
        Err(mistake) => {
            eprintln!("{mistake}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let result = match &options.task {
        Task::Help => {
            println!("{USAGE}");
            Ok(())
        }
        Task::Version => {
            println!("ke {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Task::Call { command, arguments } => call(&options, command, arguments).map(|answer| print(&answer)),
        Task::Mcp => {
            let (which, time_limit) = (options.which.clone(), options.time_limit);
            mcp::serve(io::stdin(), io::stdout(), move || open(&which), time_limit)
                .map_err(|error| Failure::new(FailureKind::Refused, error.to_string()))
        }
        Task::TestEngine { label } => {
            test_engine::run(label.as_deref()).map_err(|error| Failure::new(FailureKind::NoEngine, error.to_string()))
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            if io::stderr().is_terminal() {
                eprintln!("{failure}");
            } else {
                eprintln!("{}", ke_reflect::json::to_line(&failure));
            }
            ExitCode::from(failure.kind.exit_code())
        }
    }
}

/// Starts or finds the engine that the options name.
fn open(which: &Which) -> Result<Engine, Failure> {
    let program = env::current_exe().map_err(|error| Failure::new(FailureKind::NoEngine, error.to_string()))?;
    match which {
        Which::Beside => Engine::start(program.with_file_name("ke-engine.exe").as_os_str(), &["--serve"]),
        Which::Program(program) => Engine::start(program.as_ref(), &["--serve"]),
        Which::Test => Engine::start(program.as_os_str(), &["test-engine"]),
        Which::Running(label) => Engine::connect(label),
    }
}

fn call(options: &Options, command: &str, words: &[String]) -> Result<AnyJson, Failure> {
    let wrong = |problem: String| Failure::new(FailureKind::WrongArguments, problem);
    let mut engine = open(&options.which)?;
    let arguments = match words {
        [word] if word == "-" => {
            let mut text = String::new();
            io::stdin().read_to_string(&mut text).map_err(|error| wrong(error.to_string()))?;
            text
        }
        [word] if word.starts_with('{') => word.clone(),
        words => arguments_of(&mut engine, options.time_limit, command, words)?,
    };
    let arguments = AnyJson::new(arguments).map_err(|error| wrong(error.to_string()))?;
    ask(&mut engine, &Request { command: command.to_owned(), arguments, time_limit: options.time_limit })
}

fn ask(engine: &mut Engine, request: &Request) -> Result<AnyJson, Failure> {
    match engine.call(request) {
        Response::Answer(answer) => Ok(answer),
        Response::Failure(failure) => Err(failure),
    }
}

/// Makes an object of words: `limit=5`, or a value alone, which goes to the next argument without one.
fn arguments_of(engine: &mut Engine, time_limit: f32, command: &str, words: &[String]) -> Result<String, Failure> {
    if words.is_empty() {
        return Ok("{}".to_owned());
    }
    // Whether `5` is a number or a text depends on the command.
    let about = ask(engine, &Request { command: "describe".to_owned(), arguments: named(command), time_limit })?;
    let about = about.parse();
    let known = ["Command", "arguments", "properties"].iter().try_fold(&about, |json, name| json.get(name));
    let known = known.map(Json::members).unwrap_or_default();
    let mut given: Vec<(&str, &str)> = Vec::new();
    let is_name = |text: &str| text.chars().all(|letter| letter.is_ascii_alphanumeric() || letter == '_');
    for word in words {
        let pair = word.split_once('=').filter(|(name, _)| is_name(name));
        let next = known.iter().map(|(name, _)| &**name).find(|name| given.iter().all(|(other, _)| other != name));
        given.push(match (pair, next) {
            (Some(pair), _) => pair,
            (None, Some(name)) => (name, word),
            (None, None) => {
                let text = format!("`{word}` is too much; `{command}` takes {} arguments", known.len());
                return Err(Failure::new(FailureKind::WrongArguments, text));
            }
        });
    }
    let mut writer = JsonWriter::one_line();
    writer.object();
    for (name, value) in given {
        writer.name(name);
        let is_text = known.iter().any(|(argument, schema)| argument == name && takes_text(schema));
        match Json::parse(value) {
            Ok(value) if !is_text => writer.json(&value),
            _ => writer.text(value),
        }
    }
    writer.end();
    Ok(writer.finish())
}

/// The arguments with which `describe` describes one thing.
fn named(name: &str) -> AnyJson {
    let mut writer = JsonWriter::one_line();
    writer.object();
    writer.name("name");
    writer.text(name);
    writer.end();
    AnyJson::new(writer.finish()).expect("the writer writes JSON")
}

/// Whether the JSON Schema of an argument asks for a text.
fn takes_text(schema: &Json<'_>) -> bool {
    let is_string = schema.get("type").and_then(Json::as_text) == Some("string");
    let choices = schema.get("anyOf").map(Json::items).unwrap_or_default();
    is_string || choices.iter().any(takes_text)
}

/// In lines for people, on one line for programs.
fn print(answer: &AnyJson) {
    if io::stdout().is_terminal() {
        let mut writer = JsonWriter::in_lines();
        writer.json(&answer.parse());
        println!("{}", writer.finish());
    } else {
        println!("{answer}");
    }
}
