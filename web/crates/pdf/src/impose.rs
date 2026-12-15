//! Lays a flat PDF out 2-up on landscape sheets, following a signature plan.

use hayro::hayro_syntax::Pdf;
use hayro_write::pdf_writer::{self, Content, Finish, Name, Rect, Ref};
use hayro_write::{ChunkSettings, ExtractionQuery, extract};

use crate::plan::{ImposeSettings, Side, Signature, instructions, layout, plan_signatures};

pub struct Imposed {
    pub pdf: Vec<u8>,
    pub signatures: Vec<Signature>,
    /// Every printed side, in print order.
    pub sides: Vec<Side>,
    pub instructions: String,
}

pub fn open(data: Vec<u8>) -> Result<Pdf, String> {
    let pdf = Pdf::new(data).map_err(|e| match e {
        hayro::hayro_syntax::LoadPdfError::Decryption(_) => {
            "This PDF is password-protected. Remove the password and add it again.".to_string()
        }
        _ => "This file isn't a readable PDF.".to_string(),
    })?;
    if pdf.pages().is_empty() {
        return Err("This PDF has no pages.".into());
    }
    Ok(pdf)
}

pub fn impose(data: Vec<u8>, settings: &ImposeSettings) -> Result<Imposed, String> {
    let source = open(data)?;
    let pages = source.pages();
    let signatures = plan_signatures(pages.len(), settings.signature_size);
    let (sheet_w, sheet_h) = settings.sheet_size.landscape_pt();
    let cell_w = sheet_w / 2.0;

    let mut next = Ref::new(1);
    let catalog_id = next.bump();
    let queries: Vec<_> = (0..pages.len()).map(ExtractionQuery::new_xobject).collect();
    let extracted = extract(&source, Box::new(|| next.bump()), ChunkSettings::default(), &queries)
        .map_err(|e| format!("Couldn't read the PDF's pages: {e:?}"))?;
    let tree_id = extracted.page_tree_parent_ref;

    let mut out = pdf_writer::Pdf::new();
    let mut catalog = out.catalog(catalog_id);
    catalog.pages(tree_id);
    // Ask print dialogs for what the instructions call for: actual size,
    // two-sided, flipped on the short edge.
    let mut prefs = catalog.viewer_preferences();
    prefs.pair(Name(b"PrintScaling"), Name(b"None"));
    prefs.pair(Name(b"Duplex"), Name(b"DuplexFlipShortEdge"));
    prefs.finish();
    catalog.finish();

    let mut kids = vec![];
    let sides: Vec<Side> = signatures.iter().flat_map(|s| layout(s, settings.sheet_order)).collect();
    for side in &sides {
        let mut content = Content::new();
        let mut used = vec![];
        for (slot, index) in [side.left, side.right].into_iter().enumerate() {
            let Some(index) = index else { continue };
            let xobject = extracted.root_refs[index].map_err(|e| format!("Page {}: {e:?}", index + 1))?;
            let (w, h) = pages[index].render_dimensions();
            let (w, h) = (f64::from(w), f64::from(h));
            let scale = (cell_w / w).min(sheet_h / h);
            let x = slot as f64 * cell_w + (cell_w - w * scale) / 2.0;
            let y = (sheet_h - h * scale) / 2.0;
            let name: &[u8] = if slot == 0 { b"L" } else { b"R" };
            content.save_state();
            content.transform([scale as f32, 0.0, 0.0, scale as f32, x as f32, y as f32]);
            content.x_object(Name(name));
            content.restore_state();
            used.push((name, xobject));
        }
        let (page_id, content_id) = (next.bump(), next.bump());
        kids.push(page_id);
        let mut page = out.page(page_id);
        page.media_box(Rect::new(0.0, 0.0, sheet_w as f32, sheet_h as f32));
        page.parent(tree_id).contents(content_id);
        let mut resources = page.resources();
        let mut xobjects = resources.x_objects();
        for (name, id) in used {
            xobjects.pair(Name(name), id);
        }
        xobjects.finish();
        resources.finish();
        page.finish();
        out.stream(content_id, &content.finish());
    }
    let count = kids.len() as i32;
    out.pages(tree_id).kids(kids).count(count);
    out.extend(&extracted.chunk);

    Ok(Imposed {
        pdf: out.finish(),
        instructions: instructions(&signatures, settings),
        signatures,
        sides,
    })
}
