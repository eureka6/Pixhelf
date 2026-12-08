import { useEffect, type RefObject } from "react";
import { clearCardFeedback } from "./cardInteraction";

const EDGE_WIDTH = 48;
const DIRECTION_SLOP = 8;
const MINIMUM_SWIPE = 24;
const OPEN_DISTANCE = 96;
const VELOCITY_WINDOW = 80;
const MOMENTUM_MS = 110;
const MAX_VELOCITY = .75;

type Swipe = {
  id: number;
  startX: number;
  startY: number;
  lastX: number;
  lastTime: number;
  velocity: number;
  dragging: boolean;
  drawerWidth: number;
};

export function useMobileSidebarSwipe(
  rootRef: RefObject<HTMLDivElement | null>,
  enabled: boolean,
  onStart: () => void,
  onEnd: (open: boolean) => void,
) {
  useEffect(() => {
    const root = rootRef.current;
    if (!enabled || !root) return;

    let swipe: Swipe | null = null;
    let frame = 0;
    let viewportWidth = document.documentElement.clientWidth;
    const paint = () => {
      frame = 0;
      if (!swipe?.dragging) return;
      swipe.drawerWidth ||= root.querySelector<HTMLElement>(".mobile-sidebar")?.offsetWidth ?? 0;
      const distance = Math.max(0, swipe.lastX - swipe.startX);
      root.style.setProperty("--mobile-sidebar-swipe-offset", `${distance}px`);
      if (swipe.drawerWidth) {
        root.style.setProperty("--mobile-sidebar-swipe-progress", String(Math.min(1, distance / swipe.drawerWidth)));
      } else {
        frame = requestAnimationFrame(paint);
      }
    };
    const finish = (open: boolean) => {
      const current = swipe;
      swipe = null;
      cancelAnimationFrame(frame);
      frame = 0;
      if (current?.dragging) onEnd(open);
    };
    const cancel = () => {
      const id = swipe?.id;
      finish(false);
      if (id !== undefined && root.hasPointerCapture(id)) root.releasePointerCapture(id);
    };

    const down = (event: PointerEvent) => {
      if (event.pointerType !== "touch") return;
      if (swipe) { cancel(); return; }
      const target = event.target;
      const edge = window.visualViewport?.offsetLeft ?? 0;
      if (!event.isPrimary || !(target instanceof Element) || !target.closest(".content")
        || event.clientX - edge < 0 || event.clientX - edge > EDGE_WIDTH
        || target.closest(".photo-card-select, .photo-card-controls, .album-select, .timeline-day-select, input, textarea, select, [contenteditable]")
        || root.querySelector(".mobile-nav-layer, dialog[open], .photo-card-menu:popover-open")) return;
      swipe = {
        id: event.pointerId, startX: event.clientX, startY: event.clientY,
        lastX: event.clientX, lastTime: event.timeStamp, velocity: 0, dragging: false, drawerWidth: 0,
      };
    };
    const move = (event: PointerEvent) => {
      const current = swipe;
      if (!current || event.pointerId !== current.id) return;
      if (!current.dragging) {
        const x = event.clientX - current.startX;
        const y = Math.abs(event.clientY - current.startY);
        if (Math.max(Math.abs(x), y) < DIRECTION_SLOP) return;
        if (x < DIRECTION_SLOP || x < y * 1.25) { finish(false); return; }
        current.dragging = true;
        clearCardFeedback();
        // Keep the gesture active as the drawer moves under the finger.
        root.setPointerCapture(current.id);
        root.style.setProperty("--mobile-sidebar-swipe-offset", `${x}px`);
        root.style.setProperty("--mobile-sidebar-swipe-progress", "0");
        onStart();
      }
      const elapsed = Math.max(8, event.timeStamp - current.lastTime);
      current.velocity = elapsed > VELOCITY_WINDOW ? 0 : (event.clientX - current.lastX) / elapsed;
      current.lastX = event.clientX;
      current.lastTime = event.timeStamp;
      if (!frame) frame = requestAnimationFrame(paint);
    };
    const up = (event: PointerEvent) => {
      const current = swipe;
      if (!current || event.pointerId !== current.id) return;
      const distance = event.clientX - current.startX;
      const velocity = event.timeStamp - current.lastTime <= VELOCITY_WINDOW
        ? Math.max(-MAX_VELOCITY, Math.min(MAX_VELOCITY, current.velocity)) : 0;
      finish(distance >= MINIMUM_SWIPE && distance + velocity * MOMENTUM_MS >= OPEN_DISTANCE);
    };
    const pointerCancelled = (event: PointerEvent) => {
      if (event.pointerId === swipe?.id) finish(false);
    };

    const listeners = new AbortController();
    const capture = { capture: true, signal: listeners.signal };
    root.addEventListener("pointerdown", down, capture);
    window.addEventListener("pointermove", move, { ...capture, passive: true });
    window.addEventListener("pointerup", up, capture);
    window.addEventListener("pointercancel", pointerCancelled, capture);
    root.addEventListener("lostpointercapture", event => {
      if (event.target === root) pointerCancelled(event);
    }, capture);
    window.addEventListener("blur", cancel, { signal: listeners.signal });
    document.addEventListener("visibilitychange", () => { if (document.hidden) cancel(); }, { signal: listeners.signal });
    window.addEventListener("resize", () => {
      const width = document.documentElement.clientWidth;
      if (width !== viewportWidth) { viewportWidth = width; cancel(); }
    }, { signal: listeners.signal });
    return () => { listeners.abort(); cancel(); };
  }, [rootRef, enabled, onStart, onEnd]);
}
