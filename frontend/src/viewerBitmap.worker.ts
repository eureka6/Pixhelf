type DecodeRequest = { id: number; blob: Blob; width: number; height: number };

self.addEventListener("message", async (event: MessageEvent<DecodeRequest>) => {
  const { id, blob, width, height } = event.data;
  if (typeof createImageBitmap !== "function") {
    self.postMessage({ id, unavailable: true });
    return;
  }
  try {
    const bitmap = await createImageBitmap(blob, {
      imageOrientation: "from-image",
      resizeWidth: width,
      resizeHeight: height,
      resizeQuality: "high",
    });
    // Transfer ownership of the bounded result; keep the full decode off the UI thread.
    self.postMessage({ id, bitmap }, { transfer: [bitmap] });
  } catch (error) {
    self.postMessage({ id, error: error instanceof Error ? error.message : "Image decoding failed" });
  }
});

export {};
