use std::collections::VecDeque;
use std::ffi::OsStr;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::windows::process::CommandExt as _;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use ke_platform::connect_pipe;

use crate::tools::shorten;
use crate::{Failure, FailureKind, Request, Response};

/// How much longer than its time limit a call may take. A command that keeps to the limit still has to send its answer.
const GRACE: Duration = Duration::from_secs(2);

/// Lines of the engine's log that a failure quotes.
const LAST_MESSAGES: usize = 20;

/// Keeps Windows from opening a console window for the engine when `ke` itself has none.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// A connection to an engine.
pub struct Engine {
    /// Lines for the thread that writes each to the engine and waits for the line that comes back.
    calls: Option<Sender<String>>,
    answers: Receiver<io::Result<String>>,
    process: Option<Process>,
    /// After a call without an answer nobody knows what the next line would belong to.
    is_usable: bool,
}

/// An engine that this program has started, and stops again.
struct Process {
    child: Child,
    messages: Arc<Mutex<VecDeque<String>>>,
}

impl Engine {
    /// Starts an engine that takes calls through its standard input and output.
    ///
    /// # Errors
    ///
    /// Fails when the program can't be started.
    pub fn start(program: &OsStr, arguments: &[&str]) -> Result<Self, Failure> {
        let no_engine = |error| {
            let program = program.to_string_lossy();
            Failure::new(FailureKind::NoEngine, format!("the engine {program} can't be started: {error}"))
        };
        let mut child = Command::new(program)
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(no_engine)?;
        let (Some(input), Some(output), Some(log)) = (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            unreachable!("all three streams are pipes");
        };
        let messages = Arc::new(Mutex::new(VecDeque::new()));
        let kept = messages.clone();
        thread::spawn(move || {
            for line in BufReader::new(log).lines().map_while(Result::ok) {
                let mut kept = kept.lock().expect("no thread panics with the messages");
                kept.push_back(line);
                if kept.len() > LAST_MESSAGES {
                    kept.pop_front();
                }
            }
        });
        Ok(Self::over(input, output, Some(Process { child, messages })))
    }

    /// Connects to a running engine that was started with `--tools=label` by the same Windows user.
    ///
    /// # Errors
    ///
    /// Fails when there is none.
    pub fn connect(label: &str) -> Result<Self, Failure> {
        let no_engine = |error: io::Error| {
            let reason = if error.kind() == io::ErrorKind::NotFound {
                format!("no engine is running with --tools={label}")
            } else {
                format!("the running engine can't be reached: {error}")
            };
            Failure::new(FailureKind::NoEngine, reason)
        };
        let pipe = connect_pipe(label).map_err(no_engine)?;
        let input = pipe.try_clone().map_err(no_engine)?;
        Ok(Self::over(input, pipe, None))
    }

    fn over(
        mut input: impl Write + Send + 'static,
        output: impl Read + Send + 'static,
        process: Option<Process>,
    ) -> Self {
        let (calls, lines) = mpsc::channel::<String>();
        let (sender, answers) = mpsc::channel();
        thread::spawn(move || {
            let mut output = BufReader::new(output);
            for line in lines {
                let mut answer = String::new();
                let result = writeln!(input, "{line}").and_then(|()| input.flush());
                let result = result.and_then(|()| output.read_line(&mut answer)).map(|_| answer);
                if sender.send(result).is_err() {
                    return;
                }
            }
        });
        Self { calls: Some(calls), answers, process, is_usable: true }
    }

    /// Whether the engine still answers. After a crash or a call that took too long it doesn't.
    pub fn is_usable(&self) -> bool {
        self.is_usable
    }

    /// Gives a command and waits for its answer, not longer than the call allows and a moment more.
    pub fn call(&mut self, request: &Request) -> Response {
        let limit = Duration::from_secs_f32(request.time_limit);
        let sent = self.is_usable && self.calls.as_ref().is_some_and(|calls| calls.send(request.to_line()).is_ok());
        let answer = if sent { self.answers.recv_timeout(limit + GRACE) } else { Err(RecvTimeoutError::Disconnected) };
        let failure = match answer {
            Ok(Ok(line)) if !line.is_empty() => match Response::from_line(&line) {
                Ok(response) => return response,
                Err(_) => {
                    let line = shorten(line.trim_end(), 200);
                    let text =
                        format!("something else than an answer came from the engine's standard output: `{line}`");
                    Failure::new(FailureKind::Crashed, text)
                }
            },
            Err(RecvTimeoutError::Timeout) => self.after_silence(request.time_limit),
            Ok(_) | Err(RecvTimeoutError::Disconnected) => self.after_end(),
        };
        self.is_usable = false;
        Response::Failure(failure)
    }

    fn after_silence(&mut self, seconds: f32) -> Failure {
        let text = format!("no answer to the call within {seconds} s");
        Failure::new(
            FailureKind::TimeLimit,
            match &mut self.process {
                Some(process) => {
                    process.stop();
                    format!("{text}, so the engine was stopped{}", process.last_messages())
                }
                None => format!("{text}; the engine may still be busy with it"),
            },
        )
    }

    fn after_end(&mut self) -> Failure {
        let text = match &mut self.process {
            Some(process) => {
                let code = process
                    .wait(GRACE)
                    .map_or("without an exit code".to_owned(), |code| format!("with exit code {code}"));
                format!("the engine ended {code} before it answered{}", process.last_messages())
            }
            None => "the engine closed the connection before it answered".to_owned(),
        };
        Failure::new(FailureKind::Crashed, text)
    }
}

impl Process {
    /// Waits for the end of the engine and gives its exit code. Stops it when it takes too long.
    fn wait(&mut self, longest: Duration) -> Option<i32> {
        let start = Instant::now();
        while start.elapsed() < longest {
            if let Ok(Some(status)) = self.child.try_wait() {
                return status.code();
            }
            thread::sleep(Duration::from_millis(10));
        }
        self.stop();
        None
    }

    fn stop(&mut self) {
        // Fails when the engine has just ended by itself.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    fn last_messages(&self) -> String {
        let messages = self.messages.lock().expect("no thread panics with the messages");
        if messages.is_empty() {
            return String::new();
        }
        let lines: Vec<&str> = messages.iter().map(String::as_str).collect();
        format!(". Its last messages:\n{}", lines.join("\n"))
    }
}

impl Drop for Engine {
    /// An engine that was started here ends when its input does.
    fn drop(&mut self) {
        self.calls = None;
        if let Some(process) = &mut self.process {
            process.wait(if self.is_usable { GRACE } else { Duration::ZERO });
        }
    }
}
