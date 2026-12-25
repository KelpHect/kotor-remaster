use std::io::{self, BufRead, BufReader, Read as _, Write};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;
use std::{process, thread};

use ke_platform::PipeListener;
use ke_reflect::Deadline;
use ke_reflect::json::AnyJson;

use crate::{Failure, FailureKind, Request, Response, Tools};

/// The longest call that is read. More is a mistake or an attack.
const LONGEST_LINE: u64 = 64 << 20;

/// How long a program may take to end by itself when nobody can call it any more.
const LAST_MOMENT: Duration = Duration::from_secs(2);

/// Takes calls from outside and keeps them until the engine has time for them.
///
/// The engine answers one after the other, between two steps. So a command never sees the world half way through a step.
pub struct Server {
    calls: Receiver<Waiting>,
}

/// A call that waits for its answer.
struct Waiting {
    request: Request,
    answer: Sender<Response>,
}

impl Server {
    /// Takes calls from the program that started this one, through standard input and output.
    ///
    /// Nothing else may write to standard output from now on. When the other program ends, [`answer_next`](Self::answer_next)
    /// says so. If this program doesn't end soon after that, because it hangs in a command, it is ended here: nobody else
    /// knows of it any more.
    ///
    /// # Errors
    ///
    /// Fails when the system refuses a thread.
    pub fn on_standard_streams() -> io::Result<Self> {
        let (sender, calls) = mpsc::channel();
        let (read, lines) = mpsc::channel();
        // Reads on while a command runs, because the end of the input has to be noticed then, too.
        thread::Builder::new().name("tools input".into()).spawn(move || {
            for line in Lines(BufReader::new(io::stdin())) {
                if read.send(line).is_err() {
                    break;
                }
            }
            drop(read);
            thread::sleep(LAST_MOMENT);
            process::exit(1);
        })?;
        thread::Builder::new().name("tools".into()).spawn(move || serve(lines.into_iter(), io::stdout(), &sender))?;
        Ok(Self { calls })
    }

    /// Takes calls from other programs of the same Windows user, through a pipe that nobody else can open.
    ///
    /// `label` is what `ke --running=label` asks for. Several programs can be connected at once.
    ///
    /// # Errors
    ///
    /// Fails when another program has a pipe with this label, or when the system refuses a thread.
    pub fn on_pipe(label: &str) -> io::Result<Self> {
        let mut listener = PipeListener::open(label).map_err(io::Error::other)?;
        let (sender, calls) = mpsc::channel();
        thread::Builder::new().name("tools".into()).spawn(move || {
            while let Ok(pipe) = listener.accept() {
                let Ok(output) = pipe.try_clone() else { return };
                let calls = sender.clone();
                let serve = move || serve(Lines(BufReader::new(pipe)), output, &calls);
                if thread::Builder::new().name("tools connection".into()).spawn(serve).is_err() {
                    return;
                }
            }
        })?;
        Ok(Self { calls })
    }

    /// Answers the calls that have arrived. The engine does this between two steps.
    pub fn answer_waiting<H: 'static>(&self, tools: &mut Tools<H>, engine: &mut H) {
        while let Ok(waiting) = self.calls.try_recv() {
            waiting.answer(tools, engine);
        }
    }

    /// Waits for a call and answers it. Gives `false` when nobody is left who could call.
    pub fn answer_next<H: 'static>(&self, tools: &mut Tools<H>, engine: &mut H, longest_wait: Duration) -> bool {
        match self.calls.recv_timeout(longest_wait) {
            Ok(waiting) => waiting.answer(tools, engine),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return false,
        }
        true
    }
}

impl Waiting {
    fn answer<H: 'static>(self, tools: &mut Tools<H>, engine: &mut H) {
        let Request { command, arguments, time_limit } = self.request;
        let deadline = Deadline::after_seconds(time_limit);
        let response = match tools.call(engine, &command, &arguments.parse(), deadline) {
            Ok(answer) => Response::Answer(AnyJson::new(answer.to_string()).expect("a value is written as JSON")),
            Err(failure) => Response::Failure(failure),
        };
        // The caller may have gone. The command has run all the same.
        let _ = self.answer.send(response);
    }
}

/// The lines of a connection, until it ends.
struct Lines<R>(R);

impl<R: BufRead> Iterator for Lines<R> {
    type Item = String;

    fn next(&mut self) -> Option<String> {
        let mut line = String::new();
        let length = self.0.by_ref().take(LONGEST_LINE).read_line(&mut line).ok()?;
        (length > 0).then_some(line)
    }
}

/// Passes the calls of one connection on, one after the other.
fn serve(lines: impl Iterator<Item = String>, mut output: impl Write, calls: &Sender<Waiting>) {
    for line in lines.filter(|line| !line.trim().is_empty()) {
        let response = match Request::from_line(&line) {
            Ok(request) => {
                let (answer, answered) = mpsc::channel();
                if calls.send(Waiting { request, answer }).is_err() {
                    return;
                }
                let Ok(response) = answered.recv() else { return };
                response
            }
            Err(error) => Response::Failure(Failure::new(FailureKind::WrongArguments, format!("not a call: {error}"))),
        };
        if writeln!(output, "{}", response.to_line()).and_then(|()| output.flush()).is_err() {
            return;
        }
    }
}
