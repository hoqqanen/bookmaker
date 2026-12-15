//! Optional clean-up of a scanned PDF before imposition: cropping margins and
//! correcting a colour cast in the page images.

use std::collections::BTreeSet;
use std::io::{Read, Write};

use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AdjustSettings {
    /// Inches removed from each side.
    pub crop_top: f64,
    pub crop_right: f64,
    pub crop_bottom: f64,
    pub crop_left: f64,
    pub white_balance: WhiteBalance,
    /// 0 = no change, 1 = full correction.
    pub strength: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WhiteBalance {
    #[default]
    None,
    /// Scale channels so the average colour is neutral. Gentle.
    GrayWorld,
    /// Scale channels so the paper (99.5th percentile) becomes white. Strong.
    WhitePatch,
}

const WHITE_PERCENTILE: f64 = 99.5;
const JPEG_QUALITY: u8 = 90;

impl AdjustSettings {
    fn crops(&self) -> bool {
        [self.crop_top, self.crop_right, self.crop_bottom, self.crop_left].iter().any(|v| *v != 0.0)
    }

    pub fn is_noop(&self) -> bool {
        !self.crops() && self.white_balance == WhiteBalance::None
    }
}

pub struct Adjusted {
    pub pdf: Vec<u8>,
    pub log: String,
}

pub fn adjust(data: &[u8], settings: &AdjustSettings) -> Result<Adjusted, String> {
    let mut doc = Document::load_mem(data).map_err(|e| format!("Couldn't open the PDF for editing: {e}"))?;
    let mut log = String::new();
    if settings.crops() {
        let n = crop(&mut doc, settings)?;
        log += &format!("Cropped {n} page(s)\n");
    }
    if settings.white_balance != WhiteBalance::None {
        let (done, skipped) = balance_images(&mut doc, settings.white_balance, settings.strength.unwrap_or(1.0));
        log += &format!("White-balanced {done} image(s), left {skipped} unchanged (not RGB)\n");
    }
    let mut pdf = Vec::with_capacity(data.len());
    doc.save_to(&mut pdf).map_err(|e| format!("Couldn't save the adjusted PDF: {e}"))?;
    Ok(Adjusted { pdf, log })
}

/// Look up a page attribute that may be inherited from the page tree.
fn inherited<'a>(doc: &'a Document, page: ObjectId, key: &[u8]) -> Option<&'a Object> {
    let mut dict = doc.get_dictionary(page).ok()?;
    for _ in 0..32 {
        if let Ok(value) = dict.get(key) {
            return doc.dereference(value).ok().map(|(_, o)| o);
        }
        dict = doc.get_dictionary(dict.get(b"Parent").ok()?.as_reference().ok()?).ok()?;
    }
    None
}

fn rect(doc: &Document, page: ObjectId, key: &[u8]) -> Option<[f64; 4]> {
    let values: Vec<f64> = inherited(doc, page, key)?
        .as_array()
        .ok()?
        .iter()
        .filter_map(|v| doc.dereference(v).ok()?.1.as_float().ok().map(f64::from))
        .collect();
    let [a, b, c, d] = values.try_into().ok()?;
    Some([a.min(c), b.min(d), a.max(c), b.max(d)])
}

/// Shrink each page's visible box. The content itself is untouched.
fn crop(doc: &mut Document, s: &AdjustSettings) -> Result<usize, String> {
    let pages = doc.get_pages();
    for (number, &id) in &pages {
        let media = rect(doc, id, b"MediaBox").unwrap_or([0.0, 0.0, 612.0, 792.0]);
        let b = match rect(doc, id, b"CropBox") {
            Some(c) => [media[0].max(c[0]), media[1].max(c[1]), media[2].min(c[2]), media[3].min(c[3])],
            None => media,
        };
        // Margins are given as the page is viewed, so turn them with it.
        let rotate = inherited(doc, id, b"Rotate").and_then(|o| o.as_i64().ok()).unwrap_or(0);
        let mut sides = [s.crop_top, s.crop_right, s.crop_bottom, s.crop_left];
        sides.rotate_left((rotate.rem_euclid(360) / 90) as usize);
        let [top, right, bottom, left] = sides.map(|v| v * 72.0);
        let cropped = [b[0] + left, b[1] + bottom, b[2] - right, b[3] - top];
        if cropped[2] - cropped[0] < 1.0 || cropped[3] - cropped[1] < 1.0 {
            return Err(format!(
                "The crop margins are larger than page {number} ({:.2} × {:.2} in).",
                (b[2] - b[0]) / 72.0,
                (b[3] - b[1]) / 72.0
            ));
        }
        let value = Object::Array(cropped.iter().map(|v| Object::Real(*v)).collect());
        let page = doc.get_dictionary_mut(id).map_err(|e| e.to_string())?;
        page.set("MediaBox", value.clone());
        page.set("CropBox", value);
    }
    Ok(pages.len())
}

fn balance_images(doc: &mut Document, method: WhiteBalance, strength: f64) -> (usize, usize) {
    let is_image = |s: &Stream| s.dict.get(b"Subtype").and_then(|o| o.as_name()).is_ok_and(|n| n == b"Image");
    // Soft masks are alpha, not colour.
    let mut masks = BTreeSet::new();
    let mut images = vec![];
    for (id, object) in &doc.objects {
        if let Object::Stream(s) = object
            && is_image(s)
        {
            images.push(*id);
            for key in [&b"SMask"[..], b"Mask"] {
                if let Ok(mask) = s.dict.get(key).and_then(|o| o.as_reference()) {
                    masks.insert(mask);
                }
            }
        }
    }
    let (mut done, mut skipped) = (0, 0);
    for id in images.into_iter().filter(|id| !masks.contains(id)) {
        let updated = match doc.get_object(id) {
            Ok(Object::Stream(s)) if is_rgb8(doc, &s.dict) => recolour(doc, s, method, strength),
            _ => None,
        };
        match updated {
            Some(stream) => {
                doc.objects.insert(id, Object::Stream(stream));
                done += 1;
            }
            None => skipped += 1,
        }
    }
    (done, skipped)
}

fn is_rgb8(doc: &Document, dict: &Dictionary) -> bool {
    let get = |key: &[u8]| dict.get(key).ok().and_then(|o| doc.dereference(o).ok()).map(|(_, o)| o);
    let three_channels = match get(b"ColorSpace") {
        Some(Object::Name(name)) => name == b"DeviceRGB",
        Some(Object::Array(parts)) => match parts.first().and_then(|o| o.as_name().ok()) {
            Some(b"CalRGB") => true,
            Some(b"ICCBased") => parts
                .get(1)
                .and_then(|o| doc.dereference(o).ok())
                .and_then(|(_, o)| o.as_stream().ok())
                .and_then(|s| s.dict.get(b"N").ok()?.as_i64().ok())
                .is_some_and(|n| n == 3),
            _ => false,
        },
        _ => false,
    };
    three_channels && get(b"BitsPerComponent").and_then(|o| o.as_i64().ok()) == Some(8)
}

fn recolour(doc: &Document, stream: &Stream, method: WhiteBalance, strength: f64) -> Option<Stream> {
    let filters: Vec<Vec<u8>> = match stream.dict.get(b"Filter").ok().and_then(|o| doc.dereference(o).ok()) {
        Some((_, Object::Name(n))) => vec![n.clone()],
        Some((_, Object::Array(a))) => a.iter().filter_map(|o| o.as_name().ok().map(<[u8]>::to_vec)).collect(),
        _ => vec![],
    };
    let dim = |key: &[u8]| doc.dereference(stream.dict.get(key).ok()?).ok()?.1.as_i64().ok().map(|v| v as usize);
    let (width, height) = (dim(b"Width")?, dim(b"Height")?);
    let jpeg = filters.last().is_some_and(|f| f == b"DCTDecode");

    let mut pixels = if jpeg {
        let mut data = stream.content.clone();
        for filter in &filters[..filters.len() - 1] {
            if filter != b"FlateDecode" {
                return None;
            }
            let mut inflated = vec![];
            flate2::read::ZlibDecoder::new(&data[..]).read_to_end(&mut inflated).ok()?;
            data = inflated;
        }
        let decoded = image::load_from_memory_with_format(&data, image::ImageFormat::Jpeg).ok()?;
        match decoded {
            image::DynamicImage::ImageRgb8(i) if i.dimensions() == (width as u32, height as u32) => i.into_raw(),
            _ => return None,
        }
    } else if filters.is_empty() {
        stream.content.clone()
    } else if filters == [b"FlateDecode"] {
        stream.decompressed_content().ok()?
    } else {
        return None;
    };
    if pixels.len() < width * height * 3 || width == 0 || height == 0 {
        return None;
    }
    pixels.truncate(width * height * 3);

    let luts = lookup_tables(&pixels, method, strength);
    for pixel in pixels.chunks_exact_mut(3) {
        for (value, lut) in pixel.iter_mut().zip(&luts) {
            *value = lut[*value as usize];
        }
    }

    let (content, filter) = if jpeg {
        let mut out = vec![];
        let mut encoder = jpeg_encoder::Encoder::new(&mut out, JPEG_QUALITY);
        encoder.set_sampling_factor(jpeg_encoder::SamplingFactor::F_2_2);
        encoder
            .encode(&pixels, width.try_into().ok()?, height.try_into().ok()?, jpeg_encoder::ColorType::Rgb)
            .ok()?;
        (out, "DCTDecode")
    } else {
        let mut encoder = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::default());
        encoder.write_all(&pixels).ok()?;
        (encoder.finish().ok()?, "FlateDecode")
    };
    let mut dict = stream.dict.clone();
    dict.remove(b"DecodeParms");
    dict.set("Filter", Object::Name(filter.into()));
    Some(Stream::new(dict, content))
}

fn lookup_tables(pixels: &[u8], method: WhiteBalance, strength: f64) -> [[u8; 256]; 3] {
    let mut histograms = [[0u64; 256]; 3];
    for pixel in pixels.chunks_exact(3) {
        for (value, histogram) in pixel.iter().zip(&mut histograms) {
            histogram[*value as usize] += 1;
        }
    }
    let total = (pixels.len() / 3) as f64;
    let scales = match method {
        WhiteBalance::None => [1.0; 3],
        WhiteBalance::GrayWorld => {
            let means = histograms.map(|h| h.iter().enumerate().map(|(v, n)| v as f64 * *n as f64).sum::<f64>() / total);
            let target = means.iter().sum::<f64>() / 3.0;
            means.map(|m| if m > 0.0 { target / m } else { 1.0 })
        }
        WhiteBalance::WhitePatch => histograms.map(|h| {
            let mut seen = 0.0;
            let white = h.iter().position(|n| {
                seen += *n as f64;
                seen >= total * WHITE_PERCENTILE / 100.0
            });
            255.0 / white.unwrap_or(255).max(1) as f64
        }),
    };
    scales.map(|scale| {
        let scale = 1.0 + strength * (scale - 1.0);
        std::array::from_fn(|v| (v as f64 * scale).round().clamp(0.0, 255.0) as u8)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_patch_neutralises_a_cast() {
        let pixels = [200, 180, 140].repeat(1000);
        let luts = lookup_tables(&pixels, WhiteBalance::WhitePatch, 1.0);
        assert_eq!([luts[0][200], luts[1][180], luts[2][140]], [255; 3]);
        let luts = lookup_tables(&pixels, WhiteBalance::GrayWorld, 1.0);
        assert_eq!([luts[0][200], luts[1][180], luts[2][140]], [173; 3]);
        let luts = lookup_tables(&pixels, WhiteBalance::WhitePatch, 0.0);
        assert_eq!(luts[0][200], 200);
    }
}
