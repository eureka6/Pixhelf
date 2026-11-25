import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { TimelineDay } from "./types";
import { timelineDateLabel, timelineMonthLabel } from "./galleryTimeline";
import { useTimelinePosition } from "./timelinePosition";
import { useTimelineScrollVisibility } from "./useTimelineScrollVisibility";

const clamp = (value: number, max: number) => Math.max(0, Math.min(max, value));
const containsPoint = (bounds: DOMRect, x: number, y: number, padding = 0) =>
  x >= bounds.left - padding && x <= bounds.right + padding && y >= bounds.top - padding && y <= bounds.bottom + padding;
const TRACK_END_PADDING = 12;
const HOVER_ENTER_PADDING = 8;
const HOVER_EXIT_PADDING = 3;
const HOVER_ENTER_DELAY = 20;
const HOVER_HIDE_DELAY = 40;
const PREVIEW_FADE_DURATION = 80;
const LABEL_SEEK_STRIP = 8;
const TOUCH_LABEL_GAP = 48;
const withinHoverTrack = (bounds: DOMRect, x: number, y: number, near: boolean) =>
  x >= bounds.left - HOVER_ENTER_PADDING - (near ? HOVER_EXIT_PADDING : 0) && x <= bounds.right
  && y >= bounds.top - TRACK_END_PADDING && y <= bounds.bottom + TRACK_END_PADDING;
type TimelinePreview = { index: number; position: number };

export function PhotoTimeline({ days, activeDate, pending, onNavigate }: {
  days: TimelineDay[]; activeDate: string; pending: boolean; onNavigate: (day: TimelineDay, offset?: number) => void;
}) {
  const track = useRef<HTMLDivElement>(null);
  const currentLabel = useRef<HTMLSpanElement>(null);
  const previewLabel = useRef<HTMLSpanElement>(null);
  const [{ height, yearHeight, labelHeight }, setGeometry] = useState({ height: 0, yearHeight: 22, labelHeight: 24 });
  const [settledHeight, setSettledHeight] = useState(0);
  const [preview, setPreview] = useState<TimelinePreview | null>(null);
  const previewRef = useRef(preview);
  previewRef.current = preview;
  const [dragging, setDragging] = useState(false);
  const [focused, setFocused] = useState(false);
  const focusedRef = useRef(focused);
  focusedRef.current = focused;
  const [nearby, setNearby] = useState(false);
  const [fading, setFading] = useState(false);
  const [previewGrabbable, setPreviewGrabbable] = useState(false);
  const [navigationPreview, setNavigationPreview] = useState(false);
  const navigationPreviewRef = useRef(false);
  navigationPreviewRef.current = navigationPreview;
  const pointer = useRef<number | null>(null);
  const dragOffset = useRef(0);
  const hoverOffset = useRef(0);
  const dragBounds = useRef<DOMRect | null>(null);
  const pointerY = useRef(0);
  const touchPointerX = useRef<number | null>(null);
  const timer = useRef(0);
  const queuedNavigation = useRef<TimelinePreview | null>(null);
  const previewReset = useRef(0);
  const previewReleased = useRef(false);
  const pendingRef = useRef(pending);
  pendingRef.current = pending;
  const hoverPointer = useRef<(event: PointerEvent, near: boolean) => boolean>(() => false);
  const pointerOverTimeline = useRef<(x: number, y: number, near: boolean) => boolean>(() => false);
  const cancelHover = useRef<() => void>(() => {});
  const dismissHover = useRef<() => void>(() => {});
  const activateHover = useRef<() => void>(() => {});
  const lastNavigation = useRef("");
  const navigate = useRef(onNavigate);
  navigate.current = onNavigate;
  const viewport = useTimelinePosition();
  const byDate = useMemo(() => new Map(days.map((day, index) => [day.date, index])), [days]);
  const activeIndex = byDate.get(viewport?.date ?? activeDate) ?? byDate.get(activeDate) ?? 0;
  const shownIndex = clamp(preview?.index ?? activeIndex, Math.max(0, days.length - 1));
  const lastDay = days[days.length - 1];
  const count = lastDay ? lastDay.offset + lastDay.count : 0;
  const hasTimeline = count > 1;
  const scrollVisibility = useTimelineScrollVisibility(track, {
    enabled: hasTimeline, pending, dragging,
    onHide: () => {
      setFocused(false);
      dismissHover.current();
      setNavigationPreview(false);
      setPreviewGrabbable(false);
      clearPreview();
    },
  });
  const extent = Math.max(1, count - 1);
  const position = (index: number) => (days[index]?.offset ?? 0) / extent * 100;
  // Percentage round trips must not put an exact year/day anchor one photo early.
  const offsetAtPosition = (value: number) => Math.floor(clamp(value / 100, 1) * extent + 1e-7);
  const scrollPosition = viewport && byDate.has(viewport.date) ? clamp(viewport.offset / extent, 1) * 100 : position(activeIndex);
  const previewPosition = preview?.position ?? scrollPosition;
  const visible = nearby || focused || dragging || (pending && navigationPreview && preview !== null);
  const previewVisible = (visible || fading) && preview !== null;
  const currentCovered = previewVisible && (dragging || Math.abs(previewPosition - scrollPosition) * height / 100 < labelHeight + 8);
  const positionTouchPreview = () => {
    const element = track.current;
    const label = previewLabel.current;
    const x = touchPointerX.current;
    if (!element || !label || x === null) return;
    const viewport = window.visualViewport;
    const leftEdge = (viewport?.offsetLeft ?? 0) + 8;
    const rightEdge = (viewport?.offsetLeft ?? 0) + (viewport?.width ?? window.innerWidth) - 8;
    const width = label.getBoundingClientRect().width;
    // Move only the readout: navigation and its rail marker keep the exact
    // pointer/grab position. Switch sides when the finger approaches the left.
    const left = x - TOUCH_LABEL_GAP - width >= leftEdge
      ? Math.min(x - TOUCH_LABEL_GAP - width, rightEdge - width)
      : Math.max(leftEdge, Math.min(x + TOUCH_LABEL_GAP, rightEdge - width));
    element.style.setProperty("--photo-timeline-touch-label-right", `${element.getBoundingClientRect().right - left - width}px`);
  };
  const clearPreview = () => { hoverOffset.current = 0; setFading(false); setPreview(null); };
  const endDrag = () => {
    const id = pointer.current;
    pointer.current = null;
    dragBounds.current = null;
    dragOffset.current = 0;
    touchPointerX.current = null;
    clearTimeout(timer.current);
    timer.current = 0;
    queuedNavigation.current = null;
    cancelHover.current();
    setDragging(false);
    if (id !== null && track.current?.hasPointerCapture(id)) track.current.releasePointerCapture(id);
  };
  useLayoutEffect(() => {
    if (dragging) positionTouchPreview();
  }, [dragging, preview, height]);
  useLayoutEffect(() => {
    if (pending || !previewReleased.current || pointer.current !== null) return;
    if (!previewReset.current) {
      previewReleased.current = false;
      // Pending kept the preview opaque; retain its mask for the actual fade.
      setFading(true);
      previewReset.current = window.setTimeout(() => {
        previewReset.current = 0;
        clearPreview();
      }, PREVIEW_FADE_DURATION);
    }
  }, [pending]);

  useLayoutEffect(() => {
    const element = track.current;
    if (!element) return;
    let previous: DOMRect | null = null;
    let settleTimer = 0;
    const measure = () => {
      const bounds = element.getBoundingClientRect();
      const next = { height: bounds.height,
        yearHeight: parseFloat(getComputedStyle(element).getPropertyValue("--photo-timeline-year-height")) || 22,
        labelHeight: currentLabel.current?.getBoundingClientRect().height ?? 24 };
      setGeometry(current => current.height === next.height && current.yearHeight === next.yearHeight
        && current.labelHeight === next.labelHeight ? current : next);
      if (!previous) setSettledHeight(bounds.height);
      else if (previous.height !== bounds.height) {
        clearTimeout(settleTimer);
        // Remove crowded labels immediately; add detail after resizing settles.
        setSettledHeight(current => Math.min(current, bounds.height));
        settleTimer = window.setTimeout(() => setSettledHeight(bounds.height), 160);
      }
      if (pointer.current !== null && previewRef.current && previous
        && (previous.height !== bounds.height || previous.top !== bounds.top)) {
        // A stationary pointer must keep its date when the rail changes size.
        dragOffset.current = pointerY.current - bounds.top - previewRef.current.position / 100 * bounds.height;
        hoverOffset.current = dragOffset.current;
        dragBounds.current = bounds;
      }
      previous = bounds;
      positionTouchPreview();
    };
    measure();
    const resize = new ResizeObserver(measure);
    resize.observe(element);
    window.addEventListener("resize", measure);
    window.visualViewport?.addEventListener("resize", measure);
    window.visualViewport?.addEventListener("scroll", measure);
    return () => {
      clearTimeout(settleTimer);
      resize.disconnect();
      window.removeEventListener("resize", measure);
      window.visualViewport?.removeEventListener("resize", measure);
      window.visualViewport?.removeEventListener("scroll", measure);
    };
  }, [hasTimeline]);
  useEffect(() => {
    const element = track.current;
    if (!hasTimeline || !element) {
      endDrag();
      keepPreview();
      clearPreview();
      setNearby(false);
      setFocused(false);
      return;
    }
    const rail = element.parentElement!;
    rail.dataset.mouseInput = String(matchMedia("(hover: hover) and (pointer: fine)").matches);
    let near = false;
    let enterTimer = 0;
    let hideTimer = 0;
    let fadeTimer = 0;
    let latestPointer: PointerEvent | null = null;
    const cancel = () => {
      clearTimeout(enterTimer);
      clearTimeout(hideTimer);
      clearTimeout(fadeTimer);
      enterTimer = hideTimer = fadeTimer = 0;
      latestPointer = null;
      near = false;
      setNearby(false);
      setFading(false);
    };
    cancelHover.current = cancel;
    const activate = () => {
      clearTimeout(enterTimer);
      clearTimeout(hideTimer);
      clearTimeout(fadeTimer);
      enterTimer = hideTimer = fadeTimer = 0;
      near = true;
      setFading(false);
      setNearby(true);
    };
    activateHover.current = activate;
    setNearby(false);
    const finishFade = () => {
      fadeTimer = 0;
      if (pendingRef.current && navigationPreviewRef.current) {
        previewReleased.current = true;
        return;
      }
      if (pointer.current === null) clearPreview();
    };
    const leave = () => {
      if (focusedRef.current || pointer.current !== null) return;
      clearTimeout(enterTimer);
      enterTimer = 0;
      if (!near) {
        if (!fadeTimer && !(pendingRef.current && navigationPreviewRef.current)) clearPreview();
        return;
      }
      if (hideTimer) return;
      hideTimer = window.setTimeout(() => {
        hideTimer = 0;
        near = false;
        setFading(true);
        setNearby(false);
        if (pendingRef.current && navigationPreviewRef.current) previewReleased.current = true;
        else fadeTimer = window.setTimeout(finishFade, PREVIEW_FADE_DURATION);
      }, HOVER_HIDE_DELAY);
    };
    const reveal = (event: PointerEvent) => {
      if (event.pointerType !== "mouse" || pointer.current !== null || event.buttons || focusedRef.current || scrollVisibility.hiddenRef.current) return;
      const next = hoverPointer.current(event, near);
      if (!next) { leave(); return; }
      clearTimeout(hideTimer);
      hideTimer = 0;
      if (fadeTimer) { activate(); return; }
      if (!near && !enterTimer) enterTimer = window.setTimeout(() => {
        enterTimer = 0;
        if (latestPointer && !scrollVisibility.hiddenRef.current && hoverPointer.current(latestPointer, false)) activate();
      }, HOVER_ENTER_DELAY);
    };
    const move = (event: PointerEvent) => {
      if (event.pointerType !== "mouse") return;
      rail.dataset.mouseInput = "true";
      // Update scroll protection before the preview's frame/entry delay, even
      // while the rail is hidden, so approaching it immediately reveals it.
      scrollVisibility.setHovered(pointerOverTimeline.current(event.clientX, event.clientY, near));
      if (pointer.current !== null) return;
      latestPointer = event;
      reveal(event);
    };
    const hide = () => {
      cancel();
      near = false;
      setNearby(false);
      if (pointer.current === null) {
        clearTimeout(previewReset.current);
        previewReset.current = 0;
        if (pendingRef.current && navigationPreviewRef.current) previewReleased.current = true;
        else clearPreview();
      }
    };
    dismissHover.current = hide;
    const blur = () => { rail.dataset.mouseInput = "false"; setFocused(false); endDrag(); hide(); };
    const pointerMode = (event: PointerEvent) => {
      rail.dataset.mouseInput = String(event.pointerType === "mouse");
    };
    const pointerInput = (event: PointerEvent) => {
      pointerMode(event);
      if (event.pointerType === "mouse") scrollVisibility.setHovered(pointerOverTimeline.current(event.clientX, event.clientY, near));
      setFocused(false);
      if (event.target instanceof Node && !rail.contains(event.target) && pointer.current === null) hide();
    };
    const wheel = (event: WheelEvent) => {
      rail.dataset.mouseInput = "true";
      scrollVisibility.setHovered(pointerOverTimeline.current(event.clientX, event.clientY, near));
    };
    const leaveDocument = () => { scrollVisibility.setHovered(false); leave(); };
    const listeners = new AbortController();
    document.addEventListener("pointerover", event => {
      // Layout changes can emit mouse pointerover at its old position after a
      // touch. Only actual mouse motion, a wheel or a press reopens its target.
      if (event.pointerType !== "mouse") pointerMode(event);
    }, { capture: true, signal: listeners.signal });
    document.addEventListener("pointerdown", pointerInput, { capture: true, signal: listeners.signal });
    window.addEventListener("pointermove", move, { passive: true, signal: listeners.signal });
    window.addEventListener("wheel", wheel, { passive: true, signal: listeners.signal });
    window.addEventListener("blur", blur, { signal: listeners.signal });
    document.documentElement.addEventListener("pointerleave", leaveDocument, { signal: listeners.signal });
    return () => {
      listeners.abort();
      delete rail.dataset.mouseInput;
      cancel();
      cancelHover.current = dismissHover.current = activateHover.current = () => {};
    };
  }, [hasTimeline]);
  useEffect(() => () => {
    clearTimeout(timer.current);
    clearTimeout(previewReset.current);
  }, []);

  const markHeight = Math.min(height, settledHeight);
  const marks = useMemo(() => {
    const result: { index: number; label: string }[] = [];
    let lastYear = "", lastLabel = -Infinity;
    for (let index = 0; index < days.length; index++) {
      const date = days[index].date;
      const year = date.slice(0, 4);
      if (year === lastYear) continue;
      lastYear = year;
      const y = days[index].offset / extent * markHeight;
      if (y - lastLabel < yearHeight + 12) continue;
      lastLabel = y;
      result.push({ index, label: date === "unknown" ? "未知" : year });
    }
    return result;
  }, [days, markHeight, extent, yearHeight]);

  const commit = (index: number, position?: number) => {
    clearTimeout(timer.current);
    timer.current = 0;
    queuedNavigation.current = null;
    const day = days[index];
    if (!day) return;
    const offset = position === undefined ? day.offset
      : Math.max(day.offset, Math.min(day.offset + day.count - 1, offsetAtPosition(position)));
    const key = `${day.date}:${offset}`;
    if (lastNavigation.current === key) return;
    lastNavigation.current = key;
    scrollVisibility.protectNavigation();
    navigate.current(day, offset);
  };
  const queueNavigation = (point: TimelinePreview) => {
    queuedNavigation.current = point;
    if (timer.current) return;
    // Keep updating during a continuous drag, always using the latest position.
    timer.current = window.setTimeout(() => {
      timer.current = 0;
      const next = queuedNavigation.current;
      if (pointer.current !== null && next) commit(next.index, next.position);
    }, 100);
  };
  const atPointer = (clientY: number, rect = dragBounds.current ?? track.current!.getBoundingClientRect()) => {
    const offsetY = pointer.current === null ? hoverOffset.current : dragOffset.current;
    const ratio = clamp((clientY - rect.top - offsetY) / Math.max(1, rect.height), 1);
    const offset = offsetAtPosition(ratio * 100);
    let low = 0, high = days.length;
    while (low < high) {
      const middle = (low + high) >>> 1;
      if (days[middle].offset <= offset) low = middle + 1;
      else high = middle;
    }
    return { index: Math.max(0, low - 1), position: ratio * 100 };
  };
  const overCurrentLabel = (x: number, y: number, padding = 0) => !currentCovered && currentLabel.current
    && containsPoint(currentLabel.current.getBoundingClientRect(), x, y, padding);
  pointerOverTimeline.current = (x, y, near) => {
    const bounds = track.current?.getBoundingClientRect();
    return Boolean(bounds && (withinHoverTrack(bounds, x, y, near) || overCurrentLabel(x, y, 6)));
  };
  const yearMarkAt = (target: EventTarget | null) => {
    if (!(target instanceof Element)) return null;
    const mark = target.closest<HTMLElement>('.photo-timeline-mark[data-year="true"][data-covered="false"]');
    return mark?.parentElement?.parentElement === track.current ? mark : null;
  };
  const keepPreview = () => {
    clearTimeout(previewReset.current);
    previewReset.current = 0;
    previewReleased.current = false;
  };
  const releasePreview = () => {
    previewReleased.current = true;
    if (previewReset.current) return;
    if (!pendingRef.current) setFading(true);
    previewReset.current = window.setTimeout(() => {
      previewReset.current = 0;
      if (pointer.current === null && !pendingRef.current) {
        previewReleased.current = false;
        clearPreview();
      }
    }, HOVER_HIDE_DELAY + PREVIEW_FADE_DURATION);
  };
  hoverPointer.current = (event, near) => {
    const bounds = track.current?.getBoundingClientRect();
    if (!bounds || scrollVisibility.hiddenRef.current) return false;
    // Only stationary targets own hover. The moving preview must never grow or
    // move its own hit region underneath the pointer.
    const currentBounds = currentLabel.current?.getBoundingClientRect();
    const overCurrent = !currentCovered && currentBounds && containsPoint(currentBounds, event.clientX, event.clientY, 6);
    const overYear = yearMarkAt(event.target) !== null;
    const overTrack = withinHoverTrack(bounds, event.clientX, event.clientY, near);
    // The current label remains directly grabbable outside the rail, but must
    // not extend the hover region or revive a preview after a sideways exit.
    if (!overTrack && !overYear) return false;
    keepPreview();
    const grabbingCurrent = overCurrent && currentBounds && event.clientX < currentBounds.right - LABEL_SEEK_STRIP;
    if (!grabbingCurrent && overTrack && event.clientX >= bounds.left - HOVER_ENTER_PADDING) {
      setPreviewGrabbable(false);
      setNavigationPreview(false);
      setPreview(atPointer(event.clientY, bounds));
    }
    return true;
  };
  const beginDrag = (event: React.PointerEvent<HTMLDivElement>) => {
    const element = track.current;
    if (!element || !event.isPrimary || event.button !== 0) return;
    event.preventDefault();
    // Both mouse hit regions share navigation, pointer capture and cleanup.
    endDrag();
    keepPreview();
    scrollVisibility.reveal();
    setNavigationPreview(true);
    setPreviewGrabbable(event.pointerType !== "mouse");
    element.focus({ preventScroll: true });
    setFocused(false);
    const bounds = element.getBoundingClientRect();
    dragBounds.current = bounds;
    const yearMark = yearMarkAt(event.target);
    const yearIndex = yearMark ? Number(yearMark.dataset.index) : null;
    // Grabbing a label preserves its offset; the rest of the rail seeks
    // directly to the pointer, including the narrow strip beside labels.
    const label = event.target instanceof Element ? event.target.closest(".photo-timeline-date") : null;
    const grabbingLabel = label && (label === currentLabel.current || label === previewLabel.current)
      && (event.pointerType !== "mouse" || event.clientX < label.getBoundingClientRect().right - LABEL_SEEK_STRIP);
    // Derive the grab anchor from its logical position. Rounded DOM pixels can
    // otherwise turn an exact day boundary into the preceding photo on press.
    const grabbedPosition = label === currentLabel.current ? scrollPosition : previewPosition;
    const renderedTop = bounds.top + grabbedPosition / 100 * bounds.height;
    dragOffset.current = yearIndex !== null ? event.clientY - (bounds.top + position(yearIndex) / 100 * bounds.height)
      : grabbingLabel ? event.clientY - renderedTop : 0;
    hoverOffset.current = event.pointerType === "mouse" ? dragOffset.current : 0;
    element.setPointerCapture(event.pointerId);
    pointer.current = event.pointerId;
    pointerY.current = event.clientY;
    touchPointerX.current = event.pointerType === "mouse" ? null : event.clientX;
    lastNavigation.current = "";
    setDragging(true);
    const point = yearIndex !== null ? { index: yearIndex, position: position(yearIndex) }
      : grabbingLabel ? { index: label === currentLabel.current ? activeIndex : shownIndex, position: grabbedPosition }
      : atPointer(event.clientY);
    setPreview(point);
    if (!grabbingLabel) {
      if (event.pointerType === "mouse") commit(point.index, point.position);
      else queueNavigation(point);
    }
  };
  if (!hasTimeline) return null;

  const positionedMarks = marks.map(mark => {
    const top = position(mark.index), y = top * height / 100;
    const distance = y - previewPosition * height / 100;
    const currentDistance = y - scrollPosition * height / 100;
    const halfHeight = yearHeight / 2;
    const covered = (previewVisible && distance > -labelHeight - halfHeight - 8 && distance < halfHeight + 8)
      || (!currentCovered && currentDistance > -labelHeight - halfHeight - 8 && currentDistance < halfHeight + 8);
    return { ...mark, top, y, covered };
  });
  const yearGaps: [number, number][] = positionedMarks.filter(mark => !mark.covered)
    .map(mark => [mark.y - yearHeight / 2 - 2, mark.y + yearHeight / 2 + 2]);
  const gaps = [...yearGaps];
  // Cut the axis around translucent labels instead of painting a line behind them.
  for (const value of [!currentCovered ? scrollPosition : null, previewVisible ? previewPosition : null]) {
    if (value === null) continue;
    const y = value * height / 100;
    gaps.push([y - labelHeight - 1, y + 3]);
  }
  const mergedGaps: [number, number][] = [];
  for (const [from, to] of gaps.sort((a, b) => a[0] - b[0])) {
    const start = clamp(from, height), end = clamp(to, height);
    if (end <= start) continue;
    const previous = mergedGaps[mergedGaps.length - 1];
    if (previous && start <= previous[1]) previous[1] = Math.max(previous[1], end);
    else mergedGaps.push([start, end]);
  }
  const axisMask = `linear-gradient(to bottom, #000 0px, ${mergedGaps.flatMap(([start, end]) =>
    [`#000 ${start}px`, `transparent ${start}px`, `transparent ${end}px`, `#000 ${end}px`]).concat(`#000 ${height}px`).join(", ")})`;

  return <aside className="photo-timeline" aria-label="照片时间轴"
    style={{ "--photo-timeline-hover-padding": `${HOVER_ENTER_PADDING}px`,
      "--photo-timeline-hover-exit-padding": `${HOVER_ENTER_PADDING + HOVER_EXIT_PADDING}px` }}
    data-visible={visible} data-scroll-hidden={scrollVisibility.hidden}
    data-hovered={nearby}
    data-touch-dragging={dragging && touchPointerX.current !== null}
    data-preview-grabbable={previewGrabbable}
    data-keyboard-focused={focused} data-current-covered={currentCovered}
    data-interacting={preview !== null || focused || dragging} data-dragging={dragging} data-previewing={preview !== null}>
    <span id="photo-timeline-help" className="sr-only">方向键逐日浏览，仅一天时逐张移动。Page Up 和 Page Down 按月跳转，Home 回到最新，End 前往最早。</span>
    <div className="photo-timeline-mouse-target" aria-hidden="true" onPointerDown={event => {
      if (event.pointerType === "mouse") beginDrag(event);
      else dismissHover.current();
    }} />
    <div ref={track} className="photo-timeline-track" role="slider" tabIndex={0}
      style={{ "--photo-timeline-axis-mask": axisMask }}
      aria-label="按日期浏览照片" aria-orientation="vertical" aria-valuemin={0} aria-valuemax={extent}
      aria-valuenow={offsetAtPosition(scrollPosition)} aria-valuetext={timelineDateLabel(days[activeIndex].date, true)}
      aria-controls="photo-timeline-gallery"
      aria-describedby="photo-timeline-help"
      onFocus={event => {
        keepPreview();
        const keyboard = event.currentTarget.matches(":focus-visible");
        setFocused(keyboard);
        if (keyboard) scrollVisibility.reveal();
        lastNavigation.current = "";
      }}
      onBlur={() => { setFocused(false); if (pointer.current === null) releasePreview(); }}
      onPointerDown={beginDrag}
      onPointerMove={event => {
        if (pointer.current !== event.pointerId) return;
        if (event.pointerType === "mouse" && !(event.buttons & 1)) {
          endDrag();
          releasePreview();
          return;
        }
        pointerY.current = event.clientY;
        if (touchPointerX.current !== null) {
          touchPointerX.current = event.clientX;
          positionTouchPreview();
        }
        // Paint the handle from this input event; only gallery navigation is throttled.
        const point = atPointer(event.clientY);
        setPreview(point);
        queueNavigation(point);
      }}
      onPointerUp={event => {
        if (pointer.current !== event.pointerId) return;
        const point = atPointer(event.clientY);
        endDrag();
        commit(point.index, point.position);
        const bounds = event.currentTarget.getBoundingClientRect();
        const hovering = event.pointerType === "mouse" && (withinHoverTrack(bounds, event.clientX, event.clientY, true)
          || overCurrentLabel(event.clientX, event.clientY, 6));
        setPreview(point);
        if (hovering) activateHover.current();
        else releasePreview();
      }}
      onPointerCancel={event => {
        if (pointer.current !== event.pointerId) return;
        endDrag();
        keepPreview();
        clearPreview();
      }}
      onLostPointerCapture={event => {
        if (pointer.current !== event.pointerId || event.currentTarget.hasPointerCapture(event.pointerId)) return;
        endDrag();
        releasePreview();
      }}
      onKeyDown={event => {
        let index = clamp(preview?.index ?? activeIndex, days.length - 1);
        let nextPosition: number | undefined;
        if (days.length === 1 && ["ArrowUp", "ArrowLeft", "ArrowDown", "ArrowRight", "PageUp", "PageDown"].includes(event.key)) {
          const direction = ["ArrowUp", "ArrowLeft", "PageUp"].includes(event.key) ? -1 : 1;
          const step = event.key.startsWith("Page") ? Math.max(1, Math.ceil(count / 10)) : 1;
          nextPosition = clamp(Math.round(previewPosition / 100 * extent) + direction * step, extent) / extent * 100;
        } else if (event.key === "ArrowUp" || event.key === "ArrowLeft") index--;
        else if (event.key === "ArrowDown" || event.key === "ArrowRight") index++;
        else if (event.key === "Home") { index = 0; nextPosition = 0; }
        else if (event.key === "End") { index = days.length - 1; nextPosition = 100; }
        else if (event.key === "PageUp" || event.key === "PageDown") {
          const direction = event.key === "PageUp" ? -1 : 1;
          const month = days[index].date.slice(0, 7);
          do { index += direction; } while (index > 0 && index < days.length - 1 && days[index].date.startsWith(month));
        } else if (event.key !== "Enter" && event.key !== " ") return;
        event.preventDefault();
        endDrag();
        keepPreview();
        scrollVisibility.reveal();
        setNavigationPreview(true);
        setPreviewGrabbable(false);
        hoverOffset.current = 0;
        setFocused(true);
        index = clamp(index, days.length - 1);
        nextPosition ??= position(index);
        setPreview({ index, position: nextPosition });
        lastNavigation.current = "";
        commit(index, nextPosition);
      }}>
      <div className="photo-timeline-marks" aria-hidden="true">
        {positionedMarks.map(mark => <span key={mark.index} className="photo-timeline-mark" data-year="true" data-index={mark.index}
          data-covered={mark.covered} style={{ top: `${mark.top}%` }}><span>{mark.label}</span></span>)}
      </div>
      <span className="photo-timeline-current" aria-hidden="true" style={{ top: `${scrollPosition}%` }}>
        <span ref={currentLabel} className="photo-timeline-date photo-timeline-current-date"><span>{timelineMonthLabel(days[activeIndex].date)}</span></span>
      </span>
      {preview && <span className="photo-timeline-preview" aria-hidden="true"
        style={{ top: `${preview.position}%` }}>
        <span ref={previewLabel} className="photo-timeline-date photo-timeline-preview-date">{timelineMonthLabel(days[shownIndex].date)}</span>
      </span>}
    </div>
  </aside>;
}
