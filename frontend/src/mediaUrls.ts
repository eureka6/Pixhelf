import type { GalleryImage } from "./types";

export function isAnimatedImage(image: GalleryImage): boolean {
  return /\.gif$/i.test(image.name);
}

export function isLiveImage(image: GalleryImage): boolean {
  return Boolean(image.motion);
}

export function viewerThumbnailUrl(image: GalleryImage): string {
  return `/api/images/${encodeURIComponent(image.id)}/thumbnail`;
}

export function originalImageUrl(image: GalleryImage): string {
  if (image.cloud) return `/api/images/${encodeURIComponent(image.id)}/original?download=true`;
  const extension = image.name.slice(image.name.lastIndexOf(".") + 1).toLowerCase();
  return `/api/images/${encodeURIComponent(image.id)}.${encodeURIComponent(extension)}`;
}

export function viewerOriginalUrl(image: GalleryImage, attempt = 0): string {
  const url = image.display ?? (image.cloud ? `/api/images/${encodeURIComponent(image.id)}/original` : originalImageUrl(image));
  return attempt ? `${url}?retry=${attempt}` : url;
}
