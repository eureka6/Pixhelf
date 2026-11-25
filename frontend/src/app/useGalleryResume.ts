import { useCallback, useEffect, useLayoutEffect, useRef } from "react";
import { authentication } from "../auth";
import { captureGalleryViewportAnchor, type GalleryViewportAnchor } from "../galleryViewport";
import type { GalleryImage, ImageFilters } from "../types";

export type GalleryRestorePosition = { anchor: GalleryViewportAnchor; offset: number };
type GalleryResume = {
  search: string;
  filters: ImageFilters;
  seed: string;
  offset: number;
  anchor: GalleryViewportAnchor | null;
};
const STORAGE_KEY = `pixhelf:gallery-position:v1:${authentication.guest ? "guest" : authentication.username ?? "local"}`;

export function readGalleryResume(): GalleryResume | null {
  try {
    const value = JSON.parse(sessionStorage.getItem(STORAGE_KEY) ?? "null") as GalleryResume | null;
    if (!value || typeof value.search !== "string" || typeof value.seed !== "string"
      || !Number.isSafeInteger(value.offset) || value.offset < 0 || !value.filters
      || !["all", "photo", "live", "video"].includes(value.filters.kind)
      || !["all", "landscape", "portrait", "square"].includes(value.filters.orientation)
      || !["timeline", "default", "name-asc", "name-desc", "newest", "oldest", "explore"].includes(value.filters.sort)) return null;
    const anchor = value.anchor;
    if (anchor !== null && (!anchor || typeof anchor.imageId !== "string" || !anchor.imageId
      || !Number.isFinite(anchor.cardRatio) || anchor.cardRatio < 0 || anchor.cardRatio > 1
      || !Number.isFinite(anchor.viewportRatio) || anchor.viewportRatio < 0 || anchor.viewportRatio > 1
      || !Number.isFinite(anchor.fallbackScrollY) || anchor.fallbackScrollY < 0)) return null;
    return value;
  } catch { return null; }
}

export function useRememberGalleryPosition(options: {
  images: GalleryImage[]; offset: number; search: string; filters: ImageFilters; seed: string; enabled: boolean;
}) {
  const current = useRef(options);
  current.current = options;
  const timer = useRef(0);
  const lastSaved = useRef("");
  const remember = useCallback(() => {
    clearTimeout(timer.current);
    timer.current = 0;
    const { images, offset, search, filters, seed, enabled } = current.current;
    if (!enabled || !images.length) return;
    const gallery = document.querySelector<HTMLElement>(".content .justified-gallery");
    if (!gallery || Number(gallery.dataset.layoutWidth) <= 0) return;
    const atTop = offset === 0 && window.scrollY <= 1;
    const anchor = atTop ? null : captureGalleryViewportAnchor(gallery, true);
    const index = anchor ? images.findIndex(image => image.id === anchor.imageId) : 0;
    if ((!atTop && !anchor) || index < 0) return;
    const saved: GalleryResume = { search, filters, seed, offset: atTop ? 0 : offset + index, anchor };
    const serialized = JSON.stringify(saved);
    if (serialized === lastSaved.current) return;
    try { sessionStorage.setItem(STORAGE_KEY, serialized); lastSaved.current = serialized; } catch { /* Storage may be unavailable. */ }
  }, []);
  const schedule = useCallback(() => {
    clearTimeout(timer.current);
    timer.current = window.setTimeout(remember, 150);
  }, [remember]);

  useLayoutEffect(() => {
    const previous = window.history.scrollRestoration;
    window.history.scrollRestoration = "manual";
    return () => { window.history.scrollRestoration = previous; };
  }, []);
  useEffect(() => {
    const listeners = new AbortController();
    window.addEventListener("scroll", schedule, { passive: true, signal: listeners.signal });
    window.addEventListener("pagehide", remember, { signal: listeners.signal });
    document.addEventListener("visibilitychange", () => {
      if (document.visibilityState === "hidden") remember();
    }, { signal: listeners.signal });
    return () => { listeners.abort(); clearTimeout(timer.current); };
  }, [remember, schedule]);
  useEffect(() => { if (options.enabled) schedule(); },
    [options.images, options.offset, options.search, options.filters, options.seed, options.enabled, schedule]);
}
