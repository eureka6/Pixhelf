type DecodeResult = { id: number; bitmap?: ImageBitmap; error?: string; unavailable?: boolean };
let worker: Worker | null = null;
let workerUnavailable = false;
let requestId = 0;

class WorkerUnavailableError extends Error {}

export function releaseViewerBitmapDecoder(): void {
  worker?.terminate();
  worker = null;
}

// viewerAssets serializes these requests. Terminating a cancelled worker releases
// its decode slot immediately, so a speculative neighbor cannot delay a new photo.
export async function decodeViewerBitmap(
  blob: Blob,
  width: number,
  height: number,
  signal: AbortSignal,
): Promise<ImageBitmap> {
  signal.throwIfAborted();
  if (!workerUnavailable && typeof Worker !== "undefined") {
    try {
      if (!worker) {
        try {
          worker = new Worker(new URL("./viewerBitmap.worker.ts", import.meta.url), { type: "module" });
        } catch {
          throw new WorkerUnavailableError();
        }
      }
      const decoder = worker;
      const id = ++requestId;
      return await new Promise<ImageBitmap>((resolve, reject) => {
        const cleanup = () => {
          signal.removeEventListener("abort", abort);
          decoder.removeEventListener("message", receive);
          decoder.removeEventListener("error", failed);
          decoder.removeEventListener("messageerror", failed);
        };
        const abort = () => {
          cleanup();
          if (worker === decoder) releaseViewerBitmapDecoder();
          reject(signal.reason);
        };
        const failed = (event: Event) => {
          event.preventDefault();
          cleanup();
          if (worker === decoder) releaseViewerBitmapDecoder();
          reject(new WorkerUnavailableError());
        };
        const receive = (event: MessageEvent<DecodeResult>) => {
          const result = event.data;
          if (result.id !== id) { result.bitmap?.close(); return; }
          cleanup();
          if (result.unavailable) {
            if (worker === decoder) releaseViewerBitmapDecoder();
            reject(new WorkerUnavailableError());
            return;
          }
          if (result.bitmap) resolve(result.bitmap);
          else reject(new Error(result.error ?? "Image decoding failed"));
        };
        signal.addEventListener("abort", abort, { once: true });
        decoder.addEventListener("message", receive);
        decoder.addEventListener("error", failed);
        decoder.addEventListener("messageerror", failed);
        try { decoder.postMessage({ id, blob, width, height }); }
        catch { failed(new Event("error")); }
      });
    } catch (error) {
      signal.throwIfAborted();
      if (!(error instanceof WorkerUnavailableError)) throw error;
      workerUnavailable = true;
    }
  }

  // Older browsers and restrictive embedders retain the existing renderer.
  const bitmap = await createImageBitmap(blob, {
    imageOrientation: "from-image",
    resizeWidth: width,
    resizeHeight: height,
    resizeQuality: "high",
  });
  if (signal.aborted) {
    bitmap.close();
    signal.throwIfAborted();
  }
  return bitmap;
}
