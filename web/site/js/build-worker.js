// Runs one build from start to finish. A fresh worker per build means a
// build can be cancelled by terminating it, and its memory is all released.

const FONTS = new URL("../fonts/", import.meta.url);

async function loadFont(fonts, name) {
  const response = await fetch(new URL(name, FONTS));
  if (!response.ok) throw new Error(`Couldn't load the font ${name}. Check your connection and try again.`);
  return fonts.add(new Uint8Array(await response.arrayBuffer()));
}

async function typeset(job, source, stage) {
  stage("Loading the typesetter");
  const { default: init, Book, FontSet } = await import("../wasm/typeset.js");
  await init();
  const book = new Book(source);
  stage("Loading fonts");
  const fonts = new FontSet();
  const settings = { ...job.typeset };
  for (const [i, blob] of (job.fontBlobs ?? []).entries()) {
    const families = fonts.add(new Uint8Array(await blob.arrayBuffer()));
    // Trust the name inside the font over the one the system reported.
    if (i === 0 && families.length) settings.fontFamily = families[0];
  }
  const names = [...job.fontFiles];
  if (book.cjk) names.push(`NotoSerif${book.cjk}-Regular.otf`, `NotoSerif${book.cjk}-Bold.otf`);
  await Promise.all(names.map((name) => loadFont(fonts, name)));

  stage("Typesetting");
  const out = book.typeset(fonts, JSON.stringify(settings));
  return { pdf: out.pdf, log: out.log, title: book.title };
}

self.onmessage = async ({ data: job }) => {
  const started = performance.now();
  const stage = (text) => self.postMessage({ stage: text });
  try {
    let log = "";
    let title;
    let flat = new Uint8Array(await job.source.arrayBuffer());
    let madeFlat = false;
    if (job.kind === "epub") {
      ({ pdf: flat, log, title } = await typeset(job, flat, stage));
      madeFlat = true;
    }
    const pdf = await import("../wasm/pdf.js");
    await pdf.default();
    if (job.kind === "pdf" && job.adjust) {
      stage("Cleaning up pages");
      const out = pdf.adjust_pdf(flat, JSON.stringify(job.adjust));
      flat = out.pdf;
      log += out.text;
      madeFlat = true;
    }
    stage("Imposing");
    const out = pdf.impose_pdf(flat, JSON.stringify(job.impose));
    const { signatures, sides } = JSON.parse(out.plan);
    log += `Built in ${((performance.now() - started) / 1000).toFixed(1)} s`;
    const type = { type: "application/pdf" };
    self.postMessage({
      done: {
        imposed: new Blob([out.pdf], type),
        flat: madeFlat ? new Blob([flat], type) : null,
        instructions: out.text, signatures, sides, log, title,
      },
    });
  } catch (error) {
    const crashed = error instanceof WebAssembly.RuntimeError || error instanceof RangeError;
    console.error(error);
    self.postMessage({
      error: crashed
        ? "This book crashed the builder. It may be damaged, or too large for the browser's memory."
        : String(error?.message ?? error),
    });
  }
};
