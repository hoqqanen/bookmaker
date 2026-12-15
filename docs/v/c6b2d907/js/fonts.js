// Which fonts a book can use: the ones served with the app, and the user's
// own, either uploaded or picked from this computer.

import { fonts as store } from "./store.js";

export const BUNDLED = {
  "Baskervville": ["Baskervville.ttf", "Baskervville-Italic.ttf"],
  "Crimson Pro": ["CrimsonPro.ttf", "CrimsonPro-Italic.ttf"],
  "EB Garamond": ["EBGaramond.ttf", "EBGaramond-Italic.ttf"],
  "Libertinus Serif": ["Regular", "Italic", "Bold", "BoldItalic"].map((s) => `LibertinusSerif-${s}.otf`),
  "Libre Baskerville": ["LibreBaskerville.ttf", "LibreBaskerville-Italic.ttf"],
  "Literata": ["Literata.ttf", "Literata-Italic.ttf"],
};
// Always loaded: the default, wide Greek/Cyrillic coverage, and code.
const FALLBACK = ["Baskervville", "Libertinus Serif"].flatMap((f) => BUNDLED[f]).concat("DejaVuSansMono.ttf");

export const own = new Map();
export const loaded = store.all().then((all) => all.forEach((f) => own.set(f.family, f.blobs)));

/** What the build worker needs to typeset in `family`. */
export function forBuild(family) {
  const blobs = own.get(family);
  return { fontBlobs: blobs, fontFiles: [...new Set([...(blobs ? [] : (BUNDLED[family] ?? [])), ...FALLBACK])] };
}

async function save(family, blobs) {
  own.set(family, blobs);
  await store.put({ family, blobs });
  return family;
}

/** Read the family name from a font file's `name` table. */
async function familyName(blob) {
  const view = new DataView(await blob.arrayBuffer());
  const tag = (at) => String.fromCharCode(...new Uint8Array(view.buffer, at, 4));
  const start = tag(0) === "ttcf" ? view.getUint32(12) : 0;
  for (let i = 0; i < view.getUint16(start + 4); i++) {
    const record = start + 12 + i * 16;
    if (tag(record) !== "name") continue;
    const table = view.getUint32(record + 8);
    const strings = table + view.getUint16(table + 4);
    const names = {};
    for (let j = 0; j < view.getUint16(table + 2); j++) {
      const at = table + 6 + j * 12;
      const [platform, language, id, length, offset] = [0, 4, 6, 8, 10].map((o) => view.getUint16(at + o));
      if ((id !== 1 && id !== 16) || (platform === 3 && language !== 0x409)) continue;
      const bytes = new Uint8Array(view.buffer, strings + offset, length);
      names[id] ??= new TextDecoder(platform === 1 ? "macintosh" : "utf-16be").decode(bytes);
    }
    return names[16] ?? names[1];
  }
}

/** Add font files chosen by the user; returns the first family added. */
export async function addFiles(list) {
  const families = new Map();
  for (const file of list) {
    const family = await familyName(file).catch(() => undefined);
    if (!family) throw new Error(`${file.name} isn't a TrueType or OpenType font.`);
    families.set(family, [...(families.get(family) ?? []), file]);
  }
  for (const [family, blobs] of families) await save(family, blobs);
  return families.keys().next().value;
}

export const canReadLocal = "queryLocalFonts" in window;

/** Ask which of this computer's fonts to use. Resolves to a family or null. */
export async function pickLocal() {
  const faces = await window.queryLocalFonts();
  const families = Map.groupBy(faces, (face) => face.family);
  const dialog = document.getElementById("fonts");
  const search = document.getElementById("font-search");
  const list = document.getElementById("font-list");
  const draw = () => {
    const query = search.value.trim().toLowerCase();
    const matches = [...families.keys()].filter((f) => f.toLowerCase().includes(query)).sort();
    list.replaceChildren(
      ...matches.map((family) => {
        const item = document.createElement("li");
        const button = document.createElement("button");
        button.value = family;
        button.textContent = family;
        button.style.fontFamily = `"${CSS.escape(family)}", system-ui`;
        item.append(button);
        return item;
      }),
    );
  };
  search.value = "";
  search.oninput = draw;
  draw();
  dialog.returnValue = "cancel";
  dialog.showModal();
  await new Promise((resolve) => dialog.addEventListener("close", resolve, { once: true }));
  const chosen = dialog.returnValue;
  if (!families.has(chosen)) return null;
  // Regular, italic, bold and bold italic are all the typesetter asks for.
  const wanted = families.get(chosen).filter((f) => /^(regular|roman|book|italic|oblique|bold|bold ?italic|bold ?oblique)$/i.test(f.style));
  const blobs = await Promise.all((wanted.length ? wanted : families.get(chosen)).map((f) => f.blob()));
  return save(chosen, blobs);
}
