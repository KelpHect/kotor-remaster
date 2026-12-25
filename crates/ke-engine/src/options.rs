use std::num::NonZeroU32;
use std::str::FromStr;

/// What the command line asks for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Only tell what the options are.
    pub help: bool,
    /// End the program after this many frames.
    pub frames: Option<u32>,
    /// Draw no more than this many frames in a second.
    pub cap: Option<NonZeroU32>,
    /// Cover the whole display from the start.
    pub full_screen: bool,
    /// Never show the window.
    pub hidden: bool,
    /// Draw on the processor instead of the graphics card, for tests.
    pub software: bool,
    /// Check every graphics call and shader, and fail when one was wrong.
    pub validate: bool,
    /// Fail in the last frame, or in the first when there is no last one, to see what happens then.
    pub fail: Option<Fault>,
    /// Run without a window and only take commands: from standard input, or from those who ask for the label of `tools`.
    pub serve: bool,
    /// Take commands from other programs of the same user, who ask for this label.
    pub tools: Option<String>,
}

/// A failure to provoke.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The graphics device is lost.
    Device,
    /// The program finds a fault in itself.
    Panic,
}

pub const USAGE: &str = "\
usage: ke-engine [options]

  --full-screen  cover the whole display; Alt+Enter switches at any time
  --cap N        draw no more than N frames in a second

For tools:
  --tools        let the program ke of the same Windows user give commands: `ke --running describe`
  --tools=LABEL  the same under another name than engine, when several engines run
  --serve        run without a window. The program ke starts the engine so by itself. With --tools it runs until
                 `ke --running quit`, and keeps an open game between calls

For tests and measurements:
  --frames N     end after N frames
  --hidden       never show the window
  --software     draw on the processor; needs the files of a development build
  --validate     check every graphics call and shader, and fail when one was wrong; needs the same files
  --fail WHAT    lose the graphics device (device) or panic (panic) in the last frame";

impl Options {
    /// Whether somebody sits in front of the program who can read and close a message.
    pub fn is_attended(&self) -> bool {
        !self.hidden && !self.serve && self.frames.is_none()
    }

    /// Reads the arguments that follow the program's name.
    pub fn parse(arguments: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut options = Self::default();
        let mut arguments = arguments.into_iter();
        while let Some(argument) = arguments.next() {
            match argument.as_str() {
                "--help" => options.help = true,
                "--frames" => options.frames = Some(number(&argument, arguments.next())?),
                "--cap" => options.cap = Some(number(&argument, arguments.next())?),
                "--full-screen" => options.full_screen = true,
                "--hidden" => options.hidden = true,
                "--software" => options.software = true,
                "--validate" => options.validate = true,
                "--fail" => {
                    options.fail = match arguments.next().as_deref() {
                        Some("device") => Some(Fault::Device),
                        Some("panic") => Some(Fault::Panic),
                        _ => return Err("--fail needs device or panic".into()),
                    }
                }
                "--serve" => options.serve = true,
                "--tools" => options.tools = Some("engine".into()),
                other => match other.strip_prefix("--tools=") {
                    Some(label) => options.tools = Some(label.into()),
                    None => return Err(format!("unknown option {other}")),
                },
            }
        }
        Ok(options)
    }
}

/// Reads the number that follows an option.
fn number<T: FromStr>(option: &str, text: Option<String>) -> Result<T, String> {
    let text = text.ok_or_else(|| format!("{option} needs a number"))?;
    text.parse().map_err(|_| format!("{option} {text}: not a number that makes sense here"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Options, String> {
        Options::parse(line.split_whitespace().map(str::to_owned))
    }

    #[test]
    fn options_are_read_in_any_order() {
        let options = Options {
            frames: Some(30),
            cap: NonZeroU32::new(60),
            software: true,
            fail: Some(Fault::Panic),
            tools: Some("two".into()),
            ..Options::default()
        };
        assert_eq!(parse("--software --tools=two --frames 30 --cap 60 --fail panic"), Ok(options));
        assert_eq!(parse("--tools").map(|options| options.tools), Ok(Some("engine".into())));
        assert_eq!(parse(""), Ok(Options::default()));
    }

    #[test]
    fn mistakes_are_named() {
        assert_eq!(parse("--frames"), Err("--frames needs a number".into()));
        assert_eq!(parse("--frames many"), Err("--frames many: not a number that makes sense here".into()));
        assert_eq!(parse("--cap 0"), Err("--cap 0: not a number that makes sense here".into()));
        assert_eq!(parse("--fail"), Err("--fail needs device or panic".into()));
        assert_eq!(parse("--hiden"), Err("unknown option --hiden".into()));
    }
}
