use std::iter::Peekable;

use proc_macro::token_stream::IntoIter;
use proc_macro::{Delimiter, Group, Ident, Span, TokenStream, TokenTree};

pub type Result<T> = std::result::Result<T, Mistake>;

/// What is wrong with a definition, and where.
pub struct Mistake {
    span: Span,
    text: String,
}

impl Mistake {
    pub fn new(span: Span, text: impl Into<String>) -> Self {
        Self { span, text: text.into() }
    }

    /// Code that makes the compiler show the mistake at its place.
    pub fn into_tokens(self) -> TokenStream {
        at(self.span, format!("::core::compile_error! {{ {:?} }}", self.text).parse().expect("valid tokens"))
    }
}

/// The same tokens as if they were written at `span`.
pub fn at(span: Span, tokens: TokenStream) -> TokenStream {
    let place = |token| {
        let mut token = match token {
            TokenTree::Group(group) => Group::new(group.delimiter(), at(span, group.stream())).into(),
            token => token,
        };
        token.set_span(span);
        token
    };
    tokens.into_iter().map(place).collect()
}

/// A struct or an enum.
pub struct Item {
    pub name: Ident,
    pub docs: String,
    pub options: TypeOptions,
    pub body: Body,
}

pub enum Body {
    Struct(Fields),
    Enum(Vec<Variant>),
}

pub struct Variant {
    pub name: Ident,
    pub docs: String,
    pub since: u32,
    pub fields: Fields,
}

pub struct Fields {
    pub named: bool,
    pub list: Vec<Field>,
}

#[derive(Clone)]
pub struct Field {
    /// How code names the field: an identifier, or a number in a tuple.
    pub member: String,
    pub docs: String,
    pub options: FieldOptions,
    pub ty: TokenStream,
}

/// What `#[reflect(...)]` says about a type.
#[derive(Default)]
pub struct TypeOptions {
    pub name: Option<String>,
    pub version: Option<u32>,
    pub from: Option<TokenStream>,
    pub default: bool,
}

/// What `#[reflect(...)]` says about a field.
#[derive(Clone, Default)]
pub struct FieldOptions {
    pub unit: String,
    pub min: Option<TokenStream>,
    pub max: Option<TokenStream>,
    pub default: Option<DefaultValue>,
    pub rebuilt: bool,
    pub since: Option<u32>,
}

#[derive(Clone)]
pub enum DefaultValue {
    /// The default of the field's type.
    OfType,
    Expression(TokenStream),
}

/// Reads the definition a derive macro receives.
pub fn item(input: TokenStream) -> Result<Item> {
    let mut input = Cursor::new(input);
    let attributes = input.attributes()?;
    input.skip_visibility();
    let keyword = input.ident()?;
    let name = input.ident()?;
    if let Some(token) = input.tokens.next_if(|token| is_punct(token, '<')) {
        return Err(Mistake::new(token.span(), "a type with parameters can't derive `Reflect`"));
    }
    let options = TypeOptions::read(attributes.settings)?;
    let body = match (keyword.to_string().as_str(), input.tokens.next()) {
        ("struct", Some(TokenTree::Group(group))) => Body::Struct(fields(&group)?),
        ("struct", _) => Body::Struct(Fields { named: true, list: Vec::new() }),
        ("enum", Some(TokenTree::Group(group))) => Body::Enum(variants(&name, group.stream())?),
        _ => return Err(Mistake::new(keyword.span(), "only a struct or an enum can derive `Reflect`")),
    };
    if let Body::Struct(Fields { list, .. }) = &body
        && !list.is_empty()
        && list.iter().all(|field| field.options.rebuilt)
    {
        let text = "nothing of this type is stored; mark the fields that hold it `#[reflect(rebuilt)]` instead";
        return Err(Mistake::new(name.span(), text));
    }
    let item = Item { name, docs: attributes.docs, options, body };
    check_versions(&item)?;
    Ok(item)
}

/// A version after the first needs to say what became of the one before.
fn check_versions(item: &Item) -> Result<()> {
    let version = item.options.version.unwrap_or(1);
    let since: Vec<u32> = match &item.body {
        Body::Struct(fields) => fields.list.iter().filter_map(|field| field.options.since).collect(),
        Body::Enum(variants) => variants.iter().map(|variant| variant.since).collect(),
    };
    let newest = since.iter().copied().max().unwrap_or(1);
    if newest > version {
        let text = format!("something is new since version {newest}, but the type has version {version}");
        return Err(Mistake::new(item.name.span(), text));
    }
    if version > 1 && item.options.from.is_none() && newest == 1 {
        let text = format!(
            "version {version} needs a way to read older files: `from = OldType` for a type that converts into this \
             one, or `since = {version}` on what is new"
        );
        return Err(Mistake::new(item.name.span(), text));
    }
    if !since.is_sorted() && matches!(item.body, Body::Enum(_)) {
        return Err(Mistake::new(
            item.name.span(),
            "new variants go to the end, so that the numbers of the old ones stay",
        ));
    }
    Ok(())
}

fn variants(name: &Ident, body: TokenStream) -> Result<Vec<Variant>> {
    let mut input = Cursor::new(body);
    let mut variants = Vec::new();
    while input.tokens.peek().is_some() {
        let attributes = input.attributes()?;
        let name = input.ident()?;
        let fields = match input.tokens.next_if(|token| matches!(token, TokenTree::Group(_))) {
            Some(TokenTree::Group(group)) => fields(&group)?,
            _ => Fields { named: true, list: Vec::new() },
        };
        let mut since = 1;
        for setting in attributes.settings {
            match setting.key.to_string().as_str() {
                "since" => since = setting.number()?,
                _ => return Err(setting.unknown("a variant", "since")),
            }
        }
        // A value given to the variant, as in `Low = 1`, has no meaning here: files hold names and positions.
        while input.tokens.next_if(|token| !is_punct(token, ',')).is_some() {}
        input.tokens.next();
        variants.push(Variant { name, docs: attributes.docs, since, fields });
    }
    if variants.is_empty() {
        Err(Mistake::new(name.span(), "an enum without variants has no values"))
    } else {
        Ok(variants)
    }
}

fn fields(group: &Group) -> Result<Fields> {
    let named = group.delimiter() == Delimiter::Brace;
    let mut input = Cursor::new(group.stream());
    let mut list = Vec::new();
    while input.tokens.peek().is_some() {
        let attributes = input.attributes()?;
        input.skip_visibility();
        let member = if named {
            let name = input.ident()?.to_string();
            input.tokens.next_if(|token| is_punct(token, ':'));
            name
        } else {
            list.len().to_string()
        };
        let options = FieldOptions::read(attributes.settings)?;
        list.push(Field { member, docs: attributes.docs, options, ty: input.type_tokens() });
    }
    Ok(Fields { named, list })
}

impl TypeOptions {
    fn read(settings: Vec<Setting>) -> Result<Self> {
        let mut options = Self::default();
        for setting in settings {
            match setting.key.to_string().as_str() {
                "name" => options.name = Some(setting.text()?),
                "version" => options.version = Some(setting.number()?),
                "from" => options.from = Some(setting.value()?),
                "default" => {
                    setting.no_value()?;
                    options.default = true;
                }
                _ => return Err(setting.unknown("a type", "name, version, from and default")),
            }
        }
        Ok(options)
    }
}

impl FieldOptions {
    pub fn read(settings: Vec<Setting>) -> Result<Self> {
        let mut options = Self::default();
        let mut rebuilt = None;
        let several = settings.len() > 1;
        for setting in settings {
            match setting.key.to_string().as_str() {
                "unit" => options.unit = setting.text()?,
                "range" => (options.min, options.max) = setting.range()?,
                "default" => {
                    options.default = Some(match &setting.value {
                        Some(value) => DefaultValue::Expression(value.clone()),
                        None => DefaultValue::OfType,
                    });
                }
                "rebuilt" => {
                    setting.no_value()?;
                    rebuilt = Some(setting.key.span());
                }
                "since" => options.since = Some(setting.number()?),
                _ => return Err(setting.unknown("a field", "unit, range, default, since and rebuilt")),
            }
        }
        if let Some(span) = rebuilt {
            if several {
                return Err(Mistake::new(
                    span,
                    "a field that is rebuilt on loading isn't stored and has no other options",
                ));
            }
            options.rebuilt = true;
        }
        if options.since.is_some() && options.default.is_none() {
            options.default = Some(DefaultValue::OfType);
        }
        Ok(options)
    }
}

/// One `key` or `key = value` inside `#[reflect(...)]`.
pub struct Setting {
    key: Ident,
    value: Option<TokenStream>,
}

impl Setting {
    fn list(tokens: TokenStream) -> Result<Vec<Self>> {
        let mut input = Cursor::new(tokens);
        let mut list = Vec::new();
        while input.tokens.peek().is_some() {
            let key = input.ident()?;
            let has_value = input.tokens.next_if(|token| is_punct(token, '=')).is_some();
            let value: TokenStream =
                std::iter::from_fn(|| input.tokens.next_if(|token| !is_punct(token, ','))).collect();
            input.tokens.next();
            if has_value == value.is_empty() {
                return Err(Mistake::new(key.span(), format!("write `{key} = value` or `{key}`")));
            }
            list.push(Self { key, value: has_value.then_some(value) });
        }
        Ok(list)
    }

    fn unknown(&self, owner: &str, known: &str) -> Mistake {
        Mistake::new(self.key.span(), format!("`{}` isn't an option of {owner}; the options are {known}", self.key))
    }

    fn wrong(&self, expected: &str) -> Mistake {
        Mistake::new(self.key.span(), format!("`{}` needs {expected}", self.key))
    }

    fn no_value(&self) -> Result<()> {
        if self.value.is_some() {
            Err(Mistake::new(self.key.span(), format!("`{}` takes no value", self.key)))
        } else {
            Ok(())
        }
    }

    fn value(&self) -> Result<TokenStream> {
        self.value.clone().ok_or_else(|| self.wrong("a value"))
    }

    fn text(&self) -> Result<String> {
        unescape(&self.value()?.to_string()).ok_or_else(|| self.wrong("a text in quotes"))
    }

    fn number(&self) -> Result<u32> {
        self.value()?.to_string().parse().map_err(|_| self.wrong("a whole number"))
    }

    /// The two ends of `a..=b`, `a..` or `..=b`.
    fn range(&self) -> Result<(Option<TokenStream>, Option<TokenStream>)> {
        let tokens: Vec<TokenTree> = self.value()?.into_iter().collect();
        let dots = tokens.windows(2).position(|pair| pair.iter().all(|token| is_punct(token, '.')));
        let dots = dots.ok_or_else(|| self.wrong("a range such as 0..=100"))?;
        let part = |tokens: &[TokenTree]| (!tokens.is_empty()).then(|| tokens.iter().cloned().collect::<TokenStream>());
        let (min, max) = (part(&tokens[..dots]), &tokens[dots + 2..]);
        match max {
            [] if min.is_some() => Ok((min, None)),
            [equals, max @ ..] if is_punct(equals, '=') && !max.is_empty() => Ok((min, part(max))),
            _ => Err(self.wrong("a range that names its largest value, such as 0..=100")),
        }
    }
}

pub struct Attributes {
    pub docs: String,
    pub settings: Vec<Setting>,
}

/// Reads tokens one after the other.
#[derive(Clone)]
pub struct Cursor {
    pub tokens: Peekable<IntoIter>,
}

impl Cursor {
    pub fn new(tokens: TokenStream) -> Self {
        Self { tokens: tokens.into_iter().peekable() }
    }

    /// The tokens from here to where a later copy of this cursor stands.
    pub fn up_to(self, later: &Self) -> impl Iterator<Item = TokenTree> {
        let count = self.tokens.clone().count() - later.tokens.clone().count();
        self.tokens.take(count)
    }

    pub fn ident(&mut self) -> Result<Ident> {
        match self.tokens.next() {
            Some(TokenTree::Ident(ident)) => Ok(ident),
            Some(token) => Err(Mistake::new(token.span(), "a name was expected here")),
            None => Err(Mistake::new(Span::call_site(), "a name is missing")),
        }
    }

    pub fn attributes(&mut self) -> Result<Attributes> {
        let mut attributes = Attributes { docs: String::new(), settings: Vec::new() };
        while self.tokens.next_if(|token| is_punct(token, '#')).is_some() {
            let Some(TokenTree::Group(group)) = self.tokens.next() else { break };
            let mut input = Self::new(group.stream());
            let name = input.ident().map(|name| name.to_string()).unwrap_or_default();
            match (name.as_str(), input.tokens.next(), input.tokens.next()) {
                ("reflect", Some(TokenTree::Group(list)), None) => {
                    attributes.settings.append(&mut Setting::list(list.stream())?);
                }
                ("reflect", ..) => return Err(Mistake::new(group.span(), "write `#[reflect(option)]`")),
                ("doc", Some(_), Some(TokenTree::Literal(line))) => {
                    let line = unescape(&line.to_string()).unwrap_or_default();
                    attributes.docs.push_str(line.strip_prefix(' ').unwrap_or(&line).trim_end());
                    attributes.docs.push('\n');
                }
                _ => {}
            }
        }
        attributes.docs.truncate(attributes.docs.trim_end().len());
        Ok(attributes)
    }

    pub fn skip_visibility(&mut self) {
        // A visibility that a `macro_rules` macro passed on arrives as an invisible group, which can be empty.
        if self.tokens.next_if(|token| is_group(token, Delimiter::None)).is_some() {
            return;
        }
        if self.tokens.next_if(|token| matches!(token, TokenTree::Ident(word) if word.to_string() == "pub")).is_some() {
            self.tokens.next_if(|token| is_group(token, Delimiter::Parenthesis));
        }
    }

    /// The tokens of a type, up to the comma that ends its field.
    pub fn type_tokens(&mut self) -> TokenStream {
        let mut depth = 0;
        let mut arrow = false;
        let mut tokens = Vec::new();
        while let Some(token) = self.tokens.next_if(|token| depth > 0 || !is_punct(token, ',')) {
            if is_punct(&token, '<') {
                depth += 1;
            } else if is_punct(&token, '>') && !arrow {
                depth -= 1;
            }
            arrow = is_punct(&token, '-');
            tokens.push(token);
        }
        self.tokens.next();
        tokens.into_iter().collect()
    }
}

pub fn is_punct(token: &TokenTree, character: char) -> bool {
    matches!(token, TokenTree::Punct(punct) if punct.as_char() == character)
}

pub fn is_group(token: &TokenTree, delimiter: Delimiter) -> bool {
    matches!(token, TokenTree::Group(group) if group.delimiter() == delimiter)
}

/// The text that a string literal stands for.
fn unescape(literal: &str) -> Option<String> {
    if let Some(raw) = literal.strip_prefix('r') {
        let raw = raw.trim_matches('#');
        return raw.strip_prefix('"')?.strip_suffix('"').map(str::to_owned);
    }
    let mut characters = literal.strip_prefix('"')?.strip_suffix('"')?.chars();
    let mut text = String::new();
    while let Some(character) = characters.next() {
        if character != '\\' {
            text.push(character);
            continue;
        }
        let code = match characters.next()? {
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            '0' => '\0',
            'x' => char::from(u8::from_str_radix(&characters.by_ref().take(2).collect::<String>(), 16).ok()?),
            'u' => {
                let digits: String = characters.by_ref().skip(1).take_while(|digit| *digit != '}').collect();
                char::from_u32(u32::from_str_radix(&digits, 16).ok()?)?
            }
            '\n' => {
                characters = characters.as_str().trim_start().chars();
                continue;
            }
            same => same,
        };
        text.push(code);
    }
    Some(text)
}
