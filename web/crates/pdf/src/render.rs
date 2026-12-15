//! Rasterises pages for the on-screen preview.

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};

pub struct Raster {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub fn render(pdf: &Pdf, index: usize, scale: f32) -> Option<Raster> {
    let page = pdf.pages().get(index)?;
    let pixmap = hayro::render(
        page,
        &RenderCache::new(),
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE },
    );
    Some(Raster {
        width: pixmap.width().into(),
        height: pixmap.height().into(),
        rgba: pixmap.data_as_u8_slice().to_vec(),
    })
}
