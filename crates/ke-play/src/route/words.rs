use std::str::FromStr;

/// The words of a line behind its verb. Each part of a step takes its own, and what is left at the end is a mistake.
pub(super) struct Words<'a> {
    plain: Vec<&'a str>,
    /// Words of the form `name=value`.
    options: Vec<(&'a str, &'a str)>,
}

impl<'a> Words<'a> {
    pub(super) fn new(words: impl Iterator<Item = &'a str>) -> Self {
        let mut this = Self { plain: Vec::new(), options: Vec::new() };
        for word in words {
            // `expect global X = 1` and `hint a:1=2` have such a sign too, but no name directly before it.
            match word.split_once('=') {
                Some((name, value))
                    if !name.is_empty() && !value.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase()) =>
                {
                    this.options.push((name, value));
                }
                _ => this.plain.push(word),
            }
        }
        this
    }

    /// Takes the next word.
    pub(super) fn next(&mut self) -> Option<&'a str> {
        (!self.plain.is_empty()).then(|| self.plain.remove(0))
    }

    /// Takes the next word, which has to be there and to make sense.
    pub(super) fn need<T: FromStr>(&mut self, what: &str) -> Result<T, String> {
        let word = self.next().ok_or_else(|| format!("{what} is missing"))?;
        word.parse().map_err(|_| format!("`{word}` is not {what}"))
    }

    /// Takes a word wherever it stands, and says whether it was there.
    pub(super) fn flag(&mut self, word: &str) -> bool {
        let before = self.plain.len();
        self.plain.retain(|other| *other != word);
        self.plain.len() < before
    }

    /// Takes all words that are left.
    pub(super) fn rest(&mut self) -> Vec<&'a str> {
        std::mem::take(&mut self.plain)
    }

    /// Takes the value of an option.
    pub(super) fn option<T: FromStr>(&mut self, name: &str) -> Result<Option<T>, String> {
        let Some(at) = self.options.iter().position(|(other, _)| *other == name) else { return Ok(None) };
        let (_, value) = self.options.remove(at);
        value.parse().map(Some).map_err(|_| format!("`{name}={value}` makes no sense"))
    }

    /// Checks that every word was used.
    pub(super) fn finish(self) -> Result<(), String> {
        let options = self.options.iter().map(|(name, value)| format!("{name}={value}"));
        let left: Vec<String> = self.plain.iter().map(|word| (*word).to_owned()).chain(options).collect();
        if left.is_empty() { Ok(()) } else { Err(format!("nobody understands `{}`", left.join(" "))) }
    }
}
