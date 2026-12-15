//! Native command line over the same engine the web app uses. Handy for
//! scripting and for checking output without a browser.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::time::Instant;
use std::{env, fs};

use bookmaker_pdf::adjust::{AdjustSettings, adjust};
use bookmaker_pdf::plan::{ImposeSettings, SheetOrder, SheetSize};
use bookmaker_pdf::{impose, render};
use bookmaker_typeset::compile::{Typesetter, cjk_usage};
use bookmaker_typeset::convert::convert;
use bookmaker_typeset::epub::Epub;

const USAGE: &str = "\
usage:
  bookmaker book   IN.epub OUTDIR [JSON]        typeset and impose
  bookmaker impose IN.pdf OUT.pdf [JSON]        impose an existing PDF
  bookmaker adjust IN.pdf OUT.pdf JSON          crop / white-balance a PDF
  bookmaker render IN.pdf PAGE OUT.ppm [SCALE]  rasterise one page (1-indexed)

JSON holds the same settings the web app uses, e.g. '{\"fontSize\": 11}'.
Fonts are read from $BOOKMAKER_FONTS (default: site/fonts).";

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let started = Instant::now();
    match args[..] {
        ["book", input, dir, ref rest @ ..] => {
            let dir = Path::new(dir);
            fs::create_dir_all(dir)?;
            let json: serde_json::Value = serde_json::from_str(rest.first().unwrap_or(&"{}"))?;
            let epub = Epub::open(&fs::read(input)?)?;
            let mut typesetter = Typesetter::default();
            for file in font_files()? {
                typesetter.add_font(fs::read(file)?);
            }
            println!("“{}” by {}: {} chapters", epub.title, epub.author, epub.chapters.len());
            let settings = serde_json::from_value(json.clone())?;
            if env::var_os("BOOKMAKER_DEBUG").is_some() {
                let cjk = cjk_usage(&epub).filter(|c| c.dominant).map(|c| c.family());
                fs::write(dir.join("book.typ"), convert(&epub, &settings, cjk.as_deref())?.source)?;
            }
            let flat = typesetter.typeset(&epub, &settings)?;
            print!("{}", flat.log);
            println!("{} pages, {:.1?}", flat.pages, started.elapsed());
            fs::write(dir.join("book_flat.pdf"), &flat.pdf)?;
            write_imposed(flat.pdf, &dir.join("book_imposed.pdf"), json)?;
        }
        ["impose", input, output, ref rest @ ..] => {
            write_imposed(fs::read(input)?, Path::new(output), serde_json::from_str(rest.first().unwrap_or(&"{}"))?)?;
        }
        ["adjust", input, output, json] => {
            let out = adjust(&fs::read(input)?, &serde_json::from_str::<AdjustSettings>(json)?)?;
            print!("{}", out.log);
            fs::write(output, out.pdf)?;
        }
        ["render", input, page, output, ref rest @ ..] => {
            let pdf = impose::open(fs::read(input)?)?;
            let scale = rest.first().map_or(Ok(1.0), |s| s.parse())?;
            let index = page.parse::<usize>()?.saturating_sub(1);
            let raster = render::render(&pdf, index, scale).ok_or("no such page")?;
            let mut ppm = format!("P6 {} {} 255\n", raster.width, raster.height).into_bytes();
            ppm.extend(raster.rgba.chunks_exact(4).flat_map(|p| &p[..3]));
            fs::write(output, ppm)?;
        }
        _ => return Err(USAGE.into()),
    }
    println!("done in {:.1?}", started.elapsed());
    Ok(())
}

fn write_imposed(data: Vec<u8>, output: &Path, json: serde_json::Value) -> Result<(), Box<dyn Error>> {
    let mut settings =
        ImposeSettings { sheet_size: SheetSize::A4, signature_size: 8, sheet_order: SheetOrder::InnermostFirst };
    if let Some(v) = json.get("sheetSize") {
        settings.sheet_size = serde_json::from_value(v.clone())?;
    }
    if let Some(v) = json.get("signatureSize") {
        settings.signature_size = serde_json::from_value(v.clone())?;
    }
    if let Some(v) = json.get("sheetOrder") {
        settings.sheet_order = serde_json::from_value(v.clone())?;
    }
    let out = impose::impose(data, &settings)?;
    fs::write(output, out.pdf)?;
    fs::write(output.with_extension("txt"), &out.instructions)?;
    println!("{} signature(s) -> {}", out.signatures.len(), output.display());
    Ok(())
}

fn font_files() -> std::io::Result<Vec<PathBuf>> {
    let dir = env::var_os("BOOKMAKER_FONTS").map_or_else(|| "site/fonts".into(), PathBuf::from);
    let mut files: Vec<PathBuf> = fs::read_dir(dir)?.filter_map(|e| Some(e.ok()?.path())).collect();
    files.retain(|p| p.extension().is_some_and(|e| ["ttf", "otf", "ttc"].iter().any(|x| e.eq_ignore_ascii_case(x))));
    files.sort();
    Ok(files)
}
