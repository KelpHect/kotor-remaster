use std::borrow::Cow;

use super::{JsonError, Problem};

/// How deep lists and objects may lie inside each other.
const MAX_DEPTH: u32 = 100;

/// A part of a JSON text and the line it starts on.
#[derive(Clone, Debug, PartialEq)]
pub struct Json<'a> {
    /// The line, starting with 1.
    pub line: u32,
    /// What stands there.
    pub value: JsonValue<'a>,
}

/// What a JSON text can hold.
#[derive(Clone, Debug, PartialEq)]
pub enum JsonValue<'a> {
    /// `null`
    Null,
    /// `true` or `false`
    Bool(bool),
    /// A number as it is written, because rounding depends on the type that reads it.
    Number(&'a str),
    /// A text.
    Text(Cow<'a, str>),
    /// Values in square brackets.
    List(Vec<Json<'a>>),
    /// Named values in curly brackets, in the order of the text. No name appears twice.
    Object(Vec<(Cow<'a, str>, Json<'a>)>),
}

impl<'a> Json<'a> {
    /// Reads a text that holds one value.
    ///
    /// # Errors
    ///
    /// Fails when it isn't valid JSON, or when an object has the same name twice.
    pub fn parse(text: &'a str) -> Result<Self, JsonError> {
        // Some Windows programs start a UTF-8 file with this mark.
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut parser = Parser { text, offset: 0, line: 1, depth: 0 };
        let value = parser.value()?;
        if parser.peek().is_some() { Err(parser.expected("the end of the text").into()) } else { Ok(value) }
    }

    /// The value with this name in an object.
    pub fn get(&self, name: &str) -> Option<&Self> {
        let JsonValue::Object(members) = &self.value else { return None };
        members.iter().find(|(member, _)| member == name).map(|(_, value)| value)
    }

    /// The names and values of an object. Anything else has none.
    pub fn members(&self) -> &[(Cow<'a, str>, Self)] {
        if let JsonValue::Object(members) = &self.value { members } else { &[] }
    }

    /// The items of a list. Anything else has none.
    pub fn items(&self) -> &[Self] {
        if let JsonValue::List(items) = &self.value { items } else { &[] }
    }

    /// The text, when it is one.
    pub fn as_text(&self) -> Option<&str> {
        if let JsonValue::Text(text) = &self.value { Some(text) } else { None }
    }
}

struct Parser<'a> {
    text: &'a str,
    offset: usize,
    line: u32,
    depth: u32,
}

impl<'a> Parser<'a> {
    fn value(&mut self) -> Result<Json<'a>, Problem> {
        let next = self.peek();
        let line = self.line;
        let value = match next {
            Some(b'{') => self.nested(Self::object)?,
            Some(b'[') => self.nested(Self::list)?,
            Some(b'"') => JsonValue::Text(self.string()?),
            Some(b'-' | b'0'..=b'9') => JsonValue::Number(self.number()?),
            Some(b't') => self.word("true", JsonValue::Bool(true))?,
            Some(b'f') => self.word("false", JsonValue::Bool(false))?,
            Some(b'n') => self.word("null", JsonValue::Null)?,
            _ => return Err(self.expected("a value")),
        };
        Ok(Json { line, value })
    }

    fn nested(&mut self, read: fn(&mut Self) -> Result<JsonValue<'a>, Problem>) -> Result<JsonValue<'a>, Problem> {
        if self.depth == MAX_DEPTH {
            return Err(self.problem(format!("values lie more than {MAX_DEPTH} levels deep")));
        }
        self.depth += 1;
        self.offset += 1;
        let value = read(self)?;
        self.depth -= 1;
        Ok(value)
    }

    fn list(&mut self) -> Result<JsonValue<'a>, Problem> {
        let mut items = Vec::new();
        if self.eat(b']') {
            return Ok(JsonValue::List(items));
        }
        loop {
            items.push(self.value()?);
            if self.eat(b']') {
                return Ok(JsonValue::List(items));
            }
            if !self.eat(b',') {
                return Err(self.expected("`,` or `]`"));
            }
        }
    }

    fn object(&mut self) -> Result<JsonValue<'a>, Problem> {
        let mut members: Vec<(Cow<'a, str>, Json<'a>)> = Vec::new();
        if self.eat(b'}') {
            return Ok(JsonValue::Object(members));
        }
        loop {
            if self.peek() != Some(b'"') {
                return Err(self.expected("a name in quotes"));
            }
            let name = self.string()?;
            if !self.eat(b':') {
                return Err(self.expected("`:`"));
            }
            members.push((name, self.value()?));
            if self.eat(b'}') {
                return self.without_duplicates(members);
            }
            if !self.eat(b',') {
                return Err(self.expected("`,` or `}`"));
            }
        }
    }

    fn without_duplicates(&self, members: Vec<(Cow<'a, str>, Json<'a>)>) -> Result<JsonValue<'a>, Problem> {
        let mut names: Vec<(&str, u32)> = members.iter().map(|(name, value)| (&**name, value.line)).collect();
        names.sort_unstable();
        match names.windows(2).find(|pair| pair[0].0 == pair[1].0) {
            Some(&[_, (name, line)]) => {
                Err(Problem { line, ..self.problem(format!("the name `{name}` appears twice")) })
            }
            _ => Ok(JsonValue::Object(members)),
        }
    }

    fn word(&mut self, word: &str, value: JsonValue<'a>) -> Result<JsonValue<'a>, Problem> {
        if !self.rest().starts_with(word) {
            return Err(self.expected("a value"));
        }
        self.offset += word.len();
        Ok(value)
    }

    fn number(&mut self) -> Result<&'a str, Problem> {
        let rest = self.rest();
        let length = rest.find(|c: char| !matches!(c, '0'..='9' | '+' | '-' | '.' | 'e' | 'E')).unwrap_or(rest.len());
        let number = &rest[..length];
        if !is_number(number) {
            return Err(self.problem(format!("`{number}` isn't a number")));
        }
        self.offset += length;
        Ok(number)
    }

    fn string(&mut self) -> Result<Cow<'a, str>, Problem> {
        self.offset += 1;
        let mut text = Cow::Borrowed("");
        loop {
            let rest = self.rest();
            let Some(length) = rest.find(|c: char| matches!(c, '"' | '\\') || c < ' ') else {
                return Err(self.expected("`\"` at the end of the text"));
            };
            if text.is_empty() {
                text = Cow::Borrowed(&rest[..length]);
            } else {
                text.to_mut().push_str(&rest[..length]);
            }
            self.offset += length + 1;
            match rest.as_bytes()[length] {
                b'"' => return Ok(text),
                b'\\' => text.to_mut().push(self.escape()?),
                _ => {
                    return Err(
                        self.problem("write a line break or another control character in a text as `\\n` or `\\u000a`")
                    );
                }
            }
        }
    }

    /// The character for what stands after a backslash.
    fn escape(&mut self) -> Result<char, Problem> {
        let Some(code) = self.rest().bytes().next() else { return Err(self.expected("an escape")) };
        self.offset += 1;
        Ok(match code {
            b'"' | b'\\' | b'/' => char::from(code),
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let first = self.hex()?;
                let mut units = [first, 0];
                let pair = matches!(first, 0xd800..0xdc00) && self.rest().starts_with("\\u");
                if pair {
                    self.offset += 2;
                    units[1] = self.hex()?;
                }
                let units = if pair { &units[..] } else { &units[..1] };
                match char::decode_utf16(units.iter().copied()).next() {
                    Some(Ok(character)) => character,
                    _ => return Err(self.problem("half of a character: `\\ud800` to `\\udfff` only work in pairs")),
                }
            }
            _ => {
                self.offset -= 1;
                return Err(self.expected("one of `\" \\ / b f n r t u` after a backslash"));
            }
        })
    }

    fn hex(&mut self) -> Result<u16, Problem> {
        let digits = self.rest().get(..4).filter(|digits| digits.bytes().all(|digit| digit.is_ascii_hexdigit()));
        let code = digits.and_then(|digits| u16::from_str_radix(digits, 16).ok());
        let code = code.ok_or_else(|| self.expected("four hexadecimal digits"))?;
        self.offset += 4;
        Ok(code)
    }

    fn rest(&self) -> &'a str {
        &self.text[self.offset..]
    }

    /// Skips white space and gives the byte after it.
    fn peek(&mut self) -> Option<u8> {
        for byte in self.rest().bytes() {
            match byte {
                b'\n' => self.line += 1,
                b' ' | b'\t' | b'\r' => {}
                _ => return Some(byte),
            }
            self.offset += 1;
        }
        None
    }

    fn eat(&mut self, byte: u8) -> bool {
        let found = self.peek() == Some(byte);
        self.offset += usize::from(found);
        found
    }

    fn problem(&self, text: impl Into<String>) -> Problem {
        Problem { line: self.line, path: String::new(), text: text.into() }
    }

    fn expected(&self, what: &str) -> Problem {
        match self.rest().chars().next() {
            Some(found) => self.problem(format!("{what} expected, `{found}` found")),
            None => self.problem(format!("{what} expected, but the text ends")),
        }
    }
}

/// Whether a text is a number by the rules of JSON.
pub(super) fn is_number(text: &str) -> bool {
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let text = text.strip_prefix('-').unwrap_or(text);
    let (number, exponent) =
        text.split_once(['e', 'E']).map_or((text, None), |(number, exponent)| (number, Some(exponent)));
    let (whole, fraction) = number.split_once('.').map_or((number, None), |(whole, fraction)| (whole, Some(fraction)));
    digits(whole)
        && (whole == "0" || !whole.starts_with('0'))
        && fraction.is_none_or(digits)
        && exponent.is_none_or(|exponent| digits(exponent.strip_prefix(['+', '-']).unwrap_or(exponent)))
}
