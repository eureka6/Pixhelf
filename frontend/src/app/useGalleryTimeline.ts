import { useEffect, useState } from "react";
import { getGalleryTimeline } from "../api";
import type { GalleryTimeline, ImageFilters } from "../types";

export function useGalleryTimeline(enabled: boolean, filters: ImageFilters, revision: string | undefined, album = "") {
  const key = `${album}:${revision ?? ""}:${filters.kind}:${filters.orientation}`;
  const [result, setResult] = useState<{ key: string; data: GalleryTimeline | null; error: string } | null>(null);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    if (!enabled || revision === undefined || (result?.key === key && result.data)) return;
    const controller = new AbortController();
    setResult({ key, data: null, error: "" });
    void getGalleryTimeline(filters, controller.signal, album).then(data => {
      if (!controller.signal.aborted) setResult({ key, data, error: "" });
    }).catch(() => {
      if (!controller.signal.aborted) setResult({ key, data: null, error: "暂时无法读取时间轴" });
    });
    return () => controller.abort();
  }, [enabled, key, attempt]);
  const current = result?.key === key ? result : null;
  return { timeline: enabled ? current?.data ?? null : null, error: enabled ? current?.error ?? "" : "",
    retry: () => setAttempt(value => value + 1) };
}
