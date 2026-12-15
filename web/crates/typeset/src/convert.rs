//! Translates an EPUB's chapters into Typst source.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use ego_tree::{NodeId, NodeRef};
use scraper::{ElementRef, Html, Node, Selector};

use crate::epub::{Chapter, Epub, TocEntry, is_external, resolve};
use crate::settings::TypesetSettings;
use crate::style::{Align, Props, Shift, cascade, parse_sheet};

/// Typst source plus the images it refers to by name.
pub struct Converted {
    pub source: String,
    pub images: HashMap<String, Vec<u8>>,
}

pub fn convert(epub: &Epub, settings: &TypesetSettings, cjk: Option<&str>) -> Result<Converted, String> {
    let area = settings.text_area_pt()?;
    let docs: Vec<Html> = epub.chapters.iter().map(|c| Html::parse_document(&c.html)).collect();
    let targets = find_targets(epub, &docs);

    let mut source = header(epub, settings, cjk)?;
    source += include_str!("prelude.typ");
    if settings.title_page {
        source += "#align(center + horizon)[#par[#text(size: 2em, weight: \"bold\", hyphenate: false)[";
        escape_into(&mut source, &epub.title);
        source += "]]";
        if !epub.author.is_empty() {
            source += "#v(1em)#par[#text(size: 1.2em, style: \"italic\")[";
            escape_into(&mut source, &epub.author);
            source += "]]";
        }
        source += "]\n#pagebreak(weak: true)\n";
    }
    source += "#align(center)[#heading(level: 1)[";
    escape_into(&mut source, &settings.toc_title);
    source += "]]#v(1em)\n";
    write_toc(&mut source, &epub.toc, &targets, 0, settings.toc_depth.unwrap_or(usize::MAX));

    let mut images = Images::default();
    let mut sheets = HashMap::new();
    for (chapter, html) in epub.chapters.iter().zip(&docs) {
        let mut converter = Converter {
            epub,
            path: &chapter.path,
            props: chapter_styles(epub, chapter, html, &mut sheets),
            targets: &targets,
            images: &mut images,
            area,
            out: String::new(),
            pending: vec![],
            placed: HashSet::new(),
            in_link: 0,
            at_space: true,
            has_text: false,
            pictures: 0,
        };
        converter.chapter(html);
        source += "#pagebreak(weak: true)\n";
        source += &converter.out;
    }
    Ok(Converted { source, images: images.files })
}

fn header(epub: &Epub, s: &TypesetSettings, cjk: Option<&str>) -> Result<String, String> {
    let (width, height) = s.page_pt()?;
    let sides = if s.mirror_margins { ("inside", "outside") } else { ("left", "right") };
    let quote = |text: &str| format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""));
    let font = match cjk {
        // Let the CJK font own shared punctuation such as “ ” and …, which
        // Latin fonts draw at the wrong width.
        Some(cjk) => format!("((name: {}, covers: \"latin-in-cjk\"), {})", quote(&s.font_family), quote(cjk)),
        None => format!("({},)", quote(&s.font_family)),
    };
    let mut out = String::new();
    let _ = write!(
        out,
        "#set document(title: {title}, author: {author})\n\
         #let para-indent = {indent}\n\
         #let line-gap = {gap}em\n\
         #let folio-style = {folio}\n\
         #set text(font: {font}, size: {size}pt, lang: {lang}, number-type: \"lining\", top-edge: 0.8em, bottom-edge: -0.2em)\n\
         #set par(leading: line-gap, spacing: line-gap, justify: {justify})\n\
         #set block(spacing: line-gap)\n\
         #set smartquote(enabled: false)\n\
         #set table(stroke: none, inset: 2pt)\n\
         #set page(width: {width}pt, height: {height}pt, margin: (top: {top}in, bottom: {bottom}in, {a}: {left}in, {b}: {right}in), header-ascent: 0pt, footer-descent: 0pt",
        title = quote(&epub.title),
        author = quote(&epub.author),
        indent = if s.paragraph_indent { "1.3em" } else { "0pt" },
        gap = ((s.line_height - 1.0) * 1000.0).round() / 1000.0,
        folio = quote(s.number_pattern().unwrap_or("1")),
        size = s.font_size,
        lang = quote(&language(&epub.language)),
        justify = s.justify,
        top = s.margin_top,
        bottom = s.margin_bottom,
        left = s.margin_left,
        right = s.margin_right,
        a = sides.0,
        b = sides.1,
    );
    if let (Some(pattern), Some((edge, side))) = (s.number_pattern(), s.page_number_position.split_once('-')) {
        let edge = if edge == "top" { "header" } else { "footer" };
        let side = if matches!(side, "left" | "right") { side } else { "center" };
        let _ = write!(
            out,
            ", {edge}: context align({side} + horizon, text(size: 0.85em, counter(page).display(\"{pattern}\")))"
        );
    }
    out += ")\n";
    Ok(out)
}

/// Typst wants a bare 2-3 letter code.
fn language(tag: &str) -> String {
    let code: String = tag.chars().take_while(char::is_ascii_alphabetic).collect::<String>().to_ascii_lowercase();
    if (2..=3).contains(&code.len()) { code } else { "en".into() }
}

/// Every place a link or contents entry points at, and that exists.
fn find_targets(epub: &Epub, docs: &[Html]) -> HashSet<String> {
    let mut exists: HashSet<String> = HashSet::new();
    let mut wanted: HashSet<String> = HashSet::new();
    let link = Selector::parse("a[href]").expect("valid selector");
    for (chapter, html) in epub.chapters.iter().zip(docs) {
        exists.insert(chapter.path.clone());
        for element in html.root_element().descendent_elements() {
            for id in ids(element) {
                exists.insert(format!("{}#{id}", chapter.path));
            }
        }
        for a in html.select(&link) {
            let href = a.value().attr("href").unwrap_or_default();
            if !is_external(href) {
                wanted.insert(resolve(&chapter.path, href));
            }
        }
    }
    fn walk(entries: &[TocEntry], wanted: &mut HashSet<String>) {
        for entry in entries {
            wanted.insert(entry.href.clone());
            walk(&entry.children, wanted);
        }
    }
    walk(&epub.toc, &mut wanted);
    // A link to a missing fragment still goes to the right chapter.
    let chapters = wanted.iter().filter_map(|w| w.split_once('#')).map(|(file, _)| file.to_string());
    let wanted: HashSet<String> = chapters.chain(wanted.iter().cloned()).collect();
    exists.retain(|target| wanted.contains(target));
    exists
}

fn ids(element: ElementRef<'_>) -> impl Iterator<Item = &str> {
    let name = (element.value().name() == "a").then(|| element.value().attr("name")).flatten();
    let id = element.value().attr("id");
    id.into_iter().chain(name.filter(move |n| Some(*n) != id))
}

fn find_target<'a>(targets: &HashSet<String>, href: &'a str) -> Option<&'a str> {
    let file = href.split_once('#').map_or(href, |(file, _)| file);
    [href, file].into_iter().find(|t| targets.contains(*t))
}

fn write_toc(out: &mut String, entries: &[TocEntry], targets: &HashSet<String>, depth: usize, max: usize) {
    if depth >= max {
        return;
    }
    for entry in entries {
        let target = find_target(targets, &entry.href).map_or("none".into(), string);
        let _ = write!(out, "#toc-entry({depth}, {target})[");
        escape_into(out, &entry.title);
        out.push_str("]\n");
        write_toc(out, &entry.children, targets, depth + 1, max);
    }
}

fn chapter_styles(
    epub: &Epub,
    chapter: &Chapter,
    html: &Html,
    sheets: &mut HashMap<String, String>,
) -> HashMap<NodeId, Props> {
    let mut rules = vec![];
    let sources = Selector::parse("link[href], style").expect("valid selector");
    for element in html.select(&sources) {
        if element.value().name() == "style" {
            parse_sheet(&element.text().collect::<String>(), &mut rules);
        } else if element.value().attr("rel").is_some_and(|r| r.eq_ignore_ascii_case("stylesheet")) {
            let path = resolve(&chapter.path, element.value().attr("href").unwrap_or_default());
            let css = sheets.entry(path.clone()).or_insert_with(|| epub.text(&path).unwrap_or_default());
            parse_sheet(css, &mut rules);
        }
    }
    cascade(html, &mut rules)
}

#[derive(Default)]
struct Images {
    names: HashMap<String, Option<Picture>>,
    files: HashMap<String, Vec<u8>>,
}

#[derive(Clone)]
struct Picture {
    name: String,
    /// CSS pixels.
    width: f64,
    height: f64,
}

impl Images {
    fn add(&mut self, key: &str, data: &[u8]) -> Option<Picture> {
        if let Some(known) = self.names.get(key) {
            return known.clone();
        }
        let picture = crate::compile::image_size(data).map(|(extension, width, height)| {
            let name = format!("{}.{extension}", self.files.len());
            self.files.insert(name.clone(), data.to_vec());
            Picture { name, width, height }
        });
        self.names.insert(key.to_string(), picture.clone());
        picture
    }
}

/// Inherited text style.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Style {
    italic: bool,
    bold: bool,
    small_caps: bool,
    align: Align,
}

const PLAIN: Style = Style { italic: false, bold: false, small_caps: false, align: Align::Start };

#[derive(Clone, Copy)]
struct Context {
    style: Style,
    /// Inside a list item or table cell, where paragraphs aren't indented.
    nested: bool,
    /// Width available to images, in points.
    width: f64,
}

struct Converter<'a> {
    epub: &'a Epub,
    path: &'a str,
    props: HashMap<NodeId, Props>,
    targets: &'a HashSet<String>,
    images: &'a mut Images,
    area: (f64, f64),
    out: String,
    /// Link targets waiting for the next visible content, so that they land
    /// on its page and not the one before.
    pending: Vec<String>,
    /// Targets already claimed; a label may only occur once.
    placed: HashSet<String>,
    /// How many links we're inside. Typst drops the body of a link it can't
    /// resolve yet, so an anchor inside one could never be found.
    in_link: usize,
    at_space: bool,
    /// Whether the paragraph being written has any text, and how many images.
    has_text: bool,
    pictures: usize,
}

impl<'a> Converter<'a> {
    fn chapter(&mut self, html: &Html) {
        let body = Selector::parse("body").expect("valid selector");
        let body = html.select(&body).next().unwrap_or_else(|| html.root_element());
        self.target(self.path.to_string());
        let context = Context { style: PLAIN, nested: false, width: self.area.0 };
        self.element_ids(body);
        let context = Context { style: self.style(body, context.style), ..context };
        self.blocks(body, context);
        let anchors = self.take_anchors();
        self.out.push_str(&anchors);
    }

    fn target(&mut self, target: String) {
        if self.targets.contains(&target) && self.placed.insert(target.clone()) {
            self.pending.push(target);
        }
    }

    fn element_ids(&mut self, element: ElementRef) {
        for id in ids(element) {
            self.target(format!("{}#{id}", self.path));
        }
    }

    /// Collect targets from content that won't itself be written.
    fn skipped_ids(&mut self, element: ElementRef) {
        self.element_ids(element);
        for child in element.descendent_elements() {
            self.element_ids(child);
        }
    }

    fn take_anchors(&mut self) -> String {
        self.pending.drain(..).map(|t| format!("#anchor({});", string(&t))).collect()
    }

    fn declared(&self, element: ElementRef) -> Props {
        let mut props = self.props.get(&element.id()).copied().unwrap_or_default();
        if let Some(inline) = element.value().attr("style") {
            props.merge(&Props::parse(inline));
        }
        props
    }

    fn style(&self, element: ElementRef, inherited: Style) -> Style {
        let mut style = inherited;
        match element.value().name() {
            "em" | "i" | "cite" | "dfn" | "var" | "address" => style.italic = true,
            "b" | "strong" | "th" => style.bold = true,
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => style.bold = true,
            "center" => style.align = Align::Center,
            _ => {}
        }
        let props = self.declared(element);
        style.italic = props.italic.unwrap_or(style.italic);
        style.bold = props.bold.unwrap_or(style.bold);
        style.small_caps = props.small_caps.unwrap_or(style.small_caps);
        style.align = props.align.or(align_attribute(element)).unwrap_or(style.align);
        style
    }

    fn hidden(&self, element: ElementRef) -> bool {
        matches!(
            element.value().name(),
            "script" | "style" | "head" | "template" | "noscript" | "audio" | "video" | "iframe" | "object" | "rp"
        ) || element.value().attr("hidden").is_some()
            || self.declared(element).hidden == Some(true)
    }

    // ---- Blocks ----

    fn blocks(&mut self, parent: ElementRef<'_>, context: Context) {
        let mut run: Vec<NodeRef<Node>> = vec![];
        for child in parent.children() {
            match ElementRef::wrap(child) {
                Some(element) if self.hidden(element) => self.skipped_ids(element),
                Some(element) if is_block(element) => {
                    self.paragraph(&run, false, context);
                    run.clear();
                    self.block(element, context);
                }
                _ => run.push(child),
            }
        }
        self.paragraph(&run, false, context);
    }

    fn block(&mut self, element: ElementRef<'_>, outer: Context) {
        let context = Context { style: self.style(element, outer.style), ..outer };
        if self.declared(element).break_before == Some(true) && !outer.nested {
            self.out.push_str("#pagebreak(weak: true)\n");
        }
        self.element_ids(element);
        let name = element.value().name();
        match name {
            "p" => {
                if element.child_elements().any(is_block) {
                    self.blocks(element, context);
                } else {
                    let indent = !context.nested && !opens_section(element);
                    self.paragraph(&element.children().collect::<Vec<_>>(), indent, context);
                }
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => self.heading(element, context),
            "blockquote" => {
                let width = context.width - 4.0 * 10.0;
                self.wrapped("#quoted[", "]\n", |c| c.blocks(element, Context { width, ..context }));
            }
            "ul" | "ol" => self.list(element, context),
            "dd" => self.wrapped("#pad(left: 2em)[", "]\n", |c| c.blocks(element, context)),
            "hr" => self.out.push_str("#rule\n"),
            "pre" => self.preformatted(element),
            "table" => self.table(element, context),
            _ => self.blocks(element, context),
        }
    }

    /// Write `body` between `open` and `close`, or nothing if it is empty.
    fn wrapped(&mut self, open: &str, close: &str, body: impl FnOnce(&mut Self)) {
        let start = self.out.len();
        self.out.push_str(open);
        let inner = self.out.len();
        body(self);
        if self.out[inner..].trim().is_empty() {
            self.out.truncate(start);
        } else {
            self.out.push_str(close);
        }
    }

    /// Render an inline run to a string, without touching the output.
    fn inline_text(&mut self, nodes: &[NodeRef<Node>], ambient: Style, context: Context) -> String {
        let outer = std::mem::take(&mut self.out);
        self.at_space = true;
        self.has_text = false;
        self.pictures = 0;
        self.styled(ambient, context.style, |c| {
            for node in nodes {
                c.inline(*node, context);
            }
        });
        std::mem::replace(&mut self.out, outer)
    }

    fn paragraph(&mut self, nodes: &[NodeRef<Node>], indent: bool, context: Context) {
        if nodes.is_empty() {
            return;
        }
        let nodes = trim_breaks(nodes);
        let text = self.inline_text(nodes, PLAIN, context);
        if !self.has_text && self.pictures == 0 {
            // An empty <p><br/></p> is a deliberate gap between scenes.
            if nodes.iter().any(|n| n.value().as_element().is_some_and(|e| e.name() == "br")) {
                self.out.push_str("#p[~]\n");
            }
            return; // any anchors inside went to `pending`
        }
        if !self.has_text && self.pictures == 1 {
            // A lone image is a figure, not a tall line of text.
            let anchors = self.take_anchors();
            let _ = writeln!(self.out, "#picture[{anchors}{text}]");
            return;
        }
        let anchors = self.take_anchors();
        let align = match context.style.align {
            Align::Start => None,
            Align::Center => Some("center"),
            Align::End => Some("right"),
        };
        if let Some(align) = align {
            let _ = write!(self.out, "#align({align})[");
        }
        let indent = if indent && align.is_none() { "" } else { "(indent: false)" };
        let _ = write!(self.out, "#p{indent}[{anchors}{text}]");
        self.out.push_str(if align.is_some() { "]\n" } else { "\n" });
    }

    fn heading(&mut self, element: ElementRef, context: Context) {
        let ambient = Style { bold: true, ..PLAIN };
        let nodes: Vec<_> = element.children().collect();
        let text = self.inline_text(trim_breaks(&nodes), ambient, context);
        if !self.has_text && self.pictures == 0 {
            return;
        }
        let anchors = self.take_anchors();
        let level = &element.value().name()[1..];
        let heading = format!("#heading(level: {level})[{anchors}{text}]");
        let _ = match context.style.align {
            Align::Start => writeln!(self.out, "{heading}"),
            Align::Center => writeln!(self.out, "#align(center)[{heading}]"),
            Align::End => writeln!(self.out, "#align(right)[{heading}]"),
        };
    }

    fn list(&mut self, list: ElementRef<'_>, context: Context) {
        let ordered = list.value().name() == "ol";
        let plain = self.declared(list).plain_list == Some(true);
        let item_context = Context { nested: true, width: context.width - 24.0, ..context };
        let mut items = vec![];
        for item in list.child_elements() {
            if self.hidden(item) {
                self.skipped_ids(item);
                continue;
            }
            self.element_ids(item);
            let item_context = Context { style: self.style(item, context.style), ..item_context };
            let outer = std::mem::take(&mut self.out);
            if is_block(item) && item.value().name() != "li" {
                self.block(item, item_context); // stray nested list
            } else {
                self.blocks(item, item_context);
            }
            items.push(std::mem::replace(&mut self.out, outer));
        }
        if items.is_empty() {
            return;
        }
        self.out.push_str("#listing[");
        if plain {
            for item in &items {
                let _ = write!(self.out, "#block[{item}]");
            }
        } else {
            if ordered {
                let style = match list.value().attr("type") {
                    Some("a") => "a.",
                    Some("A") => "A.",
                    Some("i") => "i.",
                    Some("I") => "I.",
                    _ => "1.",
                };
                let start = list.value().attr("start").and_then(|s| s.trim().parse::<u32>().ok()).unwrap_or(1);
                let _ = write!(self.out, "#enum(numbering: \"{style}\", start: {start}, ");
            } else {
                self.out.push_str("#list(");
            }
            for item in &items {
                let _ = write!(self.out, "[{item}],");
            }
            self.out.push(')');
        }
        self.out.push_str("]\n");
    }

    fn preformatted(&mut self, element: ElementRef) {
        let text: String = element.text().collect();
        let text = text.trim_matches('\n');
        if text.trim().is_empty() {
            return;
        }
        let anchors = self.take_anchors();
        let _ = write!(self.out, "#listing[#p(indent: false)[{anchors}#code[");
        for (i, line) in text.lines().enumerate() {
            if i > 0 {
                self.out.push_str("#linebreak();");
            }
            escape_into(&mut self.out, &line.replace('\t', "    ").replace(' ', "\u{a0}"));
        }
        self.out.push_str("]]]\n");
    }

    fn table(&mut self, table: ElementRef<'_>, context: Context) {
        // Rows of this table only, not of tables nested in its cells.
        let mut rows: Vec<ElementRef> = vec![];
        for child in table.child_elements() {
            match child.value().name() {
                "tr" => rows.push(child),
                "thead" | "tbody" | "tfoot" => {
                    self.element_ids(child);
                    rows.extend(child.child_elements().filter(|e| e.value().name() == "tr"));
                }
                "caption" => self.block(child, context),
                _ => self.skipped_ids(child),
            }
        }
        let span = |cell: ElementRef, name| {
            cell.value().attr(name).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(1).clamp(1, 100)
        };
        // Place every cell explicitly: real tables have ragged rows and
        // overlapping spans, which Typst would reject.
        let mut taken: HashSet<(usize, usize)> = HashSet::new();
        let mut cells = vec![];
        let mut columns = 0;
        for (y, row) in rows.iter().enumerate() {
            self.element_ids(*row);
            let mut x = 0;
            for cell in row.child_elements().filter(|e| matches!(e.value().name(), "td" | "th")) {
                while taken.contains(&(x, y)) {
                    x += 1;
                }
                let height = span(cell, "rowspan").min(rows.len() - y);
                let wanted = span(cell, "colspan");
                let width = (1..=wanted).take_while(|w| !taken.contains(&(x + w - 1, y))).count().max(1);
                taken.extend((x..x + width).flat_map(|x| (y..y + height).map(move |y| (x, y))));
                cells.push((*row, cell, x, y, width, height));
                x += width;
                columns = columns.max(x);
            }
        }
        if cells.is_empty() {
            return;
        }
        let _ = write!(self.out, "#listing[#table(columns: {columns}, ");
        for (row, cell, x, y, width, height) in cells {
            let style = self.style(cell, self.style(row, context.style));
            let available = context.width * width as f64 / columns as f64 - 4.0;
            let _ = write!(self.out, "table.cell(x: {x}, y: {y}, colspan: {width}, rowspan: {height})[");
            self.element_ids(cell);
            self.blocks(cell, Context { style, nested: true, width: available });
            self.out.push_str("],");
        }
        self.out.push_str(")]\n");
    }

    // ---- Inline ----

    /// Run `body` wrapped in whatever takes the text from `from` to `to`.
    fn styled(&mut self, from: Style, to: Style, body: impl FnOnce(&mut Self)) {
        let mut args = String::new();
        for (name, before, after) in [
            ("italic", from.italic, to.italic),
            ("bold", from.bold, to.bold),
            ("caps", from.small_caps, to.small_caps),
        ] {
            if before != after {
                let _ = write!(args, "{name}: {after}, ");
            }
        }
        if args.is_empty() {
            return body(self);
        }
        self.wrapped(&format!("#styled({args})["), "];", body);
    }

    fn inline(&mut self, node: NodeRef<'_, Node>, context: Context) {
        if let Node::Text(text) = node.value() {
            return self.text(text);
        }
        let Some(element) = ElementRef::wrap(node) else { return };
        if self.hidden(element) {
            return self.skipped_ids(element);
        }
        self.element_ids(element);
        let style = self.style(element, context.style);
        let inner = Context { style, ..context };
        let name = element.value().name();
        let shift = self.declared(element).shift;
        match name {
            "br" => {
                self.out.push_str("#linebreak();");
                self.at_space = true;
            }
            "wbr" => self.out.push('\u{200b}'),
            "img" | "svg" => self.image(element, context),
            "ruby" => self.ruby(element, inner),
            _ => {
                let (open, close) = match name {
                    "sup" => ("#super[", "];"),
                    "sub" => ("#sub[", "];"),
                    "a" if shift.is_none() => ("", ""),
                    "code" | "tt" | "kbd" | "samp" => ("#code[", "];"),
                    "small" => ("#text(size: 0.85em)[", "];"),
                    "big" => ("#text(size: 1.2em)[", "];"),
                    "u" | "ins" => ("#underline[", "];"),
                    "s" | "strike" | "del" => ("#strike[", "];"),
                    "q" => ("“", "”"),
                    _ => match shift {
                        Some(Shift::Super) => ("#super[", "];"),
                        Some(Shift::Sub) => ("#sub[", "];"),
                        None => ("", ""),
                    },
                };
                let link = if name == "a" { self.link(element) } else { None };
                if link.is_some() || !open.is_empty() {
                    // Anchors go before the wrapper, never inside: see
                    // `in_link`. Typst also flattens superscripts to use the
                    // font's own glyphs, which would drop them.
                    self.skipped_ids(element);
                    if self.in_link == 0 {
                        let anchors = self.take_anchors();
                        self.out.push_str(&anchors);
                    }
                }
                let linked = usize::from(link.is_some());
                self.in_link += linked;
                self.wrapped(link.as_deref().unwrap_or(""), if link.is_some() { "];" } else { "" }, |c| {
                    c.wrapped(open, close, |c| {
                        c.styled(context.style, style, |c| {
                            for child in element.children() {
                                c.inline(child, inner);
                            }
                        })
                    })
                });
                self.in_link -= linked;
            }
        }
    }

    fn link(&self, element: ElementRef) -> Option<String> {
        let href = element.value().attr("href")?.trim();
        if is_external(href) {
            return ["http://", "https://", "mailto:"]
                .iter()
                .any(|scheme| href.starts_with(scheme))
                .then(|| format!("#link({})[", string(href)));
        }
        let href = resolve(self.path, href);
        find_target(self.targets, &href).map(|t| format!("#goto({})[", string(t)))
    }

    fn text(&mut self, text: &str) {
        let mut chars = text.chars().peekable();
        let mut plain = String::with_capacity(text.len());
        while let Some(c) = chars.next() {
            if c.is_ascii_whitespace() {
                let mut newline = c == '\n';
                while let Some(next) = chars.next_if(char::is_ascii_whitespace) {
                    newline |= next == '\n';
                }
                let last = plain.chars().last().or_else(|| self.out.chars().last());
                // A source line break between CJK characters isn't a space.
                let joins = newline && last.is_some_and(is_cjk) && chars.peek().copied().is_some_and(is_cjk);
                if !self.at_space && !joins {
                    plain.push(' ');
                    self.at_space = true;
                }
            } else {
                plain.push(c);
                self.at_space = false;
                self.has_text = true;
            }
        }
        if !plain.is_empty() {
            self.flush_anchors();
            escape_into(&mut self.out, &plain);
        }
    }

    /// Put targets found mid-paragraph right where they are.
    fn flush_anchors(&mut self) {
        if !self.pending.is_empty() && self.has_text && self.in_link == 0 {
            let anchors = self.take_anchors();
            self.out.push_str(&anchors);
        }
    }

    fn ruby(&mut self, element: ElementRef<'_>, context: Context) {
        let mut base = String::new();
        for child in element.children() {
            let is_rt = child.value().as_element().is_some_and(|e| e.name() == "rt");
            let outer = std::mem::take(&mut self.out);
            self.at_space = true;
            self.inline(child, context);
            let part = std::mem::replace(&mut self.out, outer);
            if is_rt {
                let _ = write!(self.out, "#ruby([{base}], [{part}]);");
                base.clear();
            } else {
                base += part.trim_end();
            }
        }
        self.out.push_str(&base);
        self.at_space = false;
    }

    fn image(&mut self, element: ElementRef<'_>, context: Context) {
        let mut fill = false;
        let picture = if element.value().name() == "svg" {
            let inner = element.descendent_elements().find(|e| e.value().name() == "image");
            if let Some(inner) = inner {
                // The usual cover page: an SVG wrapper stretching one bitmap.
                fill = true;
                let href = inner.value().attrs.iter().find(|(name, _)| &*name.local == "href").map(|(_, v)| v.to_string());
                href.and_then(|h| self.file_image(&h))
            } else {
                let mut svg = element.html();
                if !svg.contains("xmlns=") {
                    svg = svg.replacen("<svg", "<svg xmlns=\"http://www.w3.org/2000/svg\"", 1);
                }
                let key = format!("{}:{:?}", self.path, element.id());
                self.images.add(&key, svg.as_bytes())
            }
        } else {
            element.value().attr("src").and_then(|src| self.file_image(src))
        };
        let Some(picture) = picture else {
            // Keep whatever the author wrote for readers who can't see it.
            if let Some(alt) = element.value().attr("alt").filter(|a| !a.trim().is_empty()) {
                self.text(&format!("[{}]", alt.trim()));
            }
            return;
        };
        // Natural size at 96 dpi, shrunk to fit the column and the page.
        let natural = if fill { f64::INFINITY } else { picture.width * 0.75 };
        let tallest = (self.area.1 - 4.0) * picture.width / picture.height;
        let width = natural.min(context.width).min(tallest).max(1.0);
        let _ = write!(self.out, "#box(image(\"{}\", width: {width:.2}pt));", picture.name);
        self.pictures += 1;
        self.at_space = false;
    }

    fn file_image(&mut self, src: &str) -> Option<Picture> {
        if is_external(src) {
            return None;
        }
        let path = resolve(self.path, src);
        let data = self.epub.file(&path)?;
        self.images.add(&path, data)
    }
}

fn align_attribute(element: ElementRef) -> Option<Align> {
    match element.value().attr("align")?.to_ascii_lowercase().as_str() {
        "center" | "middle" => Some(Align::Center),
        "right" => Some(Align::End),
        "left" | "justify" => Some(Align::Start),
        _ => None,
    }
}

/// The first paragraph of a chapter, or after a heading, isn't indented.
fn opens_section(p: ElementRef) -> bool {
    match p.prev_siblings().find_map(ElementRef::wrap) {
        Some(previous) => matches!(previous.value().name(), "h1" | "h2" | "h3" | "h4"),
        None => p.parent().and_then(ElementRef::wrap).is_some_and(|e| e.value().name() == "body"),
    }
}

fn trim_breaks<'a, 'b>(nodes: &'b [NodeRef<'a, Node>]) -> &'b [NodeRef<'a, Node>] {
    let mut end = nodes.len();
    while end > 1 {
        match nodes[end - 1].value() {
            Node::Text(t) if t.trim_matches(|c: char| c.is_ascii_whitespace()).is_empty() => end -= 1,
            Node::Element(e) if e.name() == "br" => end -= 1,
            _ => break,
        }
    }
    // Keep a run made only of breaks recognisable as one.
    if end == 1 && nodes[0].value().as_text().is_some_and(|t| t.trim().is_empty()) { nodes } else { &nodes[..end] }
}

fn is_block(element: ElementRef) -> bool {
    const BLOCK: &[&str] = &[
        "address", "article", "aside", "blockquote", "center", "dd", "details", "dir", "div", "dl", "dt", "fieldset",
        "figcaption", "figure", "footer", "form", "h1", "h2", "h3", "h4", "h5", "h6", "header", "hgroup", "hr", "li",
        "main", "menu", "nav", "ol", "p", "pre", "section", "summary", "table", "ul", "caption",
    ];
    BLOCK.contains(&element.value().name())
        // An inline wrapper around blocks, e.g. <a><p>...</p></a>.
        || (element.value().name() != "svg" && element.child_elements().any(is_block))
}

pub fn is_cjk(c: char) -> bool {
    matches!(c, '\u{2E80}'..='\u{9FFF}' | '\u{AC00}'..='\u{D7AF}' | '\u{F900}'..='\u{FAFF}'
        | '\u{FE30}'..='\u{FE4F}' | '\u{FF00}'..='\u{FFEF}' | '\u{20000}'..='\u{3FFFF}')
}

fn string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Append text so that Typst reads it literally.
fn escape_into(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '\\' | '#' | '[' | ']' | '*' | '_' | '`' | '$' | '<' | '>' | '@' | '=' | '-' | '+' | '/' | '~' | '\''
            | '"' | '.' | ':' => {
                out.push('\\');
                out.push(c);
            }
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
}
