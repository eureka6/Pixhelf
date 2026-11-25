import type { RefObject } from "react";
import { useLayoutEffect, useRef } from "react";
import type { GalleryMetrics } from "./galleryMetrics";
import { layoutJustifiedImages, type JustifiedItem } from "./justified";
import type { GalleryImage } from "./types";
import { updateTimelinePosition } from "./timelinePosition";

export type TimelineNavigation = { date: string; token: number; offset?: number };
export type TimelineGroup = {
  date: string; start: number; end: number; top: number; height: number;
  left: number; width: number; headingHeight: number;
};
export type TimelineMonth = { date: string; top: number; height: number; left: number; width: number };
const imageDate = (image: GalleryImage) => image.date ?? "unknown";

const dayFormatter = new Intl.DateTimeFormat("zh-CN", { month: "long", day: "numeric", weekday: "short", timeZone: "UTC" });
const fullFormatter = new Intl.DateTimeFormat("zh-CN", { year: "numeric", month: "long", day: "numeric", timeZone: "UTC" });
const localDayKey = (date: Date) => `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
export const timelineMonthLabel = (date: string) => date === "unknown" ? "日期未知" : `${date.slice(0, 4)}年${Number(date.slice(5, 7))}月`;

export function timelineDateLabel(date: string, full = false): string {
  if (date === "unknown") return "日期未知";
  const value = new Date(`${date}T12:00:00Z`);
  if (!Number.isFinite(value.getTime())) return "日期未知";
  if (full) return fullFormatter.format(value);
  const today = new Date();
  if (date === localDayKey(today)) return "今天";
  const yesterday = new Date(today);
  yesterday.setDate(today.getDate() - 1);
  if (date === localDayKey(yesterday)) return "昨天";
  // The month heading already supplies the year, including for older photos.
  return dayFormatter.format(value);
}

export function layoutTimelineImages(images: GalleryImage[], metrics: GalleryMetrics, timeline: boolean) {
  const groups: TimelineGroup[] = [];
  const months: TimelineMonth[] = [];
  if (!timeline) return { ...layoutJustifiedImages(images, metrics), groups, months };
  const items: JustifiedItem<GalleryImage>[] = [];
  if (metrics.width <= 0 || !images.length) return { items, groups, months, height: 0, rowCount: 0 };
  const narrow = metrics.width <= 720;
  const headingHeight = narrow ? 32 : 36;
  const monthHeight = narrow ? 48 : 52;
  const dateGap = narrow ? 12 : 16;
  let height = 0, rowCount = 0;
  let group: TimelineGroup | undefined;
  // Months always start a new row; dates inside each month break according
  // to their photo proportions, allowing sparse days to share a row.
  for (let start = 0; start < images.length;) {
    const month = imageDate(images[start]).slice(0, 7);
    let end = start + 1;
    while (end < images.length && imageDate(images[end]).slice(0, 7) === month) end++;
    const preferredBreaks = new Set<number>();
    for (let index = start + 1; index < end; index++) {
      if (imageDate(images[index]) !== imageDate(images[index - 1])) preferredBreaks.add(index - start);
    }
    const section = layoutJustifiedImages(images.slice(start, end), metrics, preferredBreaks, dateGap);
    if (start > 0) height += dateGap;
    months.push({ date: imageDate(images[start]), top: height, height: monthHeight, left: 0, width: metrics.width });
    height += monthHeight;
    let addedHeight = 0;
    for (let rowStart = 0; rowStart < section.items.length;) {
      let rowEnd = rowStart + 1;
      while (rowEnd < section.items.length && section.items[rowEnd].row === section.items[rowStart].row) rowEnd++;
      const firstDate = imageDate(section.items[rowStart].image);
      const lastDate = imageDate(section.items[rowEnd - 1].image);
      const gapAbove = rowStart === 0 ? 0 : preferredBreaks.has(rowStart) ? dateGap : metrics.gap;
      const dayTop = height + section.items[rowStart].style.top + addedHeight - gapAbove;
      if (group?.date !== firstDate || firstDate !== lastDate) addedHeight += headingHeight;
      for (let index = rowStart; index < rowEnd; index++) {
        const item = section.items[index], date = imageDate(item.image);
        // Geometry belongs to this call; offset it in place instead of copying
        // every photo through intermediate month and heading arrays.
        item.index += start;
        item.row += rowCount;
        item.style.top += height + addedHeight;
        items.push(item);
        const { style } = item;
        if (!group || group.date !== date) {
          group = { date, start: item.index, end: item.index + 1, top: dayTop,
            left: style.left, width: style.width, height: 0, headingHeight: headingHeight + gapAbove };
          groups.push(group);
        } else if (group.top === dayTop) {
          group.width = style.left + style.width - group.left;
        }
        group.end = item.index + 1;
        group.height = style.top + style.height - group.top;
      }
      rowStart = rowEnd;
    }
    height += section.height + addedHeight;
    rowCount += section.rowCount;
    start = end;
  }
  return { items, groups, months, rowCount, height };
}

export function useTimelineViewport(ref: RefObject<HTMLDivElement | null>, groups: TimelineGroup[], items: JustifiedItem<GalleryImage>[],
  enabled: boolean, navigation: TimelineNavigation | null | undefined, onDateChange?: (date: string) => void,
  offset = 0, total = offset + items.length) {
  const lastDate = useRef("");
  const navigatedDate = useRef("");
  const navigatedScroll = useRef(0);
  const navigatedOffset = useRef(0);
  const handledNavigation = useRef<number | null>(null);
  const navigationGroup = enabled && navigation && handledNavigation.current !== navigation.token
    ? groups.find(group => group.date === navigation.date) : undefined;
  const navigationIndex = navigationGroup && navigation
    ? navigation.offset === undefined ? navigationGroup.start : navigation.offset - offset : undefined;
  useLayoutEffect(() => {
    const gallery = ref.current;
    if (!enabled || !gallery || !items.length) return;
    let frame = 0;
    const inset = Number.parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--topbar-height")) || 54;
    const measure = () => {
      frame = 0;
      const position = inset + 16 - gallery.getBoundingClientRect().top;
      let low = 0, high = items.length;
      while (low < high) {
        const middle = (low + high) >>> 1;
        if (items[middle].style.top <= position) low = middle + 1;
        else high = middle;
      }
      let firstIndex = Math.max(0, low - 1);
      while (firstIndex > 0 && items[firstIndex - 1].row === items[firstIndex].row) firstIndex--;
      const first = items[firstIndex];
      let date = first.image.date ?? "unknown";
      let end = first.index + 1;
      while (end < items.length && items[end].row === first.row) end++;
      const nextTop = items[end]?.style.top ?? first.style.top + first.style.height;
      const fraction = Math.max(0, Math.min(1, (position - first.style.top) / Math.max(1, nextTop - first.style.top)));
      let progress = Math.min(total - 1, offset + first.index + fraction * (end - first.index));
      const maxScroll = Math.max(0, document.documentElement.scrollHeight - window.innerHeight);
      if (offset + items.length >= total && maxScroll > 0 && window.scrollY >= maxScroll - 1) {
        progress = total - 1;
        date = items[items.length - 1].image.date ?? "unknown";
      }
      if (navigatedDate.current && Math.abs(window.scrollY - navigatedScroll.current) < 1) {
        date = navigatedDate.current;
        progress = navigatedOffset.current;
      } else {
        navigatedDate.current = "";
      }
      updateTimelinePosition({ date, offset: progress });
      if (lastDate.current !== date) { lastDate.current = date; onDateChange?.(date); }
    };
    const schedule = () => { if (!frame) frame = requestAnimationFrame(measure); };
    const listeners = new AbortController();
    window.addEventListener("scroll", schedule, { passive: true, signal: listeners.signal });
    window.addEventListener("resize", schedule, { passive: true, signal: listeners.signal });
    window.visualViewport?.addEventListener("resize", schedule, { passive: true, signal: listeners.signal });
    const resize = new ResizeObserver(schedule);
    resize.observe(gallery.parentElement ?? gallery);
    measure();
    return () => { cancelAnimationFrame(frame); resize.disconnect(); listeners.abort(); };
  }, [enabled, items, offset, total, onDateChange, ref]);

  useLayoutEffect(() => {
    if (!enabled || !navigation || handledNavigation.current === navigation.token) return;
    const gallery = ref.current;
    const group = groups.find(group => group.date === navigation.date);
    if (!gallery || !group) return;
    const index = navigation.offset === undefined ? group.start : navigation.offset - offset;
    const target = items[index];
    if (!target) return;
    handledNavigation.current = navigation.token;
    navigatedDate.current = group.date;
    const inset = Number.parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--topbar-height")) || 54;
    const targetTop = index === group.start ? group.top : target.style.top;
    window.scrollTo({ top: Math.max(0, window.scrollY + gallery.getBoundingClientRect().top + targetTop - inset - 12), behavior: "auto" });
    navigatedScroll.current = window.scrollY;
    navigatedOffset.current = offset + index;
    updateTimelinePosition({ date: group.date, offset: navigatedOffset.current });
    lastDate.current = group.date;
    onDateChange?.(group.date);
  }, [enabled, groups, items, navigation, offset, onDateChange, ref]);
  return navigationIndex !== undefined && items[navigationIndex] ? navigationIndex : undefined;
}
