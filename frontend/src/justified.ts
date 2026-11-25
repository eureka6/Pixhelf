import type { GalleryMetrics } from "./galleryMetrics";
import type { GalleryImage } from "./types";

const SKELETON_RATIOS = [1.4, 0.72, 1, 1.55, 0.8, 1.2, 0.67, 1.35, 0.9, 1.6, 0.76, 1.1];

export type JustifiedItem<T> = {
  image: T;
  index: number;
  row: number;
  style: { left: number; top: number; width: number; height: number };
};

export function layoutJustifiedImages<T extends Pick<GalleryImage, "width" | "height">>(
  images: T[],
  { width, gap }: GalleryMetrics,
  preferredBreaks?: ReadonlySet<number>,
  boundaryGap = gap,
) {
  const items: JustifiedItem<T>[] = [];
  if (width <= 0 || !images.length) return { height: 0, rowCount: 0, items };

  const targetHeight = Math.max(160, Math.min(300, width / 2.2));
  const minSharedHeight = targetHeight * 0.85;
  const maxRowHeight = targetHeight * 1.25;
  const ratios = images.map(image => {
    const ratio = image.width / image.height;
    return Number.isFinite(ratio) && ratio > 0 ? ratio : 1;
  });
  const gapBefore = (index: number) => preferredBreaks?.has(index) ? Math.max(gap, boundaryGap) : gap;
  const spacingBefore = new Array<number>(images.length).fill(0);
  for (let index = 1; index < images.length; index++) spacingBefore[index] = spacingBefore[index - 1] + gapBefore(index);
  let rowStart = 0, ratioSum = 0, rowCount = 0, sectionFirstRow = 0, top = 0;
  // Once a date shares a row, keep all its photos together until its end.
  let sharedRowEnd = 0;
  const rowHeight = (start: number, end: number, sum: number) => (width - (spacingBefore[end - 1] - spacingBefore[start])) / sum;
  const addRow = (end: number, sum: number, sectionEnd = false) => {
    const fittedHeight = rowHeight(rowStart, end, sum);
    // A short section tail stays at a normal size, leaving space on the right.
    const height = sectionEnd && fittedHeight > maxRowHeight ? targetHeight : fittedHeight;
    let left = 0;
    for (let index = rowStart; index < end; index++) {
      const cardWidth = height * ratios[index];
      items.push({ image: images[index], index, row: rowCount, style: { left, top, width: cardWidth, height } });
      left += cardWidth + gapBefore(index + 1);
    }
    top += height + (end < images.length ? gapBefore(end) : 0);
    rowCount++;
    rowStart = end;
  };

  for (let index = 0; index < images.length; index++) {
    // A slightly shorter row can fit another sparse date without a large tail.
    // Taking just its first few photos would leave its heading on the wrong row.
    if (preferredBreaks?.has(index)) {
      let nextEnd = index + 1, nextSum = ratios[index];
      while (nextEnd < images.length && !preferredBreaks.has(nextEnd)) nextSum += ratios[nextEnd++];
      const canShare = index > rowStart && rowCount === sectionFirstRow
        && rowHeight(rowStart, index, ratioSum) > maxRowHeight
        && rowHeight(rowStart, nextEnd, ratioSum + nextSum) >= minSharedHeight;
      if (canShare) sharedRowEnd = nextEnd;
      else {
        if (index > rowStart) addRow(index, ratioSum, true);
        ratioSum = 0;
      }
      sectionFirstRow = rowCount;
    }
    ratioSum += ratios[index];
    const count = index - rowStart + 1;
    const fittedHeight = rowHeight(rowStart, index + 1, ratioSum);
    if (fittedHeight > targetHeight || index + 1 < sharedRowEnd) continue;

    // Choose the row break closest to the target height.
    if (count > 1 && index >= sharedRowEnd) {
      const previousSum = ratioSum - ratios[index];
      const previousHeight = rowHeight(rowStart, index, previousSum);
      if (previousHeight - targetHeight < targetHeight - fittedHeight) {
        addRow(index, previousSum);
        ratioSum = ratios[index];
        if (width / ratioSum > targetHeight) continue;
      }
    }
    addRow(index + 1, ratioSum);
    ratioSum = 0;
  }
  if (rowStart < images.length) addRow(images.length, ratioSum, true);
  return { items, rowCount, height: top };
}

export function layoutJustifiedSkeleton(metrics: GalleryMetrics) {
  const count = Math.max(12, Math.ceil(metrics.width / 200) * 5);
  return layoutJustifiedImages(
    Array.from({ length: count }, (_, index) => ({
      width: SKELETON_RATIOS[index % SKELETON_RATIOS.length] * 100,
      height: 100,
    })),
    metrics,
  );
}
