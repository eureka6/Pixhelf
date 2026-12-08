import { useCallback, useRef, useState } from "react";
import { uploadImage } from "../api/upload";
import { authentication } from "../auth";
import { MANAGEMENT_CHANGED } from "../management";
import { isUploadImage, readUploadDrop, type UploadFile, type UploadSelection } from "../uploadFiles";

type UploadItem = UploadFile & {
  status: "waiting" | "uploading" | "done" | "error";
  progress: number;
  savedName?: string;
  error?: string;
};

function emptyQueue(destination = "") {
  return { items: [] as UploadItem[], destination, error: "", reading: false, pending: false, started: false };
}

function fileKey({ file, folder }: UploadFile): string {
  return JSON.stringify([folder, file.name, file.size, file.lastModified]);
}

function addFiles(items: UploadItem[], { files, error }: UploadSelection) {
  if (error) return { items, error };
  if (files.some(({ file }) => !isUploadImage(file.name) || !file.size || file.size > 50 * 1024 * 1024)) {
    return { items, error: "请选择有效的 JPG、PNG、WebP、GIF 或 HEIC 图片，每张不超过 50 MB。" };
  }
  const known = new Set(items.map(fileKey));
  const next = items.slice();
  for (const source of files) {
    const key = fileKey(source);
    if (known.has(key)) continue;
    known.add(key);
    next.push({ ...source, status: "waiting", progress: 0 });
  }
  return { items: next, error: "" };
}

export function useUploadQueue() {
  const [queue, setQueue] = useState(emptyQueue);
  const phase = useRef<"reading" | "uploading" | null>(null);
  const generation = useRef(0);
  const reset = useCallback((destination: string) => {
    if (phase.current === "uploading") return false;
    generation.current++;
    phase.current = null;
    setQueue(emptyQueue(destination));
    return true;
  }, []);
  const addDrop = useCallback(async (transfer: DataTransfer) => {
    if (phase.current) return;
    const request = generation.current;
    phase.current = "reading";
    setQueue(current => ({ ...current, reading: true }));
    const selection = await readUploadDrop(transfer);
    if (generation.current !== request) return;
    phase.current = null;
    setQueue(current => ({ ...current, ...addFiles(current.items, selection), reading: false }));
  }, []);
  const choose = (files: FileList) => {
    if (phase.current) return;
    const selection = { files: Array.from(files, file => ({ file, folder: "" })) };
    setQueue(current => ({ ...current, ...addFiles(current.items, selection) }));
  };
  const setDestination = (destination: string) => {
    if (!phase.current) setQueue(current => ({ ...current, destination }));
  };
  const remove = (index: number) => {
    if (!phase.current) setQueue(current => ({ ...current, items: current.items.filter((_, i) => i !== index) }));
  };
  const done = queue.items.filter(item => item.status === "done").length;
  const failed = queue.items.filter(item => item.status === "error").length;
  const start = async () => {
    if (phase.current || done === queue.items.length || authentication.guest) return;
    phase.current = "uploading";
    setQueue(current => ({ ...current, pending: true, started: true, error: "",
      items: current.items.map(item => item.status === "error" ? { ...item, status: "waiting", error: undefined } : item),
    }));
    const update = (index: number, patch: Partial<UploadItem>) => setQueue(current => {
      const items = current.items.slice();
      items[index] = { ...items[index], ...patch };
      return { ...current, items };
    });
    let uploaded = 0;
    try {
      for (const [index, item] of queue.items.entries()) {
        if (item.status === "done") continue;
        update(index, { status: "uploading", progress: 0, error: undefined });
        try {
          const path = await uploadImage(item.file, queue.destination, progress => update(index, { progress }), item.folder);
          update(index, { status: "done", progress: 100, savedName: path.split("/").pop() });
          uploaded++;
        } catch (reason) {
          update(index, { status: "error", error: reason instanceof Error ? reason.message : "上传失败，请重试" });
        }
      }
    } finally {
      phase.current = null;
      setQueue(current => ({ ...current, pending: false }));
      if (uploaded) window.dispatchEvent(new CustomEvent(MANAGEMENT_CHANGED, { detail: "upload" }));
    }
  };

  const progress = queue.started && queue.items.length ? {
    total: queue.items.length, done, failed, pending: queue.pending,
    current: queue.items.find(item => item.status === "uploading")?.progress ?? 0,
  } : null;
  return { ...queue, done, failed, progress, reset, addDrop, choose, setDestination, remove, start };
}

export type UploadQueue = ReturnType<typeof useUploadQueue>;
