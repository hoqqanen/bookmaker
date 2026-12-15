// The settings panel. Controls write straight to the book and report changes.

import * as fonts from "./fonts.js";

const panel = document.getElementById("inspector");
const upper = (values) => values.map((v) => [v, v.toUpperCase().replaceAll("X", " × ")]);

const make = (tag, props = {}, ...children) => {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children);
  return node;
};

function row(label, control, after) {
  const result = make("label", { className: "row" }, make("span", {}, label), control);
  return after ? make("div", {}, result, after) : result;
}

/**
 * Draw the panel for `item`. `on` has: change(), title(text), useDefaults(),
 * saveDefaults(), error(message).
 */
export function draw(item, on) {
  const opened = [...panel.querySelectorAll("details[open]")].map((d) => d.dataset.name);
  const { typeset, adjust, impose } = item;

  const number = (target, key, unit, step, min, max, integer) => {
    const input = make("input", { type: "number", value: target[key] ?? "", step, min, max });
    input.onchange = () => {
      const value = Number(input.value);
      if (input.value === "" || !Number.isFinite(value)) return void (input.value = target[key]);
      target[key] = Math.min(max, Math.max(min, integer ? Math.round(value) : value));
      input.value = target[key];
      on.change();
    };
    return make("div", { className: "number" }, input, make("span", {}, unit));
  };
  const select = (target, key, options) => {
    const input = make("select", {}, ...options.map(([value, text]) => make("option", { value }, text)));
    input.value = target[key];
    input.onchange = () => {
      target[key] = input.value;
      on.change();
    };
    return input;
  };
  const check = (target, key) => {
    const input = make("input", { type: "checkbox", checked: target[key] });
    input.onchange = () => {
      target[key] = input.checked;
      on.change();
    };
    return input;
  };
  const text = (value, commit) => {
    const input = make("input", { type: "text", value });
    input.onchange = () => commit(input.value.trim());
    return input;
  };
  const section = (title, ...rows) => make("section", {}, make("h3", {}, title), ...rows);
  const details = (name, ...rows) => {
    const node = make("details", { open: opened.includes(name) }, make("summary", {}, name), ...rows);
    node.dataset.name = name;
    return node;
  };

  const out = [make("section", {}, row("Title", text(item.title, (t) => on.title(t))))];

  if (item.kind === "epub") {
    out.push(
      section(
        "Typesetting",
        row("Page size", select(typeset, "pageSize", upper(["a5", "a4", "5x8", "5.5x8.5", "6x9", "letter"]))),
        row("Font", fontPicker(typeset, on)),
        row("Font size", number(typeset, "fontSize", "pt", 0.5, 6, 24)),
        row("Line height", number(typeset, "lineHeight", "×", 0.05, 0.8, 3)),
        row("Justify text", check(typeset, "justify")),
      ),
      section(
        "Margins",
        ...["Top", "Bottom", "Left", "Right"].map((s) => row(s, number(typeset, `margin${s}`, "in", 0.05, 0, 3))),
        row("Mirror on facing pages", check(typeset, "mirrorMargins")),
      ),
    );
    const depth = { depth: typeset.tocDepth ?? "all" };
    const depthSelect = select(depth, "depth", [["all", "All levels"], ["1", "1 level"], ["2", "2 levels"], ["3", "3 levels"]]);
    depthSelect.onchange = () => {
      typeset.tocDepth = depthSelect.value === "all" ? null : Number(depthSelect.value);
      on.change();
    };
    out.push(
      details(
        "Page numbers and contents",
        row("Page numbers", select(typeset, "pageNumberStyle", [
          ["decimal", "1, 2, 3"], ["decimal-leading-zero", "01, 02, 03"], ["lower-roman", "i, ii, iii"],
          ["upper-roman", "I, II, III"], ["lower-alpha", "a, b, c"], ["upper-alpha", "A, B, C"], ["none", "None"],
        ])),
        row("Position", select(typeset, "pageNumberPosition", ["bottom-center", "bottom-left", "bottom-right", "top-center", "top-left", "top-right"]
          .map((p) => [p, p[0].toUpperCase() + p.slice(1).replace("-", " ")]))),
        row("Title page", check(typeset, "titlePage")),
        row("Indent paragraphs", check(typeset, "paragraphIndent")),
        row("Contents title", text(typeset.tocTitle, (t) => {
          typeset.tocTitle = t || "Contents";
          on.change();
        })),
        row("Contents depth", depthSelect),
      ),
    );
  } else {
    out.push(
      details(
        "Clean up scans",
        ...["Top", "Bottom", "Left", "Right"].map((s) => row(`Crop ${s.toLowerCase()}`, number(adjust, `crop${s}`, "in", 0.05, 0, 10))),
        row("White balance", select(adjust, "whiteBalance", [["none", "Off"], ["gray-world", "Gentle"], ["white-patch", "Whiten paper"]])),
        row("Strength", number(adjust, "strength", "", 0.1, 0, 1)),
        make("p", { className: "hint" }, "White balance removes a colour cast from photographed pages. Long scans can take a while."),
      ),
    );
  }

  const size = number(impose, "signatureSize", "", 1, 1, 32, true);
  out.push(
    section(
      "Imposition",
      row("Sheet size", select(impose, "sheetSize", upper(["a4", "a3", "a5", "letter", "legal"]))),
      row("Sheets per signature", size),
      row("Print first", select(impose, "sheetOrder", [["innermost-first", "Innermost sheet"], ["outermost-first", "Outermost sheet"]])),
      make("p", { className: "hint" }, `${impose.signatureSize * 4} pages per signature. Innermost first suits printers that stack each sheet on top of the last.`),
    ),
    make(
      "section", {},
      make("div", { className: "buttons" },
        make("button", { type: "button", onclick: on.useDefaults }, "Use defaults"),
        make("button", { type: "button", onclick: on.saveDefaults }, "Save as defaults")),
    ),
  );
  if (item.instructions) out.push(details("Printing and folding", make("pre", {}, item.instructions)));
  if (item.log) out.push(details("Build log", make("pre", {}, item.log)));

  panel.replaceChildren(...out);
}

function fontPicker(typeset, on) {
  const option = (value, label = value) => make("option", { value }, label);
  const picker = make("select", {}, make("optgroup", { label: "Included" }, ...Object.keys(fonts.BUNDLED).map((f) => option(f))));
  const mine = [...fonts.own.keys()].sort();
  if (!(typeset.fontFamily in fonts.BUNDLED) && !mine.includes(typeset.fontFamily)) mine.push(typeset.fontFamily);
  if (mine.length) picker.append(make("optgroup", { label: "Yours" }, ...mine.map((f) => option(f))));
  const more = make("optgroup", { label: "More" });
  if (fonts.canReadLocal) more.append(option("\0local", "From this computer…"));
  more.append(option("\0file", "Add font files…"));
  picker.append(more);
  picker.value = typeset.fontFamily;

  const use = (family) => {
    if (family) {
      typeset.fontFamily = family;
      on.change(true);
    }
  };
  picker.onchange = async () => {
    const choice = picker.value;
    if (!choice.startsWith("\0")) return use(choice);
    picker.value = typeset.fontFamily;
    if (choice === "\0file") {
      const input = document.getElementById("font-file");
      input.value = "";
      input.onchange = () => fonts.addFiles(input.files).then(use, (e) => on.error(e.message));
      input.click();
      return;
    }
    try {
      on.error("Reading this computer's fonts…");
      use(await fonts.pickLocal());
      on.error("");
    } catch {
      on.error("Bookmaker needs permission to read this computer's fonts. Allow it in the site settings, or add font files instead.");
    }
  };
  return picker;
}
