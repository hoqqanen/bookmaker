// Helpers the converter's output calls. Page geometry and typography are set
// by the generated header that precedes this.

#let p(body, indent: true) = par(
  first-line-indent: (amount: if indent { para-indent } else { 0pt }, all: true),
  body,
)
#let anchor(name) = [#metadata(none)#label(name)]
// Links render as plain text until their target exists. Typst drops the body
// of a link it can't resolve, so a target inside that body would never appear.
#let resolved(name) = query(label(name)).len() > 0
#let goto(name, body) = context if resolved(name) { link(label(name), body) } else { body }
#let styled(italic: auto, bold: auto, caps: auto, body) = {
  set text(style: if italic { "italic" } else { "normal" }) if italic != auto
  set text(weight: if bold { "bold" } else { "regular" }) if bold != auto
  if caps == true { smallcaps(body) } else { body }
}
#let code(body) = text(font: "DejaVu Sans Mono", size: 0.8em, body)
#let quoted(body) = block(above: 1em, below: 1em, inset: (x: 2em), body)
#let listing(body) = block(above: 1em, below: 1em, body)
#let rule = align(center, block(above: 1.5em, below: 1.5em, line(length: 30%, stroke: 0.5pt)))
#let picture(body) = align(center, block(above: 1em, below: 1em, sticky: true, par(first-line-indent: 0pt, body)))
#let ruby(base, over) = box(context {
  let over = text(size: 0.5em, over)
  place(top + center, dy: -0.55em, box(width: measure(over).width, over))
  base
})

#let folio(target) = context if resolved(target) { numbering(folio-style, counter(page).at(label(target)).first()) }
#let toc-entry(depth, target, title) = block(
  above: 0.35em + line-gap,
  below: 0.35em + line-gap,
  inset: (left: 1.2em * depth),
  {
    set par(first-line-indent: 0pt, justify: false)
    if target == none { strong(title) } else {
      goto(target, grid(
        columns: (1fr, auto),
        column-gutter: 0.35em,
        align: (left, right + bottom),
        title + h(0.35em) + box(width: 1fr, text(fill: luma(50%), repeat(gap: 0.2em)[.])),
        folio(target),
      ))
    }
  },
)

#show heading: set block(above: 1.2em, below: 0.6em, sticky: true)
#show heading: set par(first-line-indent: 0pt, justify: false)
#show heading: set text(weight: "bold", hyphenate: false)
#show heading.where(level: 1): set text(size: 1.5em)
#show heading.where(level: 2): set text(size: 1.5em)
#show heading.where(level: 3): set text(size: 1.17em)
#show heading.where(level: 4): set text(size: 1em)
#show heading.where(level: 5): set text(size: 0.83em)
#show heading.where(level: 6): set text(size: 0.67em)
