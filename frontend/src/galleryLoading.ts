import { galleryLookahead } from "./networkPolicy";

export type ThumbnailPriority = "high" | "low" | "auto";

const pending = new Map<Element, (priority: ThumbnailPriority) => void>();
let nearby: IntersectionObserver | undefined;
let visible: IntersectionObserver | undefined;

function onScreen(rect: DOMRectReadOnly): boolean {
  return rect.bottom > 0 && rect.top < window.innerHeight && rect.right > 0 && rect.left < window.innerWidth;
}

function observeNearby() {
  nearby?.disconnect();
  nearby = new IntersectionObserver(entries => {
    // Start visible requests before warming rows outside the viewport.
    entries.sort((a, b) => Number(onScreen(b.boundingClientRect)) - Number(onScreen(a.boundingClientRect)));
    for (const entry of entries) {
      if (entry.isIntersecting) pending.get(entry.target)?.(onScreen(entry.boundingClientRect) ? "high" : "low");
    }
  }, { rootMargin: `${galleryLookahead(window.innerHeight).thumbnails}px 0px` });
  for (const element of pending.keys()) nearby.observe(element);
}

export function observeGalleryThumbnail(element: Element, load: (priority: ThumbnailPriority) => void): () => void {
  if (!("IntersectionObserver" in window)) {
    load("high");
    return () => {};
  }
  pending.set(element, load);
  if (!visible) {
    visible = new IntersectionObserver(entries => {
      for (const entry of entries) if (entry.isIntersecting) pending.get(entry.target)?.("high");
    });
    observeNearby();
    window.addEventListener("resize", observeNearby);
  } else nearby!.observe(element);
  visible.observe(element);
  // Layout effects can start the whole first screen before the observer's next
  // delivery, and promote a pending low-priority request when it enters view.
  if (onScreen(element.getBoundingClientRect())) load("high");
  return () => {
    pending.delete(element);
    nearby?.unobserve(element);
    visible?.unobserve(element);
    if (!pending.size) {
      nearby?.disconnect();
      visible?.disconnect();
      nearby = visible = undefined;
      window.removeEventListener("resize", observeNearby);
    }
  };
}
