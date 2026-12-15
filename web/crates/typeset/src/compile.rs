//! Runs Typst over generated source, entirely in memory.

use std::collections::{BTreeSet, HashMap};

use typst::diag::{FileError, FileResult};
use typst::foundations::{Bytes, Datetime, Duration, Smart};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::visualize::{ExchangeFormat, RasterImage, SvgImage};
use typst::{Library, LibraryExt, World, WorldExt};
use typst_layout::PagedDocument;
use typst_pdf::PdfOptions;

use crate::convert::{Converted, convert, is_cjk};
use crate::epub::Epub;
use crate::settings::TypesetSettings;

const DEFAULT_FAMILY: &str = "Baskervville";

#[derive(Default)]
pub struct Typesetter {
    fonts: Vec<Font>,
}

pub struct Typeset {
    pub pdf: Vec<u8>,
    pub pages: usize,
    /// Things the reader should know, one per line.
    pub log: String,
}

impl Typesetter {
    /// Register every face in a TTF, OTF or TTC file; returns the family names.
    pub fn add_font(&mut self, data: Vec<u8>) -> Vec<String> {
        let fonts: Vec<Font> = Font::iter(Bytes::new(data)).collect();
        let families: BTreeSet<String> = fonts.iter().map(|f| f.info().family.clone()).collect();
        self.fonts.extend(fonts);
        families.into_iter().collect()
    }

    pub fn typeset(&self, epub: &Epub, settings: &TypesetSettings) -> Result<Typeset, String> {
        let mut log = String::new();
        let mut settings = settings.clone();
        let book = FontBook::from_fonts(&self.fonts);
        if !book.contains_family(&settings.font_family.to_lowercase()) {
            log += &format!("The font “{}” isn't available here; used {DEFAULT_FAMILY}.\n", settings.font_family);
            settings.font_family = DEFAULT_FAMILY.into();
        }
        let missing = self.missing_characters(epub);
        if !missing.is_empty() {
            let sample: String = missing.iter().take(20).collect();
            log += &format!("{} character(s) aren't in any loaded font and won't print: {sample}\n", missing.len());
        }

        let cjk = cjk_usage(epub).filter(|c| c.dominant).map(|c| c.family());
        let Converted { source, images } = convert(epub, &settings, cjk.as_deref())?;
        let world = BookWorld::new(source, images, book, self.fonts.clone());
        let document = typst::compile::<PagedDocument>(&world).output.map_err(|e| describe(&world, &e))?;
        let options = PdfOptions { creator: Smart::Custom(Some("Bookmaker".into())), tagged: false, ..Default::default() };
        let pdf = typst_pdf::pdf(&document, &options).map_err(|e| describe(&world, &e))?;
        Ok(Typeset { pdf, pages: document.pages().len(), log })
    }

    fn missing_characters(&self, epub: &Epub) -> BTreeSet<char> {
        let used: BTreeSet<char> = epub
            .chapters
            .iter()
            .flat_map(|c| c.html.chars())
            .filter(|c| !c.is_ascii() && !c.is_whitespace() && !c.is_control() && !is_invisible(*c))
            .collect();
        used.into_iter().filter(|c| !self.fonts.iter().any(|f| f.info().coverage.contains(*c as u32))).collect()
    }
}

fn is_invisible(c: char) -> bool {
    matches!(c, '\u{AD}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}'
        | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}' | '\u{FFFD}')
}

/// Which CJK font a book needs, if any.
pub struct CjkUsage {
    /// Noto region code: TC, SC, JP or KR.
    pub region: &'static str,
    /// Whether the book is mostly CJK, rather than quoting a few characters.
    pub dominant: bool,
}

impl CjkUsage {
    pub fn family(&self) -> String {
        format!("Noto Serif {}", self.region)
    }
}

pub fn cjk_usage(epub: &Epub) -> Option<CjkUsage> {
    // Characters that differ between the two Chinese scripts, in pairs.
    const TRADITIONAL: &str = "這個們說來時對會國過後學為無東車見長門間開關還進遠邊讓認話語請";
    const SIMPLIFIED: &str = "这个们说来时对会国过后学为无东车见长门间开关还进远边让认话语请";
    let (mut cjk, mut total, mut kana, mut hangul, mut traditional, mut simplified) = (0, 0, 0, 0, 0, 0);
    for c in epub.chapters.iter().flat_map(|c| c.html.chars()).filter(|c| c.is_alphabetic()) {
        total += 1;
        if !is_cjk(c) {
            continue;
        }
        cjk += 1;
        match c {
            '\u{3040}'..='\u{30FF}' => kana += 1,
            '\u{AC00}'..='\u{D7AF}' => hangul += 1,
            c if TRADITIONAL.contains(c) => traditional += 1,
            c if SIMPLIFIED.contains(c) => simplified += 1,
            _ => {}
        }
    }
    let any = cjk > 0 || epub.chapters.iter().any(|c| c.html.chars().any(|c| is_cjk(c) && !c.is_whitespace()));
    let language = epub.language.to_ascii_lowercase();
    let region = if language.starts_with("ja") || kana * 10 > cjk {
        "JP"
    } else if language.starts_with("ko") || hangul * 10 > cjk {
        "KR"
    } else if traditional > simplified || (traditional == simplified && language.contains("tw")) {
        "TC"
    } else {
        "SC"
    };
    // Markup counts towards `total`, so the bar is low.
    any.then_some(CjkUsage { region, dominant: cjk * 5 > total })
}

/// Validate an image and return its file extension and size in CSS pixels.
/// Anything Typst couldn't decode is dropped here instead of failing the
/// whole book; decoding is memoised, so this costs nothing later.
pub fn image_size(data: &[u8]) -> Option<(&'static str, f64, f64)> {
    let bytes = Bytes::new(data.to_vec());
    let (extension, width, height) = match ExchangeFormat::detect(data) {
        Some(format) => {
            let image = RasterImage::plain(bytes, format).ok()?;
            let extension = match format {
                ExchangeFormat::Png => "png",
                ExchangeFormat::Jpg => "jpg",
                ExchangeFormat::Gif => "gif",
                ExchangeFormat::Webp => "webp",
            };
            (extension, f64::from(image.width()), f64::from(image.height()))
        }
        None => {
            let image = SvgImage::new(bytes).ok()?;
            ("svg", image.width(), image.height())
        }
    };
    (width > 0.0 && height > 0.0).then_some((extension, width, height))
}

struct BookWorld {
    library: LazyHash<Library>,
    book: LazyHash<FontBook>,
    fonts: Vec<Font>,
    main: Source,
    images: HashMap<String, Bytes>,
}

impl BookWorld {
    fn new(source: String, images: HashMap<String, Vec<u8>>, book: FontBook, fonts: Vec<Font>) -> Self {
        let path = VirtualPath::new("book.typ").expect("valid path");
        Self {
            library: LazyHash::new(Library::default()),
            book: LazyHash::new(book),
            fonts,
            main: Source::new(RootedPath::new(VirtualRoot::Project, path).intern(), source),
            images: images.into_iter().map(|(name, data)| (name, Bytes::new(data))).collect(),
        }
    }
}

impl World for BookWorld {
    fn library(&self) -> &LazyHash<Library> {
        &self.library
    }

    fn book(&self) -> &LazyHash<FontBook> {
        &self.book
    }

    fn main(&self) -> FileId {
        self.main.id()
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main.id() { Ok(self.main.clone()) } else { Err(FileError::AccessDenied) }
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        self.images.get(id.get().vpath().get_without_slash()).cloned().ok_or(FileError::AccessDenied)
    }

    fn font(&self, index: usize) -> Option<Font> {
        self.fonts.get(index).cloned()
    }

    fn today(&self, _: Option<Duration>) -> Option<Datetime> {
        None
    }
}

fn describe(world: &BookWorld, errors: &[typst::diag::SourceDiagnostic]) -> String {
    let mut out = "The book couldn't be typeset.".to_string();
    for error in errors.iter().take(5) {
        out += &format!("\n{}", error.message);
        if let Some(range) = world.range(error.span) {
            let near: String = world.main.text()[range].chars().take(120).collect();
            out += &format!(" (near: {near})");
        }
    }
    out
}
