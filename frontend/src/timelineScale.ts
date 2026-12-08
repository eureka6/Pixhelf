import type { TimelineDay } from "./types";

const DAY_MS = 86_400_000;
const ROUNDING_TOLERANCE = 1e-7;
const clamp = (value: number, max: number) => Math.max(0, Math.min(max, value));

function indexAtOrBefore(values: number[], value: number): number {
  let low = 0, high = values.length;
  while (low < high) {
    const middle = (low + high) >>> 1;
    if (values[middle] <= value) low = middle + 1;
    else high = middle;
  }
  return Math.max(0, low - 1);
}

export function createTimelineScale(days: TimelineDay[]) {
  const offsets = days.map(day => day.offset);
  const indexAtOffset = (offset: number) => indexAtOrBefore(offsets, offset);
  const last = days.at(-1);
  const extent = last ? Math.max(1, last.offset + last.count - 1) : 1;
  const byPhoto = {
    indexAtOffset,
    positionAtOffset: (offset: number) => clamp(offset / extent, 1) * 100,
    positionAtDate: (_date: string): number | undefined => undefined,
    offsetAtPosition: (position: number) => Math.floor(clamp(position / 100, 1) * extent + ROUNDING_TOLERANCE),
  };
  if (!last || days.length < 2) return byPhoto;

  const hasUnknown = last.date === "unknown";
  const latest = Date.parse(`${days[0].date}T00:00:00Z`);
  const dated = hasUnknown ? days.slice(0, -1) : days;
  const coordinateAtDate = (date: string) => (latest - Date.parse(`${date}T00:00:00Z`)) / DAY_MS;
  const starts = dated.map(day => coordinateAtDate(day.date));
  if (starts.some((start, i) => !Number.isFinite(start) || (i > 0 && start <= starts[i - 1]))) return byPhoto;

  const earliest = dated[dated.length - 1];
  const sameYear = earliest.date.slice(0, 4) === days[0].date.slice(0, 4);
  const oldestBoundary = sameYear ? `${earliest.date.slice(0, 7)}-01` : `${earliest.date.slice(0, 4)}-01-01`;
  const datedSpan = Math.max(starts[starts.length - 1] + (earliest.count - 1) / earliest.count, coordinateAtDate(oldestBoundary));
  const unknownWidth = Math.max(1, datedSpan / 24);
  if (hasUnknown) starts.push(datedSpan + 1 + unknownWidth);
  const dayWidth = (index: number) => hasUnknown && index === days.length - 1 ? unknownWidth : 1;
  // Multiple photos share their calendar day. Leave the space between dates
  // available for seeking without stretching a day's photos over the gap.
  const coordinateAtOffset = (index: number, offset: number) => {
    const day = days[index];
    return starts[index] + clamp(offset - day.offset, day.count - 1) / day.count * dayWidth(index);
  };
  const span = hasUnknown ? coordinateAtOffset(days.length - 1, extent) : datedSpan;

  return {
    indexAtOffset,
    positionAtOffset: (offset: number) => coordinateAtOffset(indexAtOffset(offset), offset) / span * 100,
    positionAtDate: (date: string) => {
      const coordinate = coordinateAtDate(date);
      return Number.isFinite(coordinate) ? clamp(coordinate / span, 1) * 100 : undefined;
    },
    offsetAtPosition: (position: number) => {
      const coordinate = clamp(position / 100, 1) * span;
      const index = indexAtOrBefore(starts, coordinate + ROUNDING_TOLERANCE);
      const day = days[index];
      const end = coordinateAtOffset(index, day.offset + day.count - 1);
      if (index + 1 < days.length && coordinate - end > starts[index + 1] - coordinate) return days[index + 1].offset;
      const fraction = (coordinate - starts[index]) / dayWidth(index);
      return day.offset + clamp(Math.floor(fraction * day.count + ROUNDING_TOLERANCE), day.count - 1);
    },
  };
}
