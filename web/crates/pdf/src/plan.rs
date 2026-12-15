//! Booklet planning: how a flat run of pages is split into signatures, and
//! which page lands where on each sheet. Pure arithmetic, no PDF involved.

use serde::{Deserialize, Serialize};

const MM_TO_PT: f64 = 72.0 / 25.4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SheetSize {
    A3,
    A4,
    A5,
    Letter,
    Legal,
}

impl SheetSize {
    /// Landscape (width, height) in points.
    pub fn landscape_pt(self) -> (f64, f64) {
        let (w, h) = match self {
            SheetSize::A3 => (297.0, 420.0),
            SheetSize::A4 => (210.0, 297.0),
            SheetSize::A5 => (148.0, 210.0),
            SheetSize::Letter => (215.9, 279.4),
            SheetSize::Legal => (215.9, 355.6),
        };
        (h * MM_TO_PT, w * MM_TO_PT)
    }

    fn label(self) -> &'static str {
        match self {
            SheetSize::A3 => "A3",
            SheetSize::A4 => "A4",
            SheetSize::A5 => "A5",
            SheetSize::Letter => "LETTER",
            SheetSize::Legal => "LEGAL",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SheetOrder {
    /// Sheets come off the printer already nested, for printers that stack
    /// each new sheet on top of the last.
    #[default]
    InnermostFirst,
    OutermostFirst,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImposeSettings {
    pub sheet_size: SheetSize,
    /// Target number of physical sheets per signature (4 pages each).
    pub signature_size: usize,
    #[serde(default)]
    pub sheet_order: SheetOrder,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Signature {
    /// 0-indexed first page in the source document.
    pub start_page: usize,
    pub content_pages: usize,
    pub sheets: usize,
}

/// One printed side: the source pages in its left and right halves. `None`
/// is a blank.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Side {
    pub left: Option<usize>,
    pub right: Option<usize>,
}

/// Split `total` into as-equal-as-possible groups of at most `target`:
/// 22 at target 8 gives 8/7/7 rather than 8/8/6.
fn balanced(total: usize, target: usize) -> Vec<usize> {
    if total == 0 {
        return vec![];
    }
    let groups = total.div_ceil(target.max(1));
    let (base, extra) = (total / groups, total % groups);
    (0..groups).map(|i| base + usize::from(i < extra)).collect()
}

/// Signatures are balanced in whole sheets. Any shortfall is padded with
/// blanks at the very end, so only the last signature is ever padded.
pub fn plan_signatures(total_pages: usize, sheets_per_signature: usize) -> Vec<Signature> {
    let mut start_page = 0;
    balanced(total_pages.div_ceil(4), sheets_per_signature)
        .into_iter()
        .map(|sheets| {
            let content_pages = (sheets * 4).min(total_pages - start_page);
            let sig = Signature { start_page, content_pages, sheets };
            start_page += content_pages;
            sig
        })
        .collect()
}

/// The signature's printed sides, in print order.
pub fn layout(sig: &Signature, order: SheetOrder) -> Vec<Side> {
    let n = sig.sheets * 4;
    let page = |i: usize| (i < sig.content_pages).then_some(sig.start_page + i);
    let mut sheets: Vec<[Side; 2]> = (0..sig.sheets)
        .map(|s| {
            let front = Side { left: page(n - 1 - 2 * s), right: page(2 * s) };
            let back = Side { left: page(1 + 2 * s), right: page(n - 2 - 2 * s) };
            // Back before front: the side order that keeps a short-edge-flip
            // duplex print physically correct.
            [back, front]
        })
        .collect();
    if order == SheetOrder::InnermostFirst {
        sheets.reverse();
    }
    sheets.into_flattened()
}

pub fn instructions(signatures: &[Signature], settings: &ImposeSettings) -> String {
    let order = match settings.sheet_order {
        SheetOrder::InnermostFirst => {
            "innermost sheet first, outermost sheet last, so sheets come off the \
             printer already nested for folding (assuming it stacks each new sheet on \
             top of the last)"
        }
        SheetOrder::OutermostFirst => "outermost sheet first, innermost sheet last",
    };
    let mut out = format!(
        "{} signature(s), imposed 2-up for double-sided {} sheets.\n\n\
         Printing:\n  \
         - Print double-sided at actual size (100%), flipping on the SHORT edge\n    \
           (sometimes called 'tumble' duplex). The sheets are landscape, and\n    \
           short-edge flip is what keeps front and back aligned once folded.\n  \
         - Sheet order within each signature is {order}.\n  \
         - Print the whole file as one job, then split the stack into the\n    \
           sheet counts listed below, in order, before folding.\n\n\
         Folding & binding:\n  \
         - Fold each signature's sheets in half together, nested, to form one block.\n  \
         - Stack the folded signatures in order and bind (glue or sew) along the fold.\n\n\
         Signatures:\n",
        signatures.len(),
        settings.sheet_size.label(),
    );
    let mut side = 1;
    for (i, sig) in signatures.iter().enumerate() {
        let last = side + sig.sheets * 2 - 1;
        let blanks = sig.sheets * 4 - sig.content_pages;
        out += &format!(
            "  - {:02}: PDF sides {side}-{last} ({} sheets), pages {}-{}",
            i + 1,
            sig.sheets,
            sig.start_page + 1,
            sig.start_page + sig.content_pages,
        );
        if blanks > 0 {
            out += &format!(" (+{blanks} blank at the end)");
        }
        out.push('\n');
        side = last + 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn balances_sheets() {
        assert_eq!(balanced(22, 8), [8, 7, 7]);
        assert_eq!(balanced(44, 8), [8, 8, 7, 7, 7, 7]);
        assert_eq!(balanced(0, 8), [0; 0]);
    }

    #[test]
    fn eight_page_signature() {
        let sigs = plan_signatures(8, 8);
        let s = |l: usize, r: usize| Side { left: Some(l - 1), right: Some(r - 1) };
        assert_eq!(layout(&sigs[0], SheetOrder::OutermostFirst), [s(2, 7), s(8, 1), s(4, 5), s(6, 3)]);
        assert_eq!(layout(&sigs[0], SheetOrder::InnermostFirst), [s(4, 5), s(6, 3), s(2, 7), s(8, 1)]);
    }

    /// Fold the sheets back up and check the book reads 1, 2, 3, ...
    #[test]
    fn folds_into_reading_order() {
        for total in 1..200 {
            for target in [1, 3, 8] {
                let mut read = vec![];
                for sig in plan_signatures(total, target) {
                    let sides = layout(&sig, SheetOrder::OutermostFirst);
                    let (mut head, mut tail) = (vec![], vec![]);
                    for sheet in sides.chunks(2) {
                        let (back, front) = (sheet[0], sheet[1]);
                        head.extend([front.right, back.left]);
                        tail.extend([front.left, back.right]);
                    }
                    tail.reverse();
                    read.extend(head.into_iter().chain(tail));
                }
                let expected: Vec<_> = (0..total.next_multiple_of(4)).map(|i| (i < total).then_some(i)).collect();
                assert_eq!(read, expected, "{total} pages at {target}");
            }
        }
    }
}
