//! The derive macro of `ke-reflect`. Use it through that crate.
//!
//! It reads the definition and writes the code with the compiler's own token types.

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
