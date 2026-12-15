//! Reads an EPUB into what typesetting needs: spine documents in order, the
//! table of contents, metadata, and access to resources by path.

use std::collections::HashMap;
use std::io::{Cursor, Read};

use roxmltree::{Document, Node, ParsingOptions};
use scraper::{ElementRef, Html, Selector};

pub struct Epub {
    files: HashMap<String, Vec<u8>>,
    pub title: String,
    pub author: String,
    pub language: String,
    pub chapters: Vec<Chapter>,
    pub toc: Vec<TocEntry>,
}

pub struct Chapter {
    pub path: String,
    pub html: String,
}

#[derive(Debug)]
pub struct TocEntry {
    pub title: String,
    /// Archive path plus optional `#fragment`; empty for unlinked headings.
    pub href: String,
    pub children: Vec<TocEntry>,
}

struct ManifestItem {
    path: String,
    media_type: String,
    nav: bool,
}

impl Epub {
    pub fn open(data: &[u8]) -> Result<Self, String> {
        let mut archive =
            zip::ZipArchive::new(Cursor::new(data)).map_err(|_| "This file isn't a readable EPUB.".to_string())?;
        let mut files = HashMap::new();
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).map_err(|e| format!("Damaged EPUB: {e}"))?;
            if entry.is_dir() {
                continue;
            }
            let name = entry.name().map_err(|e| format!("Damaged EPUB: {e}"))?.to_string();
            let mut bytes = vec![];
            entry.read_to_end(&mut bytes).map_err(|e| format!("Damaged EPUB ({name}): {e}"))?;
            files.insert(normalize(&name), bytes);
        }

        // Font obfuscation is harmless (embedded fonts aren't used); encrypted
        // text is DRM.
        if let Some(encryption) = files.get("META-INF/encryption.xml")
            && String::from_utf8_lossy(encryption).contains("xmlenc#aes")
        {
            return Err("This EPUB is protected by DRM, so its text can't be read.".into());
        }

        let text = |path: &str| files.get(path).map(|b| decode(b));
        let container = text("META-INF/container.xml").ok_or("This EPUB has no container.xml.")?;
        let opf_path = parse_xml(&container)?
            .descendants()
            .find(|n| n.tag_name().name() == "rootfile")
            .and_then(|n| n.attribute("full-path"))
            .map(normalize)
            .ok_or("This EPUB doesn't say where its contents are.")?;
        let opf_text = text(&opf_path).ok_or("This EPUB is missing its package file.")?;
        let opf = parse_xml(&opf_text)?;

        let meta = |name: &str| {
            opf.descendants()
                .find(|n| n.tag_name().name() == name && n.ancestors().any(|a| a.tag_name().name() == "metadata"))
                .map(node_text)
                .unwrap_or_default()
        };
        let mut manifest = HashMap::new();
        for item in opf.descendants().filter(|n| n.tag_name().name() == "item") {
            let (Some(id), Some(href)) = (item.attribute("id"), item.attribute("href")) else { continue };
            manifest.insert(
                id,
                ManifestItem {
                    path: resolve(&opf_path, href),
                    media_type: item.attribute("media-type").unwrap_or_default().to_string(),
                    nav: item.attribute("properties").is_some_and(|p| p.split_whitespace().any(|p| p == "nav")),
                },
            );
        }

        let spine = opf.descendants().find(|n| n.tag_name().name() == "spine").ok_or("This EPUB has no spine.")?;
        let chapters: Vec<Chapter> = spine
            .children()
            .filter_map(|n| manifest.get(n.attribute("idref")?))
            // The generated contents page replaces the book's own.
            .filter(|item| !item.nav && item.media_type.contains("html"))
            .filter_map(|item| Some(Chapter { path: item.path.clone(), html: close_tags(&text(&item.path)?) }))
            .collect();
        if chapters.is_empty() {
            return Err("This EPUB has no readable chapters.".into());
        }

        let mut toc = manifest
            .values()
            .find(|i| i.nav)
            .and_then(|i| Some(nav_toc(&i.path, &text(&i.path)?)))
            .unwrap_or_default();
        if toc.is_empty() {
            let ncx = spine
                .attribute("toc")
                .and_then(|id| manifest.get(id))
                .or_else(|| manifest.values().find(|i| i.media_type == "application/x-dtbncx+xml"));
            if let Some(ncx) = ncx
                && let Some(source) = text(&ncx.path)
                && let Ok(doc) = parse_xml(&source)
                && let Some(map) = doc.descendants().find(|n| n.tag_name().name() == "navMap")
            {
                toc = ncx_toc(&ncx.path, map);
            }
        }
        if toc.is_empty() {
            toc = chapters.iter().filter_map(heading_entry).collect();
        }

        let title = meta("title");
        Ok(Epub {
            title: if title.is_empty() { "Untitled".into() } else { title },
            author: meta("creator"),
            language: meta("language"),
            chapters,
            toc,
            files,
        })
    }

    pub fn file(&self, path: &str) -> Option<&[u8]> {
        self.files.get(path).map(Vec::as_slice)
    }

    pub fn text(&self, path: &str) -> Option<String> {
        self.file(path).map(decode)
    }
}

fn parse_xml(text: &str) -> Result<Document<'_>, String> {
    let options = ParsingOptions { allow_dtd: true, ..Default::default() };
    Document::parse_with_options(text, options).map_err(|e| format!("Damaged EPUB package: {e}"))
}

fn node_text(node: Node) -> String {
    let text: String = node.descendants().filter(|n| n.is_text()).filter_map(|n| n.text()).collect();
    collapse(&text)
}

pub fn collapse(text: &str) -> String {
    text.split_ascii_whitespace().collect::<Vec<_>>().join(" ")
}

fn decode(bytes: &[u8]) -> String {
    let utf16 = |convert: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| convert([c[0], c[1]])).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, ..] => utf16(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => utf16(u16::from_be_bytes),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(high), Some(low)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push(high * 16 + low);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn normalize(path: &str) -> String {
    let mut parts: Vec<&str> = vec![];
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    parts.join("/")
}

pub fn is_external(href: &str) -> bool {
    href.starts_with("//")
        || href.split_once(':').is_some_and(|(scheme, _)| {
            !scheme.is_empty() && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
        })
}

/// Resolve `href`, found in the document at `base`, to an archive path. Any
/// fragment is kept.
pub fn resolve(base: &str, href: &str) -> String {
    let (file, fragment) = href.split_once('#').map_or((href, None), |(a, b)| (a, Some(b)));
    let mut path = if file.is_empty() {
        base.to_string()
    } else if file.starts_with('/') {
        normalize(&percent_decode(file))
    } else {
        let dir = base.rsplit_once('/').map_or("", |(dir, _)| dir);
        normalize(&format!("{dir}/{}", percent_decode(file)))
    };
    if let Some(fragment) = fragment {
        path.push('#');
        path += &percent_decode(fragment);
    }
    path
}

/// XHTML allows `<title/>` or `<a id="x"/>`; an HTML parser would treat those
/// as unclosed. Expand them so one lenient parser handles every book.
fn close_tags(source: &str) -> String {
    const VOID: &[&str] = &[
        "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr",
    ];
    let mut out = String::with_capacity(source.len() + 64);
    let mut rest = source;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let name_len = rest[1..].find(|c: char| !(c.is_ascii_alphanumeric() || ":-_".contains(c))).unwrap_or(0);
        let mut quote = None;
        let end = if rest.starts_with("<!--") {
            rest.find("-->").map(|i| i + 2)
        } else {
            rest.char_indices().find_map(|(i, c)| match (quote, c) {
                (None, '>') => Some(i),
                (None, '"' | '\'') if name_len > 0 => {
                    quote = Some(c);
                    None
                }
                (Some(q), c) if q == c => {
                    quote = None;
                    None
                }
                _ => None,
            })
        };
        let Some(end) = end else { break };
        let (tag, name) = (&rest[..=end], &rest[1..1 + name_len]);
        if name_len > 0 && tag.ends_with("/>") && !VOID.contains(&name.to_ascii_lowercase().as_str()) {
            out.push_str(&tag[..tag.len() - 2]);
            out.push_str("></");
            out.push_str(name);
            out.push('>');
        } else {
            out.push_str(tag);
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

fn nav_toc(path: &str, source: &str) -> Vec<TocEntry> {
    let html = Html::parse_document(&close_tags(source));
    let nav = Selector::parse("nav").expect("valid selector");
    let mut navs: Vec<ElementRef> = html.select(&nav).collect();
    navs.sort_by_key(|n| n.value().attr("epub:type") != Some("toc"));
    navs.first()
        .and_then(|n| n.descendent_elements().find(|e| e.value().name() == "ol"))
        .map(|ol| nav_list(path, ol))
        .unwrap_or_default()
}

fn nav_list(path: &str, ol: ElementRef) -> Vec<TocEntry> {
    ol.child_elements()
        .filter(|e| e.value().name() == "li")
        .map(|li| {
            let children = li.child_elements().find(|e| e.value().name() == "ol");
            let label = li.child_elements().find(|e| e.value().name() != "ol");
            let link = label.and_then(|l| l.descendent_elements().find(|e| e.value().name() == "a"));
            TocEntry {
                title: label.map(|l| collapse(&l.text().collect::<String>())).unwrap_or_default(),
                href: link.and_then(|a| a.value().attr("href")).map(|h| resolve(path, h)).unwrap_or_default(),
                children: children.map(|ol| nav_list(path, ol)).unwrap_or_default(),
            }
        })
        .collect()
}

fn ncx_toc(path: &str, parent: Node) -> Vec<TocEntry> {
    let child = |n: Node<'_, '_>, name: &str| n.children().find(|c| c.tag_name().name() == name).map(|c| c.id());
    parent
        .children()
        .filter(|n| n.tag_name().name() == "navPoint")
        .map(|point| {
            let get = |name| child(point, name).and_then(|id| point.document().get_node(id));
            TocEntry {
                title: get("navLabel").map(node_text).unwrap_or_default(),
                href: get("content").and_then(|c| c.attribute("src")).map(|s| resolve(path, s)).unwrap_or_default(),
                children: ncx_toc(path, point),
            }
        })
        .collect()
}

/// For books with no table of contents at all: one entry per chapter that
/// opens with a heading.
fn heading_entry(chapter: &Chapter) -> Option<TocEntry> {
    let html = Html::parse_document(&chapter.html);
    let heading = Selector::parse("h1, h2, h3").expect("valid selector");
    let title = collapse(&html.select(&heading).next()?.text().collect::<String>());
    (!title.is_empty()).then(|| TocEntry { title, href: chapter.path.clone(), children: vec![] })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_paths() {
        assert_eq!(resolve("OEBPS/text/ch1.xhtml", "../images/a%20b.png"), "OEBPS/images/a b.png");
        assert_eq!(resolve("ch1.xhtml", "#note"), "ch1.xhtml#note");
        assert_eq!(resolve("a/ch1.xhtml", "ch2.xhtml#n"), "a/ch2.xhtml#n");
        assert!(is_external("https://x.y") && is_external("mailto:a@b") && !is_external("ch1.html#a:b"));
    }

    #[test]
    fn expands_self_closing_tags() {
        assert_eq!(close_tags(r#"<title/><br/><a id="x>"/>t<!-- <p/> -->"#), r#"<title></title><br/><a id="x>"></a>t<!-- <p/> -->"#);
        assert_eq!(close_tags("1 < 2 <b>x</b>"), "1 < 2 <b>x</b>");
    }
}
