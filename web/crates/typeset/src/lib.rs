//! Turns an EPUB into a paginated PDF. The book's XHTML is translated to
//! Typst markup, and Typst does the layout: line breaking, widows and
//! orphans, footers, and the page numbers in the table of contents.

pub mod compile;
pub mod convert;
pub mod epub;
pub mod settings;
mod style;
#[cfg(target_arch = "wasm32")]
mod wasm;
