import type { Album, BootstrapData, GalleryImage, GallerySummary, GalleryTimeline, ImagesPage,
  PhotoDetails, ThumbnailStatus, VideoMetadata } from "../types";

type JsonObject = Record<string, unknown>;

function isObject(value: unknown): value is JsonObject {
  return typeof value === "object" && value !== null;
}

function isNonNegativeInteger(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

function isPositiveInteger(value: unknown): value is number {
  return isNonNegativeInteger(value) && value > 0;
}

function isAlbum(value: unknown): value is Album {
  return isObject(value)
    && typeof value.path === "string"
    && typeof value.name === "string"
    && isNonNegativeInteger(value.count)
    && (value.cover === null || typeof value.cover === "string")
    && (value.previews === undefined || (Array.isArray(value.previews)
      && value.previews.length <= 3 && value.previews.every(id => typeof id === "string")));
}

export function isGalleryImage(value: unknown): value is GalleryImage {
  return isObject(value)
    && typeof value.id === "string"
    && typeof value.name === "string"
    && (value.motion === undefined || typeof value.motion === "string")
    && (value.date === undefined || (typeof value.date === "string" && /^\d{4}-\d{2}-\d{2}$/.test(value.date)))
    && (value.video === undefined || isVideoMetadata(value.video))
    && (value.playback === undefined || typeof value.playback === "string")
    && (value.preview === undefined || typeof value.preview === "string")
    && (value.display === undefined || typeof value.display === "string")
    && (value.cloud === undefined || typeof value.cloud === "boolean")
    && (value.originalSize === undefined || isNonNegativeInteger(value.originalSize))
    && isPositiveInteger(value.width)
    && isPositiveInteger(value.height);
}

function isVideoMetadata(value: unknown): value is VideoMetadata {
  const positiveOrNull = (number: unknown) => number === null
    || (typeof number === "number" && Number.isFinite(number) && number > 0);
  return isObject(value) && positiveOrNull(value.duration) && positiveOrNull(value.frameRate)
    && typeof value.codec === "string" && typeof value.container === "string"
    && (value.audioCodec === null || typeof value.audioCodec === "string");
}

export function isGallerySummary(value: unknown): value is GallerySummary {
  return isObject(value)
    && isNonNegativeInteger(value.total)
    && Array.isArray(value.albums)
    && value.albums.every(isAlbum)
    && typeof value.revision === "string"
    && (value.initializing === undefined || typeof value.initializing === "boolean");
}

export function isImagesPage(value: unknown): value is ImagesPage {
  return isObject(value)
    && Array.isArray(value.items)
    && value.items.every(isGalleryImage)
    && isNonNegativeInteger(value.total)
    && isNonNegativeInteger(value.offset)
    && isPositiveInteger(value.limit)
    && (value.nextOffset === null || (isNonNegativeInteger(value.nextOffset)
      && value.nextOffset > value.offset && value.nextOffset < value.total));
}

export function isGalleryTimeline(value: unknown): value is GalleryTimeline {
  if (!isObject(value) || typeof value.revision !== "string" || !isNonNegativeInteger(value.total)
    || !Array.isArray(value.days)) return false;
  let offset = 0;
  const valid = value.days.every(day => {
    if (!isObject(day) || typeof day.date !== "string" || !/^(\d{4}-\d{2}-\d{2}|unknown)$/.test(day.date)
      || !isPositiveInteger(day.count) || day.offset !== offset) return false;
    offset += day.count;
    return Number.isSafeInteger(offset);
  });
  return valid && offset === value.total;
}

function isHistogramChannel(value: unknown): value is number[] {
  return Array.isArray(value)
    && value.length === 256
    && value.every(isNonNegativeInteger);
}

export function isPhotoDetails(value: unknown): value is PhotoDetails {
  return isObject(value)
    && isNonNegativeInteger(value.fileSize)
    && isNonNegativeInteger(value.modifiedMs)
    && Array.isArray(value.exif)
    && value.exif.every((field) => isObject(field)
      && typeof field.label === "string"
      && typeof field.value === "string")
    && (value.video === undefined || isVideoMetadata(value.video))
    && (value.histogram === null || (isObject(value.histogram)
    && isHistogramChannel(value.histogram.red)
    && isHistogramChannel(value.histogram.green)
    && isHistogramChannel(value.histogram.blue)
    && isHistogramChannel(value.histogram.luminance)));
}

export function isThumbnailStatus(value: unknown): value is ThumbnailStatus {
  return isObject(value)
    && isNonNegativeInteger(value.total)
    && isNonNegativeInteger(value.ready)
    && isNonNegativeInteger(value.queued)
    && isNonNegativeInteger(value.processing)
    && isNonNegativeInteger(value.failed)
    && typeof value.initialBatchReady === "boolean"
    && typeof value.backgroundComplete === "boolean"
    && (value.videos === undefined || (isObject(value.videos)
      && isBackgroundJobStatus(value.videos.playback) && isBackgroundJobStatus(value.videos.preview)))
    && isObject(value.textSearch)
    && typeof value.textSearch.enabled === "boolean"
    && isBackgroundJobStatus(value.textSearch);
}

function isBackgroundJobStatus(value: unknown): boolean {
  return isObject(value) && [value.total, value.ready, value.queued, value.processing, value.failed].every(isNonNegativeInteger)
    && typeof value.backgroundComplete === "boolean";
}

export function isBootstrapData(value: unknown): value is BootstrapData {
  return isObject(value)
    && isGallerySummary(value.summary)
    && isThumbnailStatus(value.status)
    && isImagesPage(value.images);
}
