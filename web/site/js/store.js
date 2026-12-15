// Persistent storage: book records, their files, and the user's own fonts.

const open = new Promise((resolve, reject) => {
  const request = indexedDB.open("bookmaker", 1);
  request.onupgradeneeded = () => {
    for (const name of ["items", "files", "fonts"]) request.result.createObjectStore(name);
  };
  request.onsuccess = () => resolve(request.result);
  request.onerror = () => reject(request.error);
});

async function run(store, mode, action) {
  const transaction = (await open).transaction(store, mode);
  const request = action(transaction.objectStore(store));
  return new Promise((resolve, reject) => {
    transaction.oncomplete = () => resolve(request?.result);
    transaction.onerror = transaction.onabort = () => reject(transaction.error);
  });
}

export const items = {
  all: () => run("items", "readonly", (s) => s.getAll()),
  put: (item) => run("items", "readwrite", (s) => s.put(item, item.id)),
  delete: (id) => run("items", "readwrite", (s) => s.delete(id)),
};

/** Files are keyed by book id and role: "source", "flat" or "imposed". */
export const files = {
  get: (id, role) => run("files", "readonly", (s) => s.get(`${id}/${role}`)),
  put: (id, role, blob) => run("files", "readwrite", (s) => s.put(blob, `${id}/${role}`)),
  deleteAll: (id) => run("files", "readwrite", (s) => s.delete(IDBKeyRange.bound(`${id}/`, `${id}/￿`))),
};

/** User fonts: { family, blobs }. */
export const fonts = {
  all: () => run("fonts", "readonly", (s) => s.getAll()),
  put: (font) => run("fonts", "readwrite", (s) => s.put(font, font.family)),
};

const DEFAULTS = {
  typeset: {
    pageSize: "a5", fontFamily: "Baskervville", fontSize: 10.5, lineHeight: 1.2,
    marginTop: 0.6, marginBottom: 0.6, marginLeft: 0.6, marginRight: 0.6, mirrorMargins: false,
    justify: false, paragraphIndent: true, pageNumberStyle: "decimal", pageNumberPosition: "bottom-center",
    tocTitle: "Contents", tocDepth: null, titlePage: true,
  },
  adjust: { cropTop: 0, cropRight: 0, cropBottom: 0, cropLeft: 0, whiteBalance: "none", strength: 1 },
  impose: { sheetSize: "a4", signatureSize: 8, sheetOrder: "innermost-first" },
};

export const defaults = {
  get(group) {
    let saved = {};
    try {
      saved = JSON.parse(localStorage.getItem(`default.${group}`)) ?? {};
    } catch {}
    return { ...DEFAULTS[group], ...saved };
  },
  set: (group, value) => localStorage.setItem(`default.${group}`, JSON.stringify(value)),
};
