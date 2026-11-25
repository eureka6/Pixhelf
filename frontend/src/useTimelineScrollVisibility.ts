import type { RefObject } from "react";
import { useCallback, useEffect, useRef, useState } from "react";

const SCROLL_SETTLE_MS = 400;

export function useTimelineScrollVisibility(track: RefObject<HTMLDivElement | null>, options: {
  enabled: boolean;
  pending: boolean;
  dragging: boolean;
  onHide: () => void;
}) {
  const latest = useRef(options);
  latest.current = options;
  const [hidden, setHidden] = useState(false);
  const hiddenRef = useRef(false);
  const mouseHovered = useRef(false);
  const lastExternalScroll = useRef(-Infinity);
  const ownNavigation = useRef(false);
  const restoreTimer = useRef(0);
  const navigationTimer = useRef(0);
  const reveal = useCallback(() => {
    clearTimeout(restoreTimer.current);
    restoreTimer.current = 0;
    hiddenRef.current = false;
    setHidden(false);
  }, []);
  const hideUntilSettled = useCallback(() => {
    if (!latest.current.enabled || mouseHovered.current || latest.current.dragging || ownNavigation.current) return;
    const remaining = SCROLL_SETTLE_MS - (performance.now() - lastExternalScroll.current);
    if (remaining <= 0) return;
    if (!hiddenRef.current) {
      hiddenRef.current = true;
      setHidden(true);
      latest.current.onHide();
    }
    clearTimeout(restoreTimer.current);
    restoreTimer.current = window.setTimeout(reveal, remaining);
  }, [reveal]);
  const setHovered = useCallback((hovered: boolean) => {
    const next = latest.current.enabled && hovered;
    if (mouseHovered.current === next) return;
    mouseHovered.current = next;
    if (next) reveal();
    else hideUntilSettled();
  }, [reveal, hideUntilSettled]);
  const settleNavigation = useCallback(() => {
    clearTimeout(navigationTimer.current);
    navigationTimer.current = window.setTimeout(() => {
      navigationTimer.current = 0;
      if (!latest.current.pending && !latest.current.dragging) ownNavigation.current = false;
    }, SCROLL_SETTLE_MS);
  }, []);
  const protectNavigation = useCallback(() => {
    ownNavigation.current = true;
    lastExternalScroll.current = -Infinity;
    reveal();
    settleNavigation();
  }, [reveal, settleNavigation]);

  useEffect(() => {
    // An async jump can scroll only after its data and layout have arrived.
    if (ownNavigation.current && !options.pending && !options.dragging) settleNavigation();
  }, [options.pending, options.dragging, settleNavigation]);

  useEffect(() => {
    if (!options.enabled) {
      ownNavigation.current = false;
      mouseHovered.current = false;
      lastExternalScroll.current = -Infinity;
      reveal();
      return;
    }
    const listeners = new AbortController();
    const { signal } = listeners;
    const externalIntent = () => {
      if (latest.current.dragging) return;
      ownNavigation.current = false;
      clearTimeout(navigationTimer.current);
    };
    const scroll = () => {
      if (latest.current.dragging || ownNavigation.current) {
        if (ownNavigation.current) settleNavigation();
        return;
      }
      // Track scrolling even while hovered so leaving during momentum can hide
      // again without starting a fresh, full settle delay.
      lastExternalScroll.current = performance.now();
      if (mouseHovered.current) reveal();
      else hideUntilSettled();
    };
    const down = (event: PointerEvent) => {
      if (event.pointerType !== "mouse") setHovered(false);
      if (!(event.target instanceof Node) || !track.current?.contains(event.target)) externalIntent();
    };
    const key = (event: KeyboardEvent) => {
      if (event.target instanceof Node && track.current?.contains(event.target)
        && ["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "PageUp", "PageDown", "Home", "End"].includes(event.key)) return;
      if (["ArrowUp", "ArrowDown", "PageUp", "PageDown", "Home", "End", " "].includes(event.key)) externalIntent();
    };
    window.addEventListener("scroll", scroll, { passive: true, signal });
    window.addEventListener("wheel", externalIntent, { passive: true, signal });
    window.addEventListener("blur", () => setHovered(false), { signal });
    document.addEventListener("pointerdown", down, { capture: true, signal });
    document.addEventListener("keydown", key, { capture: true, signal });
    return () => { listeners.abort(); clearTimeout(restoreTimer.current); clearTimeout(navigationTimer.current); };
  }, [options.enabled, track, reveal, settleNavigation, hideUntilSettled, setHovered]);

  return { hidden, hiddenRef, reveal, protectNavigation, setHovered };
}
