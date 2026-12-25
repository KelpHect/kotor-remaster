use std::fmt::Write as _;

use proc_macro::{Delimiter, Group, TokenStream, TokenTree};

use crate::parse::{Body, DefaultValue, Field, Fields, Item, at};

pub const TRAIT: &str = "::ke_reflect::Reflect";
const NONE: &str = "::core::option::Option::None";
const SOME: &str = "::core::option::Option::Some";
pub const RESULT: &str = "::core::result::Result";

/// The implementation of `Reflect` for a definition.
pub fn reflect(item: &Item) -> TokenStream {
    let mut code = Code::default();
    let name = code.hole(TokenStream::from(TokenTree::from(item.name.clone())));
    let version = item.options.version.unwrap_or(1);
    let previous = item.options.from.clone().map(|old| code.hole(old));
    let (kind, encode, decode, edit) = match &item.body {
        Body::Struct(fields) => structure(&mut code, item, fields),
        Body::Enum(_) => enumeration(&mut code, item),
    };
    let described_name = item.options.name.clone().unwrap_or_else(|| plain(&item.name.to_string()).to_owned());
    let docs = &item.docs;
    let described_previous =
        previous.as_ref().map_or(NONE.to_owned(), |old| format!("{SOME}(<{old} as {TRAIT}>::describe)"));
    let read_version =
        if version > 1 { "let version = input.version_of(<Self as ::ke_reflect::Reflect>::describe());" } else { "" };
    let read_previous = previous.map_or(String::new(), |old| {
        format!(
            "if version <= <{old} as {TRAIT}>::describe().version {{
                return <{old} as {TRAIT}>::decode(input).map(::core::convert::Into::into);
            }}"
        )
    });
    // A type that only wraps another is a number when that one is.
    let numbers = match &item.body {
        Body::Struct(Fields { named: false, list }) if list.len() == 1 && !list[0].options.rebuilt => {
            format!("const NUMBERS: bool = <{} as {TRAIT}>::NUMBERS;", code.hole(list[0].ty.clone()))
        }
        _ => String::new(),
    };
    let checks = code.checks.clone();
    code.fill(&format!(
        "{checks}

        #[automatically_derived]
        impl {TRAIT} for {name} {{
            {numbers}

            fn describe() -> &'static ::ke_reflect::Type {{
                const {{
                    &::ke_reflect::Type {{
                        name: {described_name:?},
                        docs: {docs:?},
                        version: {version},
                        previous: {described_previous},
                        kind: {kind},
                    }}
                }}
            }}

            fn encode(&self, out: &mut ::ke_reflect::Encoder) {{
                {encode}
            }}

            fn decode(input: &mut ::ke_reflect::Decoder<'_>) -> {RESULT}<Self, ::ke_reflect::DecodeError> {{
                {read_version}
                {read_previous}
                {decode}
            }}

            fn edit(
                &mut self,
                path: &[usize],
                edit: ::ke_reflect::Edit,
                input: &mut ::ke_reflect::Decoder<'_>,
            ) -> {RESULT}<(), ::ke_reflect::DecodeError> {{
                let [first, rest @ ..] = path else {{
                    if edit != ::ke_reflect::Edit::Replace {{
                        return {RESULT}::Err(input.no_part());
                    }}
                    *self = {TRAIT}::decode(input)?;
                    return {RESULT}::Ok(());
                }};
                {edit}
            }}
        }}"
    ))
}

/// The kind and the bodies of `encode`, `decode` and `edit`.
type Parts = (String, String, String, String);

fn structure(code: &mut Code, item: &Item, fields: &Fields) -> Parts {
    let whole = item.options.default.then_some("<Self as ::core::default::Default>::default()");
    let described = describe_fields(code, fields, whole);
    let mut encode = String::new();
    let mut arms = String::new();
    for (index, field) in stored(fields).enumerate() {
        let (member, ty) = (&field.member, code.hole(field.ty.clone()));
        write!(encode, "<{ty} as {TRAIT}>::encode(&self.{member}, out);").expect("writing to a string");
        write!(arms, "{index} => <{ty} as {TRAIT}>::edit(&mut self.{member}, rest, edit, input),")
            .expect("writing to a string");
    }
    let decode = format!("{RESULT}::Ok(Self {{ {} }})", decode_fields(code, fields, whole));
    let edit = format!("match *first {{ {arms} _ => {RESULT}::Err(input.no_part()) }}");
    (format!("::ke_reflect::Kind::Struct({described})"), encode, decode, edit)
}

fn enumeration(code: &mut Code, item: &Item) -> Parts {
    let Body::Enum(variants) = &item.body else { unreachable!("only called for enums") };
    let [mut kind, mut encode, mut decode, mut edit] = [const { String::new() }; 4];
    for (number, variant) in variants.iter().enumerate() {
        let name = variant.name.to_string();
        let plain = plain(&name);
        let (docs, since) = (&variant.docs, variant.since);
        let described = describe_fields(code, &variant.fields, None);
        let mut bindings = String::new();
        let mut writes = format!("out.unsigned({number});");
        for (index, field) in stored(&variant.fields).enumerate() {
            let (member, ty) = (&field.member, code.hole(field.ty.clone()));
            write!(bindings, "{member}: part{index},").expect("writing to a string");
            write!(writes, "<{ty} as {TRAIT}>::encode(part{index}, out);").expect("writing to a string");
            write!(
                edit,
                "(Self::{name} {{ {member}: part, .. }}, {index}) => <{ty} as {TRAIT}>::edit(part, rest, edit, input),"
            )
            .expect("writing to a string");
        }
        let decoded = decode_fields(code, &variant.fields, None);
        write!(
            kind,
            "::ke_reflect::Variant {{ name: {plain:?}, docs: {docs:?}, since: {since}, fields: {described} }},"
        )
        .expect("writing to a string");
        write!(encode, "Self::{name} {{ {bindings} .. }} => {{ {writes} }}").expect("writing to a string");
        write!(decode, "{number} => Self::{name} {{ {decoded} }},").expect("writing to a string");
    }
    (
        format!("::ke_reflect::Kind::Enum(&[{kind}])"),
        format!("match self {{ {encode} }}"),
        format!(
            "let start = input.offset();
            {RESULT}::Ok(match input.unsigned()? {{
                {decode}
                number => return {RESULT}::Err(input.no_variant(start, number)),
            }})"
        ),
        format!("match (self, *first) {{ {edit} _ => {RESULT}::Err(input.no_part()) }}"),
    )
}

fn stored(fields: &Fields) -> impl Iterator<Item = &Field> {
    fields.list.iter().filter(|field| !field.options.rebuilt)
}

/// A `Fields` value. `whole` is an expression whose fields are the defaults of a struct.
fn describe_fields(code: &mut Code, fields: &Fields, whole: Option<&str>) -> String {
    let [mut kept, mut rebuilt] = [const { String::new() }; 2];
    for field in &fields.list {
        let Field { member, docs, options, ty } = field;
        let name = plain(member);
        if options.rebuilt {
            write!(rebuilt, "{name:?},").expect("writing to a string");
            continue;
        }
        let ty = code.hole(ty.clone());
        let mut limit = |end: &Option<TokenStream>| {
            end.clone().map_or(NONE.to_owned(), |end| format!("{SOME}({} as f64)", code.hole(end)))
        };
        let (min, max) = (limit(&options.min), limit(&options.max));
        let default = default_value(code, field, whole).map_or(NONE.to_owned(), |value| {
            format!("{SOME}(|out| {{ let value: {ty} = {value}; {TRAIT}::encode(&value, out) }})")
        });
        let (unit, since) = (&options.unit, options.since.unwrap_or(1));
        if !unit.is_empty() || options.min.is_some() || options.max.is_some() {
            code.check(field, &format!("<{ty} as {TRAIT}>::NUMBERS, \"a unit or a range needs a field with numbers\""));
        }
        write!(
            kept,
            "::ke_reflect::Field {{
                name: {name:?},
                docs: {docs:?},
                describe: <{ty} as {TRAIT}>::describe,
                unit: {unit:?},
                limits: ::ke_reflect::Limits {{ min: {min}, max: {max} }},
                default: {default},
                since: {since},
            }},"
        )
        .expect("writing to a string");
    }
    let named = fields.named;
    format!("::ke_reflect::Fields {{ named: {named}, stored: &[{kept}], rebuilt: &[{rebuilt}] }}")
}

/// The fields of a struct expression, each read from `input` or made anew.
fn decode_fields(code: &mut Code, fields: &Fields, whole: Option<&str>) -> String {
    let mut text = String::new();
    for field in &fields.list {
        let (member, ty) = (&field.member, code.hole(field.ty.clone()));
        let read = format!("<{ty} as {TRAIT}>::decode(input)?");
        let value = match (field.options.rebuilt, field.options.since) {
            (true, _) => format!("<{ty} as ::core::default::Default>::default()"),
            (false, Some(since)) if since > 1 => {
                let default = default_value(code, field, whole).expect("a field with `since` has a default");
                format!("if version < {since} {{ {default} }} else {{ {read} }}")
            }
            _ => read,
        };
        write!(text, "{member}: {value},").expect("writing to a string");
    }
    text
}

fn default_value(code: &mut Code, field: &Field, whole: Option<&str>) -> Option<String> {
    match (&field.options.default, whole) {
        (Some(DefaultValue::Expression(value)), _) => Some(code.hole(value.clone())),
        (_, Some(whole)) => Some(format!("{whole}.{}", field.member)),
        (Some(DefaultValue::OfType), None) => Some("::core::default::Default::default()".to_owned()),
        (None, None) => None,
    }
}

/// A name without the `r#` that lets code use a keyword as a name.
fn plain(name: &str) -> &str {
    name.strip_prefix("r#").unwrap_or(name)
}

/// Code written as text, with holes for tokens of the definition. Those keep their place in the source, so the compiler's
/// messages about a type or a value point at it.
#[derive(Default)]
pub struct Code {
    holes: Vec<TokenStream>,
    /// Constants that fail to build when the definition contradicts itself.
    checks: String,
}

impl Code {
    /// The name that stands for `tokens` in the text.
    pub fn hole(&mut self, tokens: TokenStream) -> String {
        self.holes.push(tokens);
        format!("__hole{}", self.holes.len() - 1)
    }

    /// Makes the build fail at `field` unless `assertion`, the arguments of `assert!`, holds.
    fn check(&mut self, field: &Field, assertion: &str) {
        let tokens = self.fill(&format!("const _: () = ::core::assert!({assertion});"));
        let span = field.ty.clone().into_iter().next().expect("a type has tokens").span();
        let check = self.hole(at(span, tokens));
        self.checks.push_str(&check);
        self.checks.push(' ');
    }

    pub fn fill(&self, text: &str) -> TokenStream {
        self.fill_tokens(text.parse().expect("the generated text is valid Rust"))
    }

    fn fill_tokens(&self, tokens: TokenStream) -> TokenStream {
        tokens
            .into_iter()
            .map(|token| match token {
                TokenTree::Group(group) => {
                    let mut filled = Group::new(group.delimiter(), self.fill_tokens(group.stream()));
                    filled.set_span(group.span());
                    filled.into()
                }
                TokenTree::Ident(name) => {
                    let name_text = name.to_string();
                    let number = name_text.strip_prefix("__hole").and_then(|number| number.parse::<usize>().ok());
                    match number.and_then(|number| self.holes.get(number)) {
                        Some(tokens) => Group::new(Delimiter::None, tokens.clone()).into(),
                        None => TokenTree::Ident(name),
                    }
                }
                token => token,
            })
            .collect()
    }
}
