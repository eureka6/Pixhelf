import type { ComponentType } from "react";
import { useLayoutEffect, useState } from "react";
import { getGallery } from "./api";
import { LoaderCircle } from "./icons";

function galleryIsInitializing(): boolean {
  try {
    const data = JSON.parse(document.getElementById("pixhelf-bootstrap")?.textContent ?? "null");
    return !data?.summary || data.summary.initializing === true;
  } catch { return true; }
}

/** Download the authenticated gallery during the first scan; mount it when ready. */
export function GalleryEntry() {
  const [Gallery, setGallery] = useState<ComponentType | null>(null);
  const [initializing, setInitializing] = useState(galleryIsInitializing);
  const [error, setError] = useState(false);

  useLayoutEffect(() => {
    const controller = new AbortController();
    const galleryModule = import("./GalleryApp").then(module => module.GalleryApp, () => null);
    let timer = 0;
    let waitingForScan = initializing;
    const open = async () => {
      try {
        if (waitingForScan) {
          const summary = await getGallery(controller.signal);
          if (controller.signal.aborted) return;
          if (summary.initializing) {
            setError(false);
            timer = window.setTimeout(open, 250);
            return;
          }
          // The pending bootstrap contains no images. Fetch fresh data after mounting.
          document.getElementById("pixhelf-bootstrap")?.remove();
          waitingForScan = false;
        }
        setInitializing(false);
        const GalleryApp = await galleryModule;
        if (!GalleryApp) throw new Error("Gallery module unavailable");
        if (!controller.signal.aborted) setGallery(() => GalleryApp);
      } catch {
        if (!controller.signal.aborted) {
          setError(true);
          // Failed module imports can stay cached until a document reload.
          if (waitingForScan) timer = window.setTimeout(open, 3000);
        }
      }
    };
    setError(false);
    void open();
    return () => { controller.abort(); window.clearTimeout(timer); };
  }, []);

  if (Gallery) return <Gallery />;
  const hint = error
    ? (initializing ? "正在自动重试，请检查网络连接。" : "请重新加载页面后重试。")
    : "完成后将自动显示照片。";
  return <main className="startup-page">
    <div role="status" aria-live="polite">
      {!error && <LoaderCircle className="startup-spinner" size={26} />}
      {error || initializing ? <>
        <h1>{error ? "暂时无法打开图库" : "正在准备图库…"}</h1>
        <p>{hint}</p>
      </> : <span className="sr-only">正在打开图库</span>}
    </div>
    {error && <button type="button" onClick={() => window.location.reload()}>重新加载</button>}
  </main>;
}
