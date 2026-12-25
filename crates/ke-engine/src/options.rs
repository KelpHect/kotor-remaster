/// What the command line asks for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// End the program after this many frames.
    pub frames: Option<u32>,
    /// Never show the window.
    pub hidden: bool,
    /// Draw on the processor instead of the graphics card, for tests.
    pub software: bool,
    /// Check every graphics call and shader, and fail when one was wrong.
    pub validate: bool,
}

pub const USAGE: &str = "\
usage: ke-engine [--frames N] [--hidden] [--software] [--validate]

  --frames N   end after N frames
  --hidden     never show the window
  --software   draw on the processor, for tests; needs the files of a development build
  --validate   check every graphics call and shader, and fail when one was wrong; needs the same files";

impl Options {
    /// Reads the arguments that follow the program's name.
    pub fn parse(arguments: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut options = Self::default();
        let mut arguments = arguments.into_iter();
        while let Some(argument) = arguments.next() {
            match argument.as_str() {
                "--frames" => {
                    let count = arguments.next().ok_or("--frames needs a number")?;
                    options.frames = Some(count.parse().map_err(|_| format!("--frames {count}: not a number"))?);
                }
                "--hidden" => options.hidden = true,
                "--software" => options.software = true,
                "--validate" => options.validate = true,
                other => return Err(format!("unknown option {other}")),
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
    fn options_are_read_in_any_order() {
        let options = Options { frames: Some(30), hidden: true, software: true, validate: false };
        assert_eq!(parse("--software --frames 30 --hidden"), Ok(options));
        assert_eq!(parse(""), Ok(Options::default()));
    }

    #[test]
    fn mistakes_are_named() {
        assert_eq!(parse("--frames"), Err("--frames needs a number".into()));
        assert_eq!(parse("--frames many"), Err("--frames many: not a number".into()));
        assert_eq!(parse("--hiden"), Err("unknown option --hiden".into()));
    }
}
