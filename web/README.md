# Bookmaker for the web

A browser rewrite of Bookmaker: drop in an EPUB or PDF and get a signature-imposed
PDF to print, fold and bind. Everything runs locally in WebAssembly. Books never
leave the browser, and are kept between visits in its storage (IndexedDB).

- **EPUB → book**: the EPUB's XHTML is translated to [Typst](https://typst.app)
  markup and laid out by Typst, compiled into the page. Typst replaces WeasyPrint,
  and handles the line breaking, widows and orphans, footers, and contents page numbers.
- **PDF → booklet**: pages are placed 2-up as form XObjects (`hayro-write`), so
  vector content stays vector and nothing is re-encoded.
- **Scan clean-up**: margin cropping and white balance (gray-world / white-patch),
  as in the Python `crop` and `whitebalance` commands.
- **Preview**: pages are rasterised by `hayro` in a worker; imposed sheets are
  shown front and back with the page numbers on each half.

## Build and run

Needs Rust with the `wasm32-unknown-unknown` target. `build.sh` installs the
matching `wasm-bindgen` into `.tools/` and downloads the fonts (pinned by checksum).

    ./build.sh
    python3 -m http.server -d dist 8000     # then open http://localhost:8000

`dist/` is static files only: host it anywhere. The typesetter is ~11 MB
gzipped and only loads when an EPUB is built. CJK fonts (8–12 MB each) load only
for books that need them.

There's also a native CLI over the same engine, for scripting and checking output:

    cargo run --release -p bookmaker-cli -- book book.epub out/ '{"fontSize": 11}'
    cargo run --release -p bookmaker-cli -- impose scan.pdf out.pdf '{"sheetSize": "letter"}'

## Layout

    crates/pdf       plan.rs (signature arithmetic), impose.rs, adjust.rs, render.rs
    crates/typeset   epub.rs (OPF, nav/NCX), style.rs (the CSS subset honoured),
                     convert.rs (XHTML → Typst), prelude.typ, compile.rs
    crates/cli       native command line
    site/            the app: plain ES modules, no bundler

## Publishing

The live site is GitHub Pages, serving `docs/` on `main`. To update it:

    ./publish-pages.sh    # builds, then replaces ../docs
    git add ../docs && git commit -m "Update site" && git push

The sidebar shows the build's version (a content hash and build time); once it
matches what `publish-pages.sh` printed, the new release is live.
