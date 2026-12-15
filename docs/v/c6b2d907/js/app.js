import * as store from "./store.js";
import * as fonts from "./fonts.js";
import * as preview from "./preview.js";
import * as inspector from "./inspector.js";

const $ = (id) => document.getElementById(id);
let items = [];
let selected = null;
let view = "imposed";
let inspecting = innerWidth > 1000;
const building = new Map(); // id -> stage text
const queue = [];
let job = null; // { id, worker }

const find = (id) => items.find((i) => i.id === id);
const isPdfUntouched = (item) => item.kind === "pdf" && !adjustments(item);

/** The clean-up settings, or null when they'd change nothing. */
function adjustments({ adjust }) {
  const crops = adjust.cropTop || adjust.cropRight || adjust.cropBottom || adjust.cropLeft;
  return crops || adjust.whiteBalance !== "none" ? adjust : null;
}

// ---- Adding and removing ----

async function add(list) {
  const added = [];
  const refused = [];
  for (const file of list) {
    const kind = /\.(epub|pdf)$/i.exec(file.name)?.[1].toLowerCase();
    if (!kind) {
      refused.push(file.name);
      continue;
    }
    const item = {
      id: crypto.randomUUID(), kind, fileName: file.name, title: file.name.replace(/\.\w+$/, ""), added: Date.now(),
      typeset: store.defaults.get("typeset"), adjust: store.defaults.get("adjust"), impose: store.defaults.get("impose"),
    };
    try {
      await store.files.put(item.id, "source", file);
      await store.items.put(item);
    } catch (error) {
      status(error.name === "QuotaExceededError" ? "There isn't enough browser storage for this book." : `Couldn't save ${file.name}.`);
      continue;
    }
    items.unshift(item);
    added.push(item);
  }
  if (added.length) {
    navigator.storage?.persist?.();
    added.forEach((item) => build(item.id));
    select(added[0].id);
  }
  if (refused.length) {
    const text = `Bookmaker only takes EPUB and PDF files. Skipped ${refused.join(", ")}.`;
    if (selected) status(text);
    else $("empty").querySelector("p").textContent = text;
  }
}

async function remove(id) {
  $("confirm-title").textContent = `Delete “${find(id).title}”?`;
  const dialog = $("confirm");
  dialog.returnValue = "cancel";
  dialog.showModal();
  await new Promise((resolve) => dialog.addEventListener("close", resolve, { once: true }));
  if (dialog.returnValue !== "ok") return;
  cancel(id);
  const index = items.findIndex((i) => i.id === id);
  items.splice(index, 1);
  await Promise.all([store.items.delete(id), store.files.deleteAll(id)]);
  if (selected === id) select((items[index] ?? items[index - 1])?.id ?? null);
  else drawList();
}

// ---- Building ----

function cancel(id) {
  building.delete(id);
  const waiting = queue.indexOf(id);
  if (waiting >= 0) queue.splice(waiting, 1);
  if (job?.id === id) {
    job.worker?.terminate();
    job = null;
    startNext();
  }
}

function build(id) {
  cancel(id);
  building.set(id, "Waiting");
  queue.push(id);
  startNext();
  refresh(id);
}

async function startNext() {
  if (job || !queue.length) return;
  const id = queue.shift();
  const item = find(id);
  const mine = (job = { id });
  building.set(id, "Reading");
  refresh(id);
  const source = await store.files.get(id, "source");
  if (job !== mine) return;
  const worker = (mine.worker = new Worker(new URL("build-worker.js", import.meta.url), { type: "module" }));
  worker.onmessage = async ({ data }) => {
    if (job !== mine) return;
    if (data.stage) {
      building.set(id, data.stage);
      return refresh(id);
    }
    worker.terminate();
    if (data.done) await finish(item, data.done, () => job === mine);
    else Object.assign(item, { error: data.error, log: data.error });
    if (job !== mine) return; // changed again while saving
    job = null;
    building.delete(id);
    store.items.put(item);
    startNext();
    refresh(id, true);
  };
  worker.onerror = () => worker.onmessage({ data: { error: "The builder couldn't start. Reload the page and try again." } });
  worker.postMessage({
    // Fonts live beside the page, outside the versioned script folder.
    fontsUrl: new URL("fonts/", document.baseURI).href,
    kind: item.kind, source, typeset: item.typeset, impose: item.impose, adjust: adjustments(item),
    ...(item.kind === "epub" ? fonts.forBuild(item.typeset.fontFamily) : {}),
  });
}

async function finish(item, out, current) {
  try {
    await store.files.put(item.id, "imposed", out.imposed);
    if (out.flat) await store.files.put(item.id, "flat", out.flat);
  } catch {
    item.error = "The finished PDF didn't fit in this browser's storage. Delete some books and try again.";
    return;
  }
  if (!current()) return;
  const { instructions, signatures, sides, log } = out;
  // Prefer the book's own title until the user changes it.
  if (out.title && out.title !== "Untitled" && !item.built && item.title === item.fileName.replace(/\.\w+$/, "")) {
    item.title = out.title;
  }
  Object.assign(item, { instructions, signatures, sides, log, error: null, built: Date.now() });
}

let pendingChange;
function changed(item) {
  store.items.put(item);
  clearTimeout(pendingChange);
  if (selected === item.id) preview.markStale();
  pendingChange = setTimeout(() => find(item.id) && build(item.id), 350);
}

// ---- Drawing ----

const status = (text) => ($("status").textContent = text);

function describe(item) {
  if (building.has(item.id)) return `${building.get(item.id)}…`;
  if (item.error) return "Couldn't build";
  if (!item.built) return item.fileName;
  const sheets = item.signatures.reduce((n, s) => n + s.sheets, 0);
  const count = item.signatures.length;
  return `${sheets} sheet${sheets === 1 ? "" : "s"} in ${count} signature${count === 1 ? "" : "s"}`;
}

function drawList() {
  $("items").replaceChildren(
    ...items.map((item) => {
      const row = document.createElement("li");
      const open = Object.assign(document.createElement("button"), { type: "button", className: "item", title: item.title });
      open.setAttribute("aria-current", item.id === selected);
      open.onclick = () => select(item.id);
      const name = document.createElement("b");
      name.textContent = item.title;
      const detail = document.createElement("small");
      detail.textContent = describe(item);
      detail.classList.toggle("failed", !!item.error && !building.has(item.id));
      open.append(name, detail);
      const close = Object.assign(document.createElement("button"), { type: "button", className: "delete", textContent: "×", title: "Delete" });
      close.setAttribute("aria-label", `Delete ${item.title}`);
      close.onclick = () => remove(item.id);
      row.append(open, close);
      return row;
    }),
  );
}

function drawToolbar() {
  const item = find(selected);
  $("toolbar").hidden = !item;
  $("empty").hidden = !!item;
  $("preview").hidden = !item;
  $("inspector").hidden = !item || !inspecting;
  $("toggle").setAttribute("aria-expanded", inspecting);
  if (!item) return;
  document.title = `${item.title} – Bookmaker`;
  $("title").textContent = item.title;
  status(describe(item));
  for (const button of document.querySelectorAll("[data-view]")) {
    button.setAttribute("aria-pressed", button.dataset.view === view);
  }
  $("print").disabled = $("download").disabled = !item.built || !!item.error;
}

function drawInspector() {
  const item = find(selected);
  if (!item) return;
  inspector.draw(item, {
    change(redraw) {
      changed(item);
      if (redraw) drawInspector();
    },
    title(text) {
      if (text) item.title = text;
      store.items.put(item);
      drawList();
      drawToolbar();
    },
    useDefaults() {
      for (const group of ["typeset", "adjust", "impose"]) item[group] = store.defaults.get(group);
      drawInspector();
      changed(item);
    },
    saveDefaults() {
      if (item.kind === "epub") store.defaults.set("typeset", item.typeset);
      store.defaults.set("impose", item.impose);
      status("Saved. New books will start with these settings.");
    },
    error: status,
  });
}

/** Redraw after a book's state changed; `built` when its files did. */
function refresh(id, built) {
  drawList();
  if (id !== selected) return;
  drawToolbar();
  if (built) {
    drawInspector();
    drawPreview(true);
  } else if (!find(id).built || find(id).error) {
    preview.message(describe(find(id)));
  }
}

const currentFile = (item) =>
  store.files.get(item.id, view === "imposed" ? "imposed" : isPdfUntouched(item) ? "source" : "flat");

async function drawPreview(keepScroll) {
  const item = find(selected);
  if (!item) return;
  if (item.error) {
    return preview.message("This book couldn't be built", item.error, { label: "Try again", run: () => build(item.id) });
  }
  if (!item.built) return preview.message(describe(item));
  const shown = [selected, view].join();
  const blob = await currentFile(item);
  if (shown !== [selected, view].join()) return;
  try {
    await preview.show(blob, view === "imposed" ? item : null, keepScroll);
    if (building.has(item.id)) preview.markStale();
  } catch (error) {
    preview.message("The preview couldn't be shown", `${error.message}\nYou can still download the PDF.`);
  }
}

function select(id) {
  selected = id;
  if (!id) document.title = "Bookmaker";
  drawList();
  drawToolbar();
  drawInspector();
  drawPreview();
}

// ---- Output ----

const outputName = (item) => `${item.title.replace(/[\\/:*?"<>|]+/g, " ").trim().slice(0, 120)}${view === "imposed" ? " (imposed)" : ""}.pdf`;

async function download() {
  const item = find(selected);
  const url = URL.createObjectURL(await currentFile(item));
  Object.assign(document.createElement("a"), { href: url, download: outputName(item) }).click();
  setTimeout(() => URL.revokeObjectURL(url), 60_000);
}

let frame;
async function print() {
  const item = find(selected);
  if (!item?.built || item.error) return;
  if (view === "imposed") status("In the print dialog: two-sided, flip on short edge, actual size (100%).");
  // Safari can't print a PDF inside a frame, so hand it a tab instead. Open
  // it before awaiting, or it counts as a popup.
  const safari = /^((?!chrome|android|crios|fxios).)*safari/i.test(navigator.userAgent);
  const tab = safari ? window.open("", "_blank") : null;
  const url = URL.createObjectURL(await currentFile(item));
  if (safari) {
    if (tab) tab.location = url;
    return;
  }
  if (frame) {
    URL.revokeObjectURL(frame.src);
    frame.remove();
  }
  frame = Object.assign(document.createElement("iframe"), { src: url, title: "Print" });
  frame.style.cssText = "position:fixed;width:1px;height:1px;left:-10px;border:0";
  frame.onload = () => {
    frame.contentWindow.focus();
    frame.contentWindow.print();
  };
  document.body.append(frame);
}

// ---- Events ----

const choose = () => {
  $("files").value = "";
  $("files").click();
};
$("add").onclick = $("choose").onclick = choose;
$("files").onchange = () => add($("files").files);
$("print").onclick = print;
$("download").onclick = download;
$("toggle").onclick = () => {
  inspecting = !inspecting;
  drawToolbar();
};
for (const button of document.querySelectorAll("[data-view]")) {
  button.onclick = () => {
    view = button.dataset.view;
    drawToolbar();
    drawPreview();
  };
}
addEventListener("keydown", (event) => {
  if ((event.metaKey || event.ctrlKey) && event.key === "p" && selected) {
    event.preventDefault();
    print();
  }
});

// The settings panel covers the page in a narrow window, so start it closed.
matchMedia("(max-width: 1000px)").onchange = ({ matches }) => {
  inspecting = !matches;
  drawToolbar();
};

let dragDepth = 0;
const hasFiles = (event) => event.dataTransfer?.types.includes("Files");
addEventListener("dragenter", (event) => {
  if (hasFiles(event)) $("drop").hidden = ++dragDepth === 0;
});
addEventListener("dragleave", (event) => {
  if (hasFiles(event)) $("drop").hidden = --dragDepth === 0;
});
addEventListener("dragover", (event) => event.preventDefault());
addEventListener("drop", (event) => {
  event.preventDefault();
  dragDepth = 0;
  $("drop").hidden = true;
  add(event.dataTransfer.files);
});

// ---- Start ----

const version = document.querySelector("meta[name=version]")?.content;
$("version").textContent = version ? `Version ${version}` : "Development build";

try {
  await fonts.loaded;
  items = (await store.items.all()).sort((a, b) => b.added - a.added);
} catch {
  $("empty").querySelector("p").textContent =
    "This browser isn't letting Bookmaker store files, which it needs to work. Private windows often block this.";
}
select(items[0]?.id ?? null);
// Pick up anything interrupted by closing the page.
items.filter((i) => !i.built && !i.error).forEach((i) => build(i.id));
