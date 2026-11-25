import type { ImageFilters } from "./types";
import type { GalleryRestorePosition } from "./app/useGalleryResume";
import type { ImageSearchSource, ImageSimilarityPage } from "./useImageSimilarity";
import { isGalleryImage } from "./api/validators";

const STATE_KEY = "__pixhelfGallery";
type StoredSource = Exclude<ImageSearchSource, { kind: "upload" }>
  | { kind: "upload"; name: string; type: string; bytes: Uint8Array<ArrayBuffer> };
export type GallerySection = "library" | "albums" | "favorites" | "trash";
export type GalleryLocation = { section: GallerySection; path: string };
export function currentLocation(): GalleryLocation {
  const params = new URLSearchParams(location.search);
  const view = params.get("view");
  if (view === "albums") return { section: "albums", path: params.get("album") ?? "" };
  return { section: view === "favorites" || view === "trash" ? view : "library", path: "" };
}
export type GalleryHistoryEntry = {
  location?: GalleryLocation;
  scrollY?: number;
  version: 1;
  key: string;
  source: StoredSource | null;
  search: string;
  filters: ImageFilters;
  seed: string;
  position: GalleryRestorePosition | null;
  results: ImageSimilarityPage | null;
};
const sources = new Map<string, ImageSearchSource>();

export function createGalleryHistoryKey() {
  return Array.from(crypto.getRandomValues(new Uint32Array(4)), value => value.toString(16).padStart(8, "0")).join("");
}

export async function storeImageSearchSource(source: ImageSearchSource): Promise<StoredSource> {
  return source.kind === "gallery" ? source : {
    kind: "upload", name: source.file.name, type: source.file.type,
    bytes: new Uint8Array(await source.file.arrayBuffer()),
  };
}

export function restoreImageSearchSource(entry: GalleryHistoryEntry): ImageSearchSource | null {
  if (!entry.source) return null;
  const cached = sources.get(entry.key);
  if (cached) return cached;
  const source: ImageSearchSource = entry.source.kind === "gallery" ? entry.source
    : { kind: "upload", file: new File([entry.source.bytes], entry.source.name, { type: entry.source.type }) };
  sources.set(entry.key, source);
  if (sources.size > 16) sources.delete(sources.keys().next().value!);
  return source;
}

export function readGalleryHistory(state: unknown): GalleryHistoryEntry | null {
  const entry = state && typeof state === "object" ? (state as Record<string, unknown>)[STATE_KEY] as GalleryHistoryEntry : null;
  if (!entry || entry.version !== 1 || typeof entry.key !== "string" || typeof entry.search !== "string"
    || typeof entry.seed !== "string" || !entry.filters
    || !["all", "photo", "live", "video"].includes(entry.filters.kind)
    || !["all", "landscape", "portrait", "square"].includes(entry.filters.orientation)
    || !["timeline", "default", "name-asc", "name-desc", "newest", "oldest", "explore"].includes(entry.filters.sort)) return null;
  if (entry.location && (!["library", "albums", "favorites", "trash"].includes(entry.location.section)
    || typeof entry.location.path !== "string")) return null;
  const source = entry.source;
  if (source !== null && (!source || (source.kind === "gallery"
    ? typeof source.imageId !== "string" || (source.image !== undefined && !isGalleryImage(source.image))
    : source.kind !== "upload" || typeof source.name !== "string" || typeof source.type !== "string" || !(source.bytes instanceof Uint8Array)))) return null;
  const position = entry.position;
  if (position && (!Number.isSafeInteger(position.offset) || position.offset < 0 || !position.anchor
    || typeof position.anchor.imageId !== "string" || !Number.isFinite(position.anchor.cardRatio)
    || !Number.isFinite(position.anchor.viewportRatio) || !Number.isFinite(position.anchor.fallbackScrollY))) return null;
  const results = entry.results;
  if (results && (!Array.isArray(results.images) || !results.images.every(isGalleryImage)
    || !Number.isSafeInteger(results.total) || results.total < 0
    || (results.nextOffset !== null && (!Number.isSafeInteger(results.nextOffset) || results.nextOffset < 0)))) return null;
  return entry;
}

export function withGalleryHistory(entry: GalleryHistoryEntry, state: unknown = window.history.state): Record<string, unknown> {
  return { ...(state && typeof state === "object" ? state : {}), [STATE_KEY]: entry };
}

export function galleryHistoryUrl(entry: GalleryHistoryEntry): string {
  if (entry.source) return `/?view=similar&source=${encodeURIComponent(entry.source.kind === "gallery" ? entry.source.imageId : "upload")}`;
  const location = entry.location;
  if (location?.section === "albums") return `/?view=albums${location.path ? `&album=${encodeURIComponent(location.path)}` : ""}`;
  return location && location.section !== "library" ? `/?view=${location.section}` : "/";
}
