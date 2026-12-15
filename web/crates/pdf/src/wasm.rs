use hayro::hayro_syntax::Pdf;
use wasm_bindgen::prelude::*;

use crate::{adjust, impose, render};

#[wasm_bindgen(start)]
fn start() {
    console_error_panic_hook::set_once();
}

fn parse<T: serde::de::DeserializeOwned>(json: &str) -> Result<T, String> {
    serde_json::from_str(json).map_err(|e| format!("Invalid settings: {e}"))
}

#[wasm_bindgen(getter_with_clone)]
pub struct Output {
    pub pdf: Vec<u8>,
    /// Printing instructions, or a log of what was changed.
    pub text: String,
    /// The signatures and printed sides as JSON; empty for `adjust_pdf`.
    pub plan: String,
}

#[wasm_bindgen]
pub fn impose_pdf(data: Vec<u8>, settings: &str) -> Result<Output, String> {
    let out = impose::impose(data, &parse(settings)?)?;
    let plan = serde_json::json!({ "signatures": out.signatures, "sides": out.sides }).to_string();
    Ok(Output { pdf: out.pdf, text: out.instructions, plan })
}

#[wasm_bindgen]
pub fn adjust_pdf(data: &[u8], settings: &str) -> Result<Output, String> {
    let out = adjust::adjust(data, &parse(settings)?)?;
    Ok(Output { pdf: out.pdf, text: out.log, plan: String::new() })
}

/// An open PDF, for previewing.
#[wasm_bindgen]
pub struct Preview(Pdf);

#[wasm_bindgen]
impl Preview {
    #[wasm_bindgen(constructor)]
    pub fn new(data: Vec<u8>) -> Result<Preview, String> {
        impose::open(data).map(Preview)
    }

    /// Width and height of every page in points, flattened.
    pub fn sizes(&self) -> Vec<f32> {
        self.0.pages().iter().flat_map(|p| <[f32; 2]>::from(p.render_dimensions())).collect()
    }

    /// Rasterise one page at `scale` pixels per point.
    pub fn render(&self, index: usize, scale: f32) -> Result<Image, String> {
        let r = render::render(&self.0, index, scale).ok_or("No such page")?;
        Ok(Image { width: r.width, height: r.height, rgba: r.rgba })
    }
}

#[wasm_bindgen(getter_with_clone)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}
