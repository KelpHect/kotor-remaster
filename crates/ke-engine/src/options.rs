use std::num::NonZeroU32;
use std::path::PathBuf;
use std::str::FromStr;

use ke_formats::Game;

use crate::program::Wanted;

/// What the command line asks for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Only tell what the options are.
    pub help: bool,
    /// What the program shall do.
    pub wanted: Wanted,
    /// Keep settings, saved games and logs in this folder.
    pub data: Option<PathBuf>,
    /// End the program after this many frames.
    pub frames: Option<u32>,
    /// Draw no more than this many frames in a second.
    pub cap: Option<NonZeroU32>,
    /// Cover the whole display from the start, or don't, whatever the settings say.
    pub full_screen: Option<bool>,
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
    /// Native code fails, such as a driver.
    Native,
}

pub const USAGE: &str = "\
usage: ke-engine [options]

  --game GAME    play this game when both are installed: k1 or k2
  --install DIR  the folder of an installed game; without it, it is looked for where Steam and GOG put it
  --skip-intro   go to the main menu at once
  --silent       play no sound
  --remaster     begin with the look of the Remaster, whatever the options of the game say
  --full-screen  cover the whole display; Alt+Enter switches at any time
  --window       don't cover the whole display
  --cap N        draw no more than N frames in a second
  --data DIR     keep settings, saved games and logs in this folder instead of %LOCALAPPDATA%\\kotor-remaster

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
  --fail WHAT    lose the graphics device (device), panic (panic) or fail in native code (native) in the last frame";

impl Options {
    /// Reads the arguments that follow the program's name.
    pub fn parse(arguments: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut options = Self::default();
        let mut arguments = arguments.into_iter();
        while let Some(argument) = arguments.next() {
            let mut value = || arguments.next().ok_or_else(|| format!("{argument} needs a value"));
            match argument.as_str() {
                "--help" => options.help = true,
                "--game" => {
                    options.wanted.game = match value()?.as_str() {
                        "k1" => Some(Game::K1),
                        "k2" => Some(Game::K2),
                        _ => return Err("--game needs k1 or k2".into()),
                    }
                }
                "--install" => options.wanted.installs.push(value()?.into()),
                "--skip-intro" => options.wanted.skips_intro = true,
                "--silent" => options.wanted.is_silent = true,
                "--remaster" => options.wanted.is_remaster = true,
                "--data" => options.data = Some(value()?.into()),
                "--frames" => options.frames = Some(number(&argument, &value()?)?),
                "--cap" => options.cap = Some(number(&argument, &value()?)?),
                "--full-screen" => options.full_screen = Some(true),
                "--window" => options.full_screen = Some(false),
                "--hidden" => options.hidden = true,
                "--software" => options.software = true,
                "--validate" => options.validate = true,
                "--fail" => {
                    options.fail = match value()?.as_str() {
                        "device" => Some(Fault::Device),
                        "panic" => Some(Fault::Panic),
                        "native" => Some(Fault::Native),
                        _ => return Err("--fail needs device, panic or native".into()),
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
        options.wanted.is_attended = !options.hidden && !options.serve && options.frames.is_none();
        Ok(options)
    }
}

/// Reads the number that follows an option.
fn number<T: FromStr>(option: &str, text: &str) -> Result<T, String> {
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
        let installs = vec!["a".into(), "b".into()];
        let wanted = Wanted { installs, game: Some(Game::K2), is_remaster: true, ..Wanted::default() };
        let options = Options {
            wanted,
            frames: Some(30),
            cap: NonZeroU32::new(60),
            software: true,
            full_screen: Some(false),
            fail: Some(Fault::Panic),
            tools: Some("two".into()),
            ..Options::default()
        };
        let line = "--software --tools=two --install a --frames 30 --game k2 --cap 60 --fail panic --install b --window --remaster";
        assert_eq!(parse(line), Ok(options));
        assert_eq!(parse("--tools").map(|options| options.tools), Ok(Some("engine".into())));
    }

    #[test]
    fn nobody_reads_the_messages_of_a_test() {
        let is_attended = |line| parse(line).map(|options| options.wanted.is_attended);
        assert_eq!(is_attended("--skip-intro"), Ok(true));
        for line in ["--hidden", "--serve", "--frames 1"] {
            assert_eq!(is_attended(line), Ok(false), "{line}");
        }
    }

    #[test]
    fn mistakes_are_named() {
        assert_eq!(parse("--frames"), Err("--frames needs a value".into()));
        assert_eq!(parse("--frames many"), Err("--frames many: not a number that makes sense here".into()));
        assert_eq!(parse("--cap 0"), Err("--cap 0: not a number that makes sense here".into()));
        assert_eq!(parse("--fail badly"), Err("--fail needs device, panic or native".into()));
        assert_eq!(parse("--game k3"), Err("--game needs k1 or k2".into()));
        assert_eq!(parse("--hiden"), Err("unknown option --hiden".into()));
    }
}
