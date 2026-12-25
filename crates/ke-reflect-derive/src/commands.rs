use std::fmt::Write as _;

use proc_macro::{Delimiter, Group, Ident, Span, TokenStream, TokenTree};

use crate::generate::{Code, RESULT, TRAIT, reflect};
use crate::parse::{Body, Cursor, Field, FieldOptions, Fields, Item, Mistake, Result, TypeOptions, is_group, is_punct};

/// The parameter of this type gets the deadline of the call.
const DEADLINE: &str = "Deadline";

/// A function that becomes a command.
struct Function {
    name: Ident,
    docs: String,
    changes: bool,
    /// How the call gets each parameter after `self`, in order.
    parameters: Vec<Parameter>,
    answer: TokenStream,
    /// Whether the function gives a `Result`.
    can_fail: bool,
}

enum Parameter {
    Argument(Field),
    Deadline,
}

/// The block without the options on its parameters, and the implementation of `Commands`.
pub fn expand(options: TokenStream, block: TokenStream) -> Result<TokenStream> {
    if let Some(option) = options.into_iter().next() {
        return Err(Mistake::new(option.span(), "`commands` has no options"));
    }
    let mut tokens: Vec<TokenTree> = block.into_iter().collect();
    let body = match tokens.pop() {
        Some(TokenTree::Group(body)) if body.delimiter() == Delimiter::Brace => body,
        _ => return Err(Mistake::new(Span::call_site(), "`commands` goes over an `impl` block")),
    };
    let start = tokens.iter().position(|token| matches!(token, TokenTree::Ident(word) if word.to_string() == "impl"));
    let Some(start) = start else {
        return Err(Mistake::new(Span::call_site(), "`commands` goes over an `impl` block"));
    };
    let (parameters, ty) = split_generics(&tokens[start + 1..]);
    if let Some(word) = ty.iter().find(|token| matches!(token, TokenTree::Ident(word) if word.to_string() == "for")) {
        return Err(Mistake::new(word.span(), "`commands` goes over the functions of a type, not of a trait"));
    }

    let (functions, kept) = functions(&body)?;
    let mut output: TokenStream = tokens.iter().cloned().collect();
    let mut cleaned = Group::new(Delimiter::Brace, kept);
    cleaned.set_span(body.span());
    output.extend([TokenTree::from(cleaned)]);
    output.extend(implementation(parameters, ty, &functions));
    Ok(output)
}

/// The parameters after `impl` with their brackets, and what follows them.
fn split_generics(tokens: &[TokenTree]) -> (&[TokenTree], &[TokenTree]) {
    if !tokens.first().is_some_and(|token| is_punct(token, '<')) {
        return (&[], tokens);
    }
    let mut depth = 0;
    let end = tokens.iter().position(|token| {
        depth += i32::from(is_punct(token, '<')) - i32::from(is_punct(token, '>'));
        depth == 0
    });
    tokens.split_at(end.map_or(0, |end| end + 1))
}

/// Every function of the block, and the block's content as the compiler shall see it.
fn functions(body: &Group) -> Result<(Vec<Function>, TokenStream)> {
    let mut functions = Vec::new();
    let mut kept = TokenStream::new();
    let mut input = Cursor::new(body.stream());
    while input.tokens.peek().is_some() {
        let before = input.clone();
        let attributes = input.attributes()?;
        input.skip_visibility();
        let keyword = input.ident()?;
        if keyword.to_string() != "fn" {
            return Err(Mistake::new(
                keyword.span(),
                "only functions can be commands; put the rest into another block",
            ));
        }
        kept.extend(before.up_to(&input));
        let name = input.ident()?;
        if attributes.docs.is_empty() {
            return Err(Mistake::new(
                name.span(),
                format!("`{name}` needs a documentation comment, by which it is found"),
            ));
        }
        kept.extend([TokenTree::from(name.clone())]);
        let Some(TokenTree::Group(parameters)) = input.tokens.next_if(|token| is_group(token, Delimiter::Parenthesis))
        else {
            return Err(Mistake::new(name.span(), format!("`{name}` can't be a command with parameters for types")));
        };
        let (changes, parameters, plain) = self::parameters(&name, &parameters)?;
        kept.extend([TokenTree::from(plain)]);
        let mut result = Vec::new();
        while let Some(token) = input.tokens.next_if(|token| !is_group(token, Delimiter::Brace)) {
            result.push(token);
        }
        kept.extend(result.iter().cloned());
        kept.extend(input.tokens.next());
        // Without the arrow.
        let (answer, can_fail) = answer(result.get(2..).unwrap_or_default());
        functions.push(Function { name, docs: attributes.docs, changes, parameters, answer, can_fail });
    }
    Ok((functions, kept))
}

/// Whether the function may change something, its parameters after `self`, and all of them without their options.
fn parameters(function: &Ident, group: &Group) -> Result<(bool, Vec<Parameter>, Group)> {
    let mut input = Cursor::new(group.stream());
    let mut plain = TokenStream::new();
    let receiver: Vec<TokenTree> = input.type_tokens().into_iter().collect();
    let words: Vec<String> = receiver.iter().map(ToString::to_string).collect();
    let changes = match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["&", "self"] => false,
        ["&", "mut", "self"] => true,
        _ => {
            let text =
                format!("`{function}` needs `&self` for a query or `&mut self` for a command that changes something");
            return Err(Mistake::new(function.span(), text));
        }
    };
    plain.extend(receiver);
    let mut parameters = Vec::new();
    while input.tokens.peek().is_some() {
        let attributes = input.attributes()?;
        let name = input.ident()?;
        let Some(colon) = input.tokens.next_if(|token| is_punct(token, ':')) else {
            return Err(Mistake::new(name.span(), "a parameter of a command is a name and a type"));
        };
        let ty = input.type_tokens();
        plain.extend(TokenStream::from(comma()));
        plain.extend([TokenTree::from(name.clone()), colon]);
        plain.extend(ty.clone());
        parameters.push(if ty.to_string() == DEADLINE {
            Parameter::Deadline
        } else {
            let options = FieldOptions::read(attributes.settings)?;
            Parameter::Argument(Field { member: name.to_string(), docs: attributes.docs, options, ty })
        });
    }
    let mut plain = Group::new(Delimiter::Parenthesis, plain);
    plain.set_span(group.span());
    Ok((changes, parameters, plain))
}

fn comma() -> TokenTree {
    proc_macro::Punct::new(',', proc_macro::Spacing::Alone).into()
}

/// The type of the answer, and whether a `Result` was around it.
fn answer(result: &[TokenTree]) -> (TokenStream, bool) {
    if result.is_empty() {
        return ("()".parse().expect("valid tokens"), false);
    }
    let start = result.iter().position(|token| is_punct(token, '<'));
    let is_result = |start: &usize| *start > 0 && result[start - 1].to_string() == "Result";
    match start.filter(is_result) {
        Some(start) => (Cursor::new(result[start + 1..].iter().cloned().collect()).type_tokens(), true),
        None => (result.iter().cloned().collect(), false),
    }
}

fn implementation(generics: &[TokenTree], ty: &[TokenTree], functions: &[Function]) -> TokenStream {
    let mut code = Code::default();
    let generics = code.hole(generics.iter().cloned().collect());
    let ty = code.hole(ty.iter().cloned().collect());
    let [mut types, mut commands] = [const { String::new() }; 2];
    for function in functions {
        let Function { name, docs, changes, can_fail, .. } = function;
        let plain = name.to_string();
        let plain = plain.strip_prefix("r#").unwrap_or(&plain);
        let arguments = format!("{}Arguments", in_camel_case(plain));
        let mut passed = String::new();
        let mut list = Vec::new();
        let mut read = "call.arguments::<";
        let mut fields = String::new();
        for parameter in &function.parameters {
            let Parameter::Argument(field) = parameter else {
                passed.push_str("call.deadline,");
                continue;
            };
            let (member, ty) = (&field.member, code.hole(field.ty.clone()));
            read = "let arguments = call.arguments::<";
            write!(passed, "arguments.{member},").expect("writing to a string");
            write!(fields, "{member}: {ty},").expect("writing to a string");
            list.push(field.clone());
        }
        let item = Item {
            name: Ident::new(&arguments, name.span()),
            docs: String::new(),
            options: TypeOptions::default(),
            body: Body::Struct(Fields { named: true, list }),
        };
        let described = code.hole(reflect(&item));
        let (function, answer) =
            (code.hole(TokenStream::from(TokenTree::from(name.clone()))), code.hole(function.answer.clone()));
        let question_mark = if *can_fail { "?" } else { "" };
        writeln!(types, "struct {arguments} {{ {fields} }} {described}").expect("writing to a string");
        write!(
            commands,
            "::ke_reflect::Command {{
                name: {plain:?},
                docs: {docs:?},
                changes: {changes},
                arguments: <{arguments} as {TRAIT}>::describe,
                answer: <{answer} as {TRAIT}>::describe,
                run: |host, call| {{
                    {read}{arguments}>()?;
                    let answer: {answer} = host.{function}({passed}){question_mark};
                    {RESULT}::Ok(::ke_reflect::Value::of(&answer))
                }},
            }},"
        )
        .expect("writing to a string");
    }
    code.fill(&format!(
        "const _: () = {{
            {types}

            #[automatically_derived]
            impl {generics} ::ke_reflect::Commands for {ty} {{
                fn commands() -> ::std::vec::Vec<::ke_reflect::Command<Self>> {{
                    ::std::vec![{commands}]
                }}
            }}
        }};"
    ))
}

/// `give_item` becomes `GiveItem`.
fn in_camel_case(name: &str) -> String {
    let word = |word: &str| {
        let mut letters = word.chars();
        letters.next().map(|first| first.to_uppercase().chain(letters).collect::<String>()).unwrap_or_default()
    };
    name.split('_').map(word).collect()
}
