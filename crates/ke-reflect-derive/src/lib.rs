//! The macros of `ke-reflect`. Use them through that crate.
//!
//! They read the definition and write the code with the compiler's own token types.

mod commands;
mod generate;
mod parse;

use proc_macro::TokenStream;

/// Implements `ke_reflect::Reflect`. The documentation of that trait lists the options.
#[proc_macro_derive(Reflect, attributes(reflect))]
pub fn derive_reflect(input: TokenStream) -> TokenStream {
    match parse::item(input) {
        Ok(item) => generate::reflect(&item),
        Err(mistake) => mistake.into_tokens(),
    }
}

/// Implements `ke_reflect::Commands` for the type of an `impl` block. Every function in the block becomes a command.
///
/// A function starts with `&self` or `&mut self`, needs a documentation comment, and gives an answer or a `Result` with
/// an answer and a `CommandError`. Its parameters take the same comments and options as fields with `Reflect`.
#[proc_macro_attribute]
pub fn commands(options: TokenStream, block: TokenStream) -> TokenStream {
    commands::expand(options, block).unwrap_or_else(parse::Mistake::into_tokens)
}
