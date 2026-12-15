//! The little CSS that carries meaning in a book: emphasis, alignment, small
//! caps, hidden text. Many EPUBs mark italics only with a class, so ignoring
//! their stylesheets would lose emphasis. Everything else (fonts, sizes,
//! margins, colours) is deliberately left to the user's own settings.

use std::collections::HashMap;

use scraper::{Html, Selector};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shift {
    Super,
    Sub,
}

/// Declared values; `None` means "not declared, inherit".
#[derive(Debug, Clone, Copy, Default)]
pub struct Props {
    pub italic: Option<bool>,
    pub bold: Option<bool>,
    pub small_caps: Option<bool>,
    pub align: Option<Align>,
    pub shift: Option<Shift>,
    pub hidden: Option<bool>,
    pub plain_list: Option<bool>,
    pub break_before: Option<bool>,
}

impl Props {
    pub fn merge(&mut self, other: &Props) {
        macro_rules! merge { ($($f:ident),*) => { $(if other.$f.is_some() { self.$f = other.$f; })* } }
        merge!(italic, bold, small_caps, align, shift, hidden, plain_list, break_before);
    }

    fn is_empty(&self) -> bool {
        self.italic.is_none()
            && self.bold.is_none()
            && self.small_caps.is_none()
            && self.align.is_none()
            && self.shift.is_none()
            && self.hidden.is_none()
            && self.plain_list.is_none()
            && self.break_before.is_none()
    }

    pub fn parse(declarations: &str) -> Props {
        let mut p = Props::default();
        for declaration in declarations.split(';') {
            let Some((name, value)) = declaration.split_once(':') else { continue };
            let value = value.trim().trim_end_matches("!important").trim().to_ascii_lowercase();
            match name.trim().to_ascii_lowercase().as_str() {
                "font-style" => match value.as_str() {
                    "italic" | "oblique" => p.italic = Some(true),
                    "normal" => p.italic = Some(false),
                    _ => {}
                },
                "font-weight" => match value.as_str() {
                    "bold" | "bolder" => p.bold = Some(true),
                    "normal" | "lighter" => p.bold = Some(false),
                    v => p.bold = v.parse::<u32>().ok().map(|w| w >= 600).or(p.bold),
                },
                "font-variant" | "font-variant-caps" => match value.as_str() {
                    "small-caps" | "all-small-caps" => p.small_caps = Some(true),
                    "normal" => p.small_caps = Some(false),
                    _ => {}
                },
                "text-align" => match value.as_str() {
                    "center" => p.align = Some(Align::Center),
                    "right" | "end" => p.align = Some(Align::End),
                    "left" | "start" | "justify" => p.align = Some(Align::Start),
                    _ => {}
                },
                "vertical-align" => match value.as_str() {
                    "super" => p.shift = Some(Shift::Super),
                    "sub" => p.shift = Some(Shift::Sub),
                    _ => {}
                },
                "display" => p.hidden = Some(value == "none"),
                "list-style" | "list-style-type" => p.plain_list = Some(value.split_whitespace().any(|v| v == "none")),
                "page-break-before" | "break-before" => {
                    p.break_before = Some(matches!(value.as_str(), "always" | "page" | "left" | "right" | "recto"))
                }
                _ => {}
            }
        }
        p
    }
}

pub struct Rule {
    selector: Selector,
    specificity: (usize, usize, usize),
    props: Props,
}

/// Parse the rules that set a property we honour. At-rules are skipped.
pub fn parse_sheet(css: &str, rules: &mut Vec<Rule>) {
    let mut css_clean = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        css_clean.push_str(&rest[..start]);
        rest = rest[start..].find("*/").map_or("", |end| &rest[start + end + 2..]);
    }
    css_clean.push_str(rest);

    let mut rest = css_clean.as_str();
    while let Some(stop) = rest.find(['{', ';']) {
        let prelude = rest[..stop].trim();
        if rest.as_bytes()[stop] == b';' {
            rest = &rest[stop + 1..]; // @import, @charset
            continue;
        }
        let mut depth = 0;
        let end = rest[stop..].char_indices().find_map(|(i, c)| {
            depth += match c {
                '{' => 1,
                '}' => -1,
                _ => 0,
            };
            (depth == 0).then_some(stop + i)
        });
        let end = end.unwrap_or(rest.len());
        let body = &rest[stop + 1..end];
        rest = rest.get(end + 1..).unwrap_or("");
        if prelude.starts_with('@') {
            continue;
        }
        let props = Props::parse(body);
        if props.is_empty() {
            continue;
        }
        for selector in prelude.split(',').map(str::trim) {
            // Generated content isn't rendered, so its styles must not leak
            // onto the element itself.
            if let Ok(parsed) = Selector::parse(selector)
                && !selector.contains("::")
            {
                rules.push(Rule { selector: parsed, specificity: specificity(selector), props });
            }
        }
    }
}

fn specificity(selector: &str) -> (usize, usize, usize) {
    let ids = selector.matches('#').count();
    let classes = selector.matches(['.', '[', ':']).count();
    let types = selector
        .split(|c: char| c.is_whitespace() || ">+~".contains(c))
        .filter(|part| part.starts_with(|c: char| c.is_ascii_alphabetic()))
        .count();
    (ids, classes, types)
}

/// The declared properties of every element some rule matches.
pub fn cascade(html: &Html, rules: &mut [Rule]) -> HashMap<ego_tree::NodeId, Props> {
    rules.sort_by_key(|r| r.specificity); // stable, so source order breaks ties
    let mut map: HashMap<ego_tree::NodeId, Props> = HashMap::new();
    for rule in rules.iter() {
        for element in html.select(&rule.selector) {
            map.entry(element.id()).or_default().merge(&rule.props);
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cascades_by_specificity() {
        let mut rules = vec![];
        parse_sheet(
            "@import 'x'; @media print { p { font-style: italic } } /* } */
             p.a { font-weight: 700; text-align: center } p { font-weight: normal; color: red } .x::before { font-style: italic }",
            &mut rules,
        );
        assert_eq!(rules.len(), 2);
        let html = Html::parse_document("<p class=a>x</p>");
        let map = cascade(&html, &mut rules);
        let p = html.select(&Selector::parse("p").unwrap()).next().unwrap();
        assert_eq!(map[&p.id()].bold, Some(true));
        assert_eq!(map[&p.id()].align, Some(Align::Center));
        assert_eq!(map[&p.id()].italic, None);
    }
}
