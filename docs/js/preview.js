// The preview pane: lays out placeholders at the right size, then rasterises
// pages as they scroll into view.

const element = document.getElementById("preview");
let worker;
let token = 0;
let busy = false;
let pages = []; // { box, index, size, visible, scale }
let sizes = [];

function start() {
  worker = new Worker(new URL("preview-worker.js", import.meta.url), { type: "module" });
  worker.onmessage = receive;
  worker.onerror = () => fail("The preview couldn't start.");
}

const observer = new IntersectionObserver(
  (entries) => {
    for (const entry of entries) {
      const page = entry.target.page;
      page.visible = entry.isIntersecting;
      // Drop far-away bitmaps so long scans don't exhaust memory.
      if (!page.visible && page.scale) {
        page.box.replaceChildren();
        page.scale = 0;
      }
    }
    next();
  },
  { root: element, rootMargin: "60% 0px" },
);
new ResizeObserver(() => next()).observe(element);

const wantedScale = (page) =>
  Math.min((page.box.clientWidth * Math.min(devicePixelRatio, 2)) / page.size[0], 6);

function next() {
  if (busy || !worker) return;
  const view = element.getBoundingClientRect();
  const middle = view.top + view.height / 2;
  let best;
  let distance = Infinity;
  for (const page of pages) {
    if (!page.visible || page.failed) continue;
    const scale = wantedScale(page);
    if (!scale || Math.abs(page.scale - scale) < scale * 0.05) continue;
    const box = page.box.getBoundingClientRect();
    const d = Math.abs(box.top + box.height / 2 - middle);
    if (d < distance) [best, distance] = [page, d];
  }
  if (!best) return;
  busy = true;
  best.pendingScale = wantedScale(best);
  worker.postMessage({ token, index: best.index, scale: best.pendingScale });
}

let opened;
let current;
function receive({ data }) {
  if (data.index !== undefined) busy = false;
  if (data.token === token) {
    if (data.sizes) {
      sizes = data.sizes;
      opened.resolve();
    } else if (data.index === undefined) {
      opened.reject(new Error(data.error));
    } else {
      const page = pages.find((p) => p.index === data.index);
      if (data.error) {
        // Skip this page. A crash leaves the module unusable, so replace it.
        if (page) page.failed = true;
        worker.terminate();
        start();
        opened = Promise.withResolvers();
        worker.postMessage({ token, open: current });
      } else if (page?.visible) {
        const canvas = document.createElement("canvas");
        canvas.width = data.bitmap.width;
        canvas.height = data.bitmap.height;
        canvas.getContext("bitmaprenderer").transferFromImageBitmap(data.bitmap);
        page.box.replaceChildren(canvas);
        page.scale = page.pendingScale;
      }
    }
  }
  next();
}

function fail(message) {
  opened?.reject(new Error(message));
}

function figure(index, left, right) {
  const size = [sizes[index * 2], sizes[index * 2 + 1]];
  const result = document.createElement("figure");
  const box = document.createElement("div");
  box.className = "page";
  box.style.aspectRatio = `${size[0]} / ${size[1]}`;
  box.setAttribute("role", "img");
  box.setAttribute("aria-label", [left, right].filter(Boolean).join(", "));
  const caption = document.createElement("figcaption");
  for (const text of [left, right]) {
    if (text === undefined) continue;
    const span = document.createElement("span");
    span.textContent = text;
    caption.append(span);
  }
  result.append(box, caption);
  const page = { box, index, size, visible: false, scale: 0 };
  box.page = page;
  pages.push(page);
  return result;
}

const div = (name, ...children) => {
  const d = document.createElement("div");
  d.className = name;
  d.append(...children);
  return d;
};

const plural = (n, word) => `${n} ${word}${n === 1 ? "" : "s"}`;

function imposedLayout({ signatures, sides }) {
  const label = (p) => (p === null ? "blank" : `p. ${p + 1}`);
  const out = [];
  let side = 0;
  signatures.forEach((signature, i) => {
    const heading = document.createElement("h3");
    const detail = document.createElement("span");
    const last = signature.startPage + signature.contentPages;
    detail.textContent = `${plural(signature.sheets, "sheet")}, pages ${signature.startPage + 1}–${last}`;
    heading.append(`Signature ${i + 1}`, detail);
    const sheets = div("sheets imposed");
    for (let s = 0; s < signature.sheets; s++) {
      const sheet = div("sheet");
      for (let face = 0; face < 2; face++, side++) {
        sheet.append(figure(side, label(sides[side].left), label(sides[side].right)));
      }
      sheets.append(sheet);
    }
    out.push(heading, sheets);
  });
  return out;
}

/** Pairs of facing pages, with page 1 alone on the right as in a bound book. */
function readingLayout() {
  const count = sizes.length / 2;
  const spreads = div("spreads");
  for (let first = -1; first < count; first += 2) {
    const spread = div("spread");
    for (const index of [first, first + 1]) {
      if (index >= 0 && index < count) spread.append(figure(index, `${index + 1}`));
    }
    spreads.append(spread);
  }
  return [spreads];
}

/**
 * Show a PDF. `plan` (signatures and sides) gives the sheet view; without it,
 * pages are shown as facing pairs. Keeps the scroll position if asked to.
 */
export async function show(blob, plan, keepScroll) {
  const mine = ++token;
  if (!worker) start();
  opened?.resolve();
  opened = Promise.withResolvers();
  const { promise } = opened;
  current = blob;
  worker.postMessage({ token: mine, open: blob });
  await promise;
  if (mine !== token) return;
  const progress = keepScroll ? element.scrollTop / (element.scrollHeight || 1) : 0;
  observer.disconnect();
  pages = [];
  element.replaceChildren(...(plan ? imposedLayout(plan) : readingLayout()));
  element.classList.remove("stale");
  element.scrollTop = progress * element.scrollHeight;
  for (const page of pages) observer.observe(page.box);
}

/** Replace the preview with a message and an optional button. */
export function message(title, text, action) {
  token++;
  observer.disconnect();
  pages = [];
  const box = div("message");
  const heading = document.createElement("h2");
  heading.textContent = title;
  box.append(heading);
  if (text) {
    const p = document.createElement("p");
    p.textContent = text;
    box.append(p);
  }
  if (action) {
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = action.label;
    button.onclick = action.run;
    box.append(button);
  }
  element.classList.remove("stale");
  element.replaceChildren(box);
}

export const markStale = () => element.classList.add("stale");
