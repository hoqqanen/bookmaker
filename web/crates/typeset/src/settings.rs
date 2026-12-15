use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TypesetSettings {
    pub page_size: String,
    pub font_family: String,
    /// Points.
    pub font_size: f64,
    /// Multiple of the font size.
    pub line_height: f64,
    /// Inches.
    pub margin_top: f64,
    pub margin_bottom: f64,
    pub margin_left: f64,
    pub margin_right: f64,
    /// Swap left and right on even pages, for an inside/outside gutter.
    pub mirror_margins: bool,
    pub justify: bool,
    pub paragraph_indent: bool,
    pub page_number_style: String,
    pub page_number_position: String,
    pub toc_title: String,
    /// Deepest contents level to list; `None` lists them all.
    pub toc_depth: Option<usize>,
    pub title_page: bool,
}

impl Default for TypesetSettings {
    fn default() -> Self {
        Self {
            page_size: "a5".into(),
            font_family: "Baskervville".into(),
            font_size: 10.5,
            line_height: 1.2,
            margin_top: 0.6,
            margin_bottom: 0.6,
            margin_left: 0.6,
            margin_right: 0.6,
            mirror_margins: false,
            justify: false,
            paragraph_indent: true,
            page_number_style: "decimal".into(),
            page_number_position: "bottom-center".into(),
            toc_title: "Contents".into(),
            toc_depth: None,
            title_page: true,
        }
    }
}

impl TypesetSettings {
    /// Page (width, height) in points.
    pub fn page_pt(&self) -> Result<(f64, f64), String> {
        let mm = |w: f64, h: f64| (w * 72.0 / 25.4, h * 72.0 / 25.4);
        Ok(match self.page_size.as_str() {
            "6x9" => (432.0, 648.0),
            "5x8" => (360.0, 576.0),
            "5.5x8.5" => (396.0, 612.0),
            "a4" => mm(210.0, 297.0),
            "a5" => mm(148.0, 210.0),
            "letter" => (612.0, 792.0),
            other => return Err(format!("Unknown page size “{other}”.")),
        })
    }

    /// Text area (width, height) in points.
    pub fn text_area_pt(&self) -> Result<(f64, f64), String> {
        let (w, h) = self.page_pt()?;
        let area = (
            w - (self.margin_left + self.margin_right) * 72.0,
            h - (self.margin_top + self.margin_bottom) * 72.0,
        );
        if area.0 < 36.0 || area.1 < 72.0 {
            return Err("The margins leave no room for text.".into());
        }
        if !(1.0..=200.0).contains(&self.font_size) || !(0.5..=10.0).contains(&self.line_height) {
            return Err("The font size or line height is out of range.".into());
        }
        Ok(area)
    }

    /// Typst numbering pattern, or `None` when pages aren't numbered.
    pub fn number_pattern(&self) -> Option<&'static str> {
        Some(match self.page_number_style.as_str() {
            "decimal-leading-zero" => "01",
            "lower-roman" => "i",
            "upper-roman" => "I",
            "lower-alpha" => "a",
            "upper-alpha" => "A",
            "none" => return None,
            _ => "1",
        })
    }
}
