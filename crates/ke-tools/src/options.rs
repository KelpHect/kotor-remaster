/// What the command line asks for.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub task: Task,
    pub which: Which,
    /// How long a call may take, in seconds.
    pub time_limit: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Task {
    Help,
    Version,
    Call {
        command: String,
        arguments: Vec<String>,
    },
    Mcp,
    /// Be the engine that `--engine test` starts, or one that others connect to with this label.
    TestEngine {
        label: Option<String>,
    },
}

/// The engine to give commands to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Which {
    /// The one that lies beside this program, without a window.
    Beside,
    /// Another program.
    Program(String),
    /// A small engine inside this program, for trying the tools out.
    Test,
    /// The one that was started with `--tools` and this label.
    Running(String),
}

/// The label of a pipe when none is given. The engine has the same.
const LABEL: &str = "engine";

pub const USAGE: &str = "\
usage: ke [options] describe [NAME]
       ke [options] COMMAND [ARGUMENT ...]
       ke [options] mcp

Gives a command to the engine and prints its answer as JSON. `describe` lists what there is, and describes a command, a
target or a type. An argument is `name=value`, or the value alone when it comes in its place. All of them can also be
one JSON object, or `-` to read it from standard input. `mcp` serves the same commands to an agent over standard input
and output.

  --running          ask the engine that runs with --tools; with --running=LABEL the one with --tools=LABEL
  --engine PROGRAM   start this engine and not the one beside ke; `test` is a small one for trying the tools out
  --time-limit S     how long a call may take in seconds, 30 if not given

Returns 0 when the command was done, 1 when it was refused, 2 when the call is wrong, 3 without an engine, 4 when it took
too long, and 5 when the engine crashed. The reason goes to standard error.";

impl Options {
    /// Reads the arguments that follow the program's name.
    pub fn parse(arguments: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut options = Self { task: Task::Help, which: Which::Beside, time_limit: 30.0 };
        let mut arguments = arguments.into_iter();
        while let Some(argument) = arguments.next() {
            let mut value = || arguments.next().ok_or_else(|| format!("{argument} needs a value"));
            match argument.as_str() {
                "--engine" => {
                    options.which = match value()? {
                        program if program == "test" => Which::Test,
                        program => Which::Program(program),
                    };
                }
                "--running" => options.which = Which::Running(LABEL.to_owned()),
                "--time-limit" => {
                    let seconds = value()?;
                    let limit = seconds.parse().ok().filter(|seconds| (0.0..=86_400.0).contains(seconds));
                    options.time_limit =
                        limit.ok_or_else(|| format!("--time-limit {seconds}: not a number of seconds"))?;
                }
                "--help" | "-h" => return Ok(Self { task: Task::Help, ..options }),
                "--version" | "-V" => return Ok(Self { task: Task::Version, ..options }),
                "mcp" => options.task = Task::Mcp,
                "test-engine" => options.task = Task::TestEngine { label: arguments.next() },
                option if option.starts_with('-') => match option.strip_prefix("--running=") {
                    Some(label) => options.which = Which::Running(label.to_owned()),
                    None => return Err(format!("unknown option {option}")),
                },
                _ => {
                    options.task = Task::Call { command: argument, arguments: arguments.collect() };
                    return Ok(options);
                }
            }
        }
        Ok(options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Options, String> {
        Options::parse(line.split_whitespace().map(str::to_owned))
    }

    #[test]
    fn options_come_before_the_command_and_arguments_after_it() {
        let arguments = ["--x=1", "limit=5"].map(str::to_owned).to_vec();
        let task = Task::Call { command: "read".to_owned(), arguments };
        let expected = Options { task, which: Which::Test, time_limit: 2.5 };
        assert_eq!(parse("--engine test --time-limit 2.5 read --x=1 limit=5"), Ok(expected));
        assert_eq!(
            parse("--engine a.exe mcp").map(|options| (options.task, options.which)),
            Ok((Task::Mcp, Which::Program("a.exe".to_owned())))
        );
        assert_eq!(parse("").map(|options| options.task), Ok(Task::Help));
        let which = |line| parse(line).map(|options| options.which);
        assert_eq!(which("--running describe"), Ok(Which::Running("engine".to_owned())));
        assert_eq!(which("--running=two describe"), Ok(Which::Running("two".to_owned())));
    }

    #[test]
    fn mistakes_are_named() {
        assert_eq!(parse("--engine"), Err("--engine needs a value".to_owned()));
        assert_eq!(parse("--time-limit soon x"), Err("--time-limit soon: not a number of seconds".to_owned()));
        assert_eq!(parse("--time-limit -1 x"), Err("--time-limit -1: not a number of seconds".to_owned()));
        assert_eq!(parse("--limit 5"), Err("unknown option --limit".to_owned()));
    }
}
