use wasm_bindgen::prelude::*;

use crate::compile::{Typesetter, cjk_usage};
use crate::epub::Epub;

#[wasm_bindgen(start)]
fn start() {
    console_error_panic_hook::set_once();
}

#[wasm_bindgen]
#[derive(Default)]
pub struct FontSet(Typesetter);

#[wasm_bindgen]
impl FontSet {
    #[wasm_bindgen(constructor)]
    pub fn new() -> FontSet {
        FontSet::default()
    }

    /// Register a TTF, OTF or TTC file; returns the family names in it.
    pub fn add(&mut self, data: Vec<u8>) -> Vec<String> {
        self.0.add_font(data)
    }
}

#[wasm_bindgen]
pub struct Book(Epub);

#[wasm_bindgen]
impl Book {
    #[wasm_bindgen(constructor)]
    pub fn new(data: &[u8]) -> Result<Book, String> {
        Epub::open(data).map(Book)
    }

    #[wasm_bindgen(getter)]
    pub fn title(&self) -> String {
        self.0.title.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn chapters(&self) -> usize {
        self.0.chapters.len()
    }

    /// Region of the CJK font the book needs (TC, SC, JP, KR), if any.
    #[wasm_bindgen(getter)]
    pub fn cjk(&self) -> Option<String> {
        cjk_usage(&self.0).map(|c| c.region.to_string())
    }

    pub fn typeset(&self, fonts: &FontSet, settings: &str) -> Result<Typeset, String> {
        let settings = serde_json::from_str(settings).map_err(|e| format!("Invalid settings: {e}"))?;
        let out = fonts.0.typeset(&self.0, &settings)?;
        Ok(Typeset { pdf: out.pdf, pages: out.pages, log: out.log })
    }
}

#[wasm_bindgen(getter_with_clone)]
pub struct Typeset {
    pub pdf: Vec<u8>,
    pub pages: usize,
    pub log: String,
}
