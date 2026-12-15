// Rasterises preview pages off the main thread.

import init, { Preview } from "../wasm/pdf.js";

const ready = init();
let preview;

self.onmessage = async ({ data }) => {
  try {
    await ready;
    if (data.open) {
      const bytes = new Uint8Array(await data.open.arrayBuffer());
      preview?.free();
      preview = undefined;
      preview = new Preview(bytes);
      self.postMessage({ token: data.token, sizes: preview.sizes() });
    } else {
      const image = preview.render(data.index, data.scale);
      const pixels = new ImageData(new Uint8ClampedArray(image.rgba), image.width, image.height);
      image.free();
      const bitmap = await createImageBitmap(pixels);
      self.postMessage({ token: data.token, index: data.index, bitmap }, [bitmap]);
    }
  } catch (error) {
    console.error(error);
    self.postMessage({ token: data.token, index: data.index, error: String(error?.message ?? error) });
  }
};
