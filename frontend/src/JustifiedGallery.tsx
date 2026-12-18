import type { CSSProperties } from "react";
import { memo } from "react";
import {
  useCallback,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import {
  captureGalleryViewportAnchor,
  restoreGalleryViewportAnchor,
} from "./galleryViewport";
import type { GalleryViewportAnchor } from "./galleryViewport";
import type { GalleryRestorePosition } from "./app/useGalleryResume";
import { Check, Heart, ImageIcon } from "./icons";
import { ImageCardActions } from "./ImageCardActions";
import { SelectionActionsContext, SelectionMenu, type MenuPoint, type SelectionBatchActions } from "./SelectionMenu";
import { MediaPreview } from "./MediaPreview";
import { isAnimatedImage, isLiveImage } from "./mediaUrls";
import { VideoBadge } from "./VideoBadge";
import { useGalleryMetrics } from "./galleryMetrics";
import { useGalleryWindow } from "./galleryWindow";
import { useCardInteraction } from "./cardInteraction";
import { useSelectionGestures } from "./selectionGestures";
import { layoutJustifiedSkeleton, type JustifiedItem } from "./justified";
import { layoutTimelineImages, timelineDateLabel, timelineMonthLabel, useTimelineViewport, type TimelineNavigation } from "./galleryTimeline";
import type { GalleryImage, ImageCardAction } from "./types";
import { preloadOriginalImage, viewerThumbnailUrl } from "./viewerAssets";
import { observeGalleryThumbnail, type ThumbnailPriority } from "./galleryLoading";

const IMAGE_RETRY_DELAYS_MS = [1_000, 3_000] as const;
const READY_THUMBNAIL_CACHE_LIMIT = 2048;

type ThumbnailState = "loading" | "loaded" | "retrying" | "failed";

const READY_THUMBNAIL_IDS = new Set<string>();

function rememberReadyThumbnail(id: string): void {
  READY_THUMBNAIL_IDS.delete(id);
  READY_THUMBNAIL_IDS.add(id);
  if (READY_THUMBNAIL_IDS.size > READY_THUMBNAIL_CACHE_LIMIT) {
    const oldest = READY_THUMBNAIL_IDS.values().next().value;
    if (oldest !== undefined) READY_THUMBNAIL_IDS.delete(oldest);
  }
}

export type GallerySelection = {
  active: boolean;
  ids: ReadonlySet<string>;
  favoriteIds: ReadonlySet<string>;
  disabled: boolean;
  toggle: (id: string, range?: boolean) => void;
  change: (ids: ReadonlySet<string>) => void;
  selectAll: () => void;
  selectGroup?: (images: GalleryImage[]) => void;
  clear: () => void;
  batch?: SelectionBatchActions;
};

export type JustifiedGalleryProps = {
  images: GalleryImage[];
  preserveViewport: boolean;
  onOpen: (id: string, card: HTMLElement, pointerY?: number, action?: ImageCardAction) => void;
  selection?: GallerySelection;
  anchorImageId?: string | null;
  timeline?: boolean;
  timelineOffset?: number;
  timelineTotal?: number;
  timelineNavigation?: TimelineNavigation | null;
  restorePosition?: GalleryRestorePosition | null;
  onPositionRestored?: () => void;
  onDateChange?: (date: string) => void;
};

export const JustifiedGallery = memo(function JustifiedGallery({
  images,
  preserveViewport,
  onOpen,
  selection,
  anchorImageId,
  timeline = false,
  timelineOffset = 0,
  timelineTotal,
  timelineNavigation,
  restorePosition,
  onPositionRestored,
  onDateChange,
}: JustifiedGalleryProps) {
  const [selectionMenu, setSelectionMenu] = useState<MenuPoint | null>(null);
  const ref = useRef<HTMLDivElement>(null);
  const marqueeRef = useRef<HTMLDivElement>(null);
  useCardInteraction(ref, preserveViewport);
  const resizeAnchorRef = useRef<GalleryViewportAnchor | null>(null);
  const stableViewportAnchorRef = useRef<GalleryViewportAnchor | null>(null);
  const previousImagesRef = useRef(images);
  if (previousImagesRef.current !== images) {
    const first = previousImagesRef.current[0];
    if (preserveViewport && first && images[0]?.id !== first.id && images.some(image => image.id === first.id)) {
      // At the loaded window's top, prepending still needs an anchor. Keeping
      // scrollY at zero would expose another page and repeatedly trigger loading.
      resizeAnchorRef.current = (ref.current ? captureGalleryViewportAnchor(ref.current, true) : null) ?? stableViewportAnchorRef.current;
    }
    previousImagesRef.current = images;
  }
  const resizeGuardUntilRef = useRef(0);
  const captureResizeAnchor = useCallback(() => {
    const gallery = ref.current;
    resizeAnchorRef.current = preserveViewport && gallery
      ? stableViewportAnchorRef.current ?? captureGalleryViewportAnchor(gallery)
      : null;
  }, [preserveViewport]);
  const { width, gap } = useGalleryMetrics(
    ref,
    captureResizeAnchor,
  );

  useLayoutEffect(() => {
    const anchor = resizeAnchorRef.current;
    const gallery = ref.current;
    let correctionFrame = 0;
    resizeAnchorRef.current = null;
    if (anchor && gallery && preserveViewport) {
      resizeGuardUntilRef.current = performance.now() + 120;
      restoreGalleryViewportAnchor(gallery, anchor);
      correctionFrame = window.requestAnimationFrame(() => {
        restoreGalleryViewportAnchor(gallery, anchor);
      });
    }
    // Keep fractional scroll rounding from accumulating across resize frames.
    stableViewportAnchorRef.current = preserveViewport && gallery
      ? anchor ?? captureGalleryViewportAnchor(gallery)
      : null;
    return () => window.cancelAnimationFrame(correctionFrame);
  }, [gap, images, preserveViewport, width]);

  useEffect(() => {
    const gallery = ref.current;
    if (!gallery || !preserveViewport) {
      stableViewportAnchorRef.current = null;
      return;
    }
    let frame = 0;
    const rememberViewportAnchor = () => {
      frame = 0;
      if (
        resizeAnchorRef.current
        || performance.now() < resizeGuardUntilRef.current
      ) return;
      stableViewportAnchorRef.current = captureScrollAnchor(gallery);
    };
    const scheduleViewportAnchor = () => {
      if (frame) return;
      frame = window.requestAnimationFrame(rememberViewportAnchor);
    };
    const rememberFocusedAnchor = () => {
      if (frame) window.cancelAnimationFrame(frame);
      rememberViewportAnchor();
    };
    const guardViewportResize = () => {
      resizeGuardUntilRef.current = performance.now() + 120;
      if (frame) {
        window.cancelAnimationFrame(frame);
        frame = 0;
      }
    };

    rememberViewportAnchor();
    window.addEventListener("scroll", scheduleViewportAnchor, { passive: true });
    window.addEventListener("resize", guardViewportResize);
    window.visualViewport?.addEventListener("resize", guardViewportResize);
    gallery.addEventListener("focusin", rememberFocusedAnchor);
    return () => {
      if (frame) window.cancelAnimationFrame(frame);
      window.removeEventListener("scroll", scheduleViewportAnchor);
      window.removeEventListener("resize", guardViewportResize);
      window.visualViewport?.removeEventListener("resize", guardViewportResize);
      gallery.removeEventListener("focusin", rememberFocusedAnchor);
    };
  }, [preserveViewport]);

  const layout = useMemo(
    () => layoutTimelineImages(images, { width, gap }, timeline),
    [gap, images, width, timeline],
  );
  const restoreAnchor = useMemo(() => {
    if (!restorePosition || !layout.items.length) return null;
    const item = layout.items.find(item => item.image.id === restorePosition.anchor.imageId)
      ?? layout.items[Math.max(0, Math.min(layout.items.length - 1, restorePosition.offset - timelineOffset))];
    return { ...restorePosition.anchor, imageId: item.image.id };
  }, [restorePosition, layout.items, timelineOffset]);
  useLayoutEffect(() => {
    if (!restoreAnchor || !ref.current || !preserveViewport) return;
    restoreGalleryViewportAnchor(ref.current, restoreAnchor);
    stableViewportAnchorRef.current = restoreAnchor;
    onPositionRestored?.();
  }, [restoreAnchor, preserveViewport, onPositionRestored]);
  const navigationIndex = useTimelineViewport(ref, layout.groups, layout.items, timeline && preserveViewport,
    timelineNavigation, onDateChange, timelineOffset, timelineTotal);
  const visibleItems = useGalleryWindow(ref, layout.items,
    preserveViewport ? restoreAnchor ?? resizeAnchorRef.current : null, anchorImageId, navigationIndex);
  const captureScrollAnchor = useEffectEvent((gallery: HTMLElement) =>
    captureGalleryViewportAnchor(gallery, false, visibleItems));
  const selectionItems = useMemo(() => layout.items.map(({ image, style }) => ({
    id: image.id, left: Number(style.left), top: Number(style.top),
    width: Number(style.width), height: Number(style.height),
  })), [layout]);
  const dragging = useSelectionGestures(ref, marqueeRef, selectionItems, selection, preserveViewport);
  const selecting = Boolean(selection?.active || dragging);
  const visibleByDate = new Map<string, typeof visibleItems>();
  for (const item of visibleItems) {
    const date = item.image.date ?? "unknown";
    const group = visibleByDate.get(date);
    if (group) group.push(item);
    else visibleByDate.set(date, [item]);
  }
  const visibleMonths = new Set([...visibleByDate.keys()].map(date => date.slice(0, 7)));
  const dateGroups = useMemo(() => layout.groups.map(group => {
    const groupImages = images.slice(group.start, group.end);
    return { ...group, images: groupImages, selectedCount: groupImages.reduce((count, image) => count + Number(selection?.ids.has(image.id) ?? false), 0) };
  }), [images, layout.groups, selection?.ids]);
  const renderImage = ({ image, index, row, style }: JustifiedItem<GalleryImage>) => <ImageCard
    key={image.id} image={image} layoutStyle={style} eager={row === 0} highPriority={index === 0} onOpen={onOpen}
    selected={selection?.ids.has(image.id) ?? false} favorite={selection?.favoriteIds.has(image.id) ?? false}
    selecting={selecting} selectionDisabled={selection?.disabled ?? false} onSelect={selection?.toggle}
  />;

  return (
    <SelectionActionsContext.Provider value={selection}><div
      ref={ref}
      className="justified-gallery"
      id={timeline ? "photo-timeline-gallery" : undefined}
      data-layout="justified"
      data-layout-width={width}
      data-rows={layout.rowCount}
      data-selecting={selecting}
      data-selection-enabled={Boolean(selection)}
      data-timeline={timeline}
      onContextMenu={event => {
        if (!selection || event.defaultPrevented || (event.target instanceof Element && event.target.closest(".image-card, .selection-menu"))) return;
        event.preventDefault();
        setSelectionMenu({ x: event.clientX, y: event.clientY });
      }}
      style={{ height: layout.height } as CSSProperties}
    >
      {layout.months.filter(month => visibleMonths.has(month.date.slice(0, 7))).map(month =>
        <h2 className="timeline-month-header" key={month.date.slice(0, 7)} title={timelineMonthLabel(month.date)}
          style={{ top: month.top, height: month.height, left: month.left, width: month.width }}>
          <time dateTime={month.date === "unknown" ? undefined : month.date.slice(0, 7)}>{timelineMonthLabel(month.date)}</time>
        </h2>)}
      {timeline ? dateGroups.filter(group => visibleByDate.has(group.date)).map(group => {
        const allSelected = group.selectedCount === group.images.length;
        const label = timelineDateLabel(group.date);
        return <div key={group.date} className="timeline-day-group" data-selected={group.selectedCount > 0} data-selectable={Boolean(selection?.selectGroup)}>
          <div className="timeline-day-header"
            style={{ top: group.top, left: group.left, width: group.width, height: group.headingHeight }} data-date={group.date}>
            {selection?.selectGroup && <button type="button" className="photo-card-select timeline-day-select" role="checkbox"
              aria-label={`${allSelected ? "取消选择" : "选择"}${timelineDateLabel(group.date, true)}已加载的照片`}
              aria-checked={allSelected ? true : group.selectedCount ? "mixed" : false} disabled={selection.disabled}
              onClick={() => selection.selectGroup?.(group.images)}><span>
                <Check size={16} strokeWidth={2.8} />
              </span></button>}
            <h3 title={timelineDateLabel(group.date, true)}><time dateTime={group.date === "unknown" ? undefined : group.date}>{label}</time></h3>
          </div>
          {visibleByDate.get(group.date)!.map(renderImage)}
        </div>;
      }) : visibleItems.map(renderImage)}
      {selection && <div ref={marqueeRef} className="gallery-selection-marquee" hidden aria-hidden="true" />}
      {selection && selectionMenu && <SelectionMenu actions={selection} point={selectionMenu} onClose={() => setSelectionMenu(null)} />}
    </div></SelectionActionsContext.Provider>
  );
});

const ImageCard = memo(function ImageCard({
  image,
  layoutStyle,
  eager,
  highPriority,
  onOpen,
  selected, favorite, selecting, selectionDisabled, onSelect,
}: {
  image: GalleryImage;
  layoutStyle: CSSProperties;
  eager: boolean;
  highPriority: boolean;
  onOpen: JustifiedGalleryProps["onOpen"];
  selected: boolean; favorite: boolean; selecting: boolean; selectionDisabled: boolean;
  onSelect?: GallerySelection["toggle"];
}) {
  const alreadyReady = READY_THUMBNAIL_IDS.has(image.id);
  const [loadState, setLoadState] = useState<ThumbnailState>(alreadyReady ? "loaded" : "loading");
  const loaded = loadState === "loaded";
  const failed = loadState === "failed";
  const [attempt, setAttempt] = useState(0);
  const [priority, setPriority] = useState<ThumbnailPriority | null>(eager || alreadyReady ? highPriority ? "high" : "auto" : null);
  const loadRequested = priority !== null;
  const cardRef = useRef<HTMLElement>(null);
  const imageRef = useRef<HTMLImageElement>(null);
  const retryTimerRef = useRef(0);
  const handleAction = useCallback((action: ImageCardAction) => {
    if (cardRef.current) onOpen(image.id, cardRef.current, undefined, action);
  }, [image.id, onOpen]);
  const handleSelect = useCallback(() => onSelect?.(image.id), [image.id, onSelect]);

  useEffect(() => () => window.clearTimeout(retryTimerRef.current), []);
  useLayoutEffect(() => {
    if (eager) setPriority(current => current ?? "auto");
    if (loaded || failed) return;
    const card = cardRef.current;
    if (!card) return;
    return observeGalleryThumbnail(card, next => setPriority(current => current === "high" ? current : next));
  }, [eager, failed, loaded]);

  const thumbnailUrl = viewerThumbnailUrl(image);
  const imageUrl = attempt ? `${thumbnailUrl}?retry=${attempt}` : thumbnailUrl;

  const markLoaded = useCallback(() => {
    window.clearTimeout(retryTimerRef.current);
    rememberReadyThumbnail(image.id);
    setLoadState("loaded");
  }, [image.id]);

  useLayoutEffect(() => {
    const element = imageRef.current;
    if (element?.complete && element.naturalWidth > 0) markLoaded();
  }, [imageUrl, loadRequested, markLoaded]);

  const handleError = () => {
    window.clearTimeout(retryTimerRef.current);
    READY_THUMBNAIL_IDS.delete(image.id);
    const delay = IMAGE_RETRY_DELAYS_MS[attempt];
    if (delay === undefined) {
      setLoadState("failed");
      return;
    }
    setLoadState("retrying");
    retryTimerRef.current = window.setTimeout(() => {
      setAttempt((current) => current + 1);
      setLoadState("loading");
    }, delay);
  };

  return (
    <figure
      ref={cardRef}
      className="image-card"
      data-image-id={image.id}
      data-image-name={image.name}
      data-media-type={image.video ? "video" : "image"}
      data-loaded={loaded}
      data-failed={failed}
      data-loading={loadRequested && !loaded && !failed}
      data-retrying={loadState === "retrying"}
      data-eager={eager}
      data-high-priority={priority === "high"}
      data-selected={selected}
      style={{
        ...layoutStyle,
        aspectRatio: `${image.width} / ${image.height}`,
      } as CSSProperties}
      // Removing the viewer also fires pointerenter on the card beneath a stationary
      // cursor. Wait for actual movement so closing cannot restart cancelled work.
      onPointerMove={event => {
        if (event.pointerType === "mouse" && event.buttons === 0) preloadOriginalImage(image);
      }}
      onPointerDown={() => preloadOriginalImage(image)}
      onClick={(event) => {
        onOpen(image.id, event.currentTarget, event.detail > 0 ? event.clientY : undefined);
      }}
      onKeyDown={(event) => {
        if (event.target !== event.currentTarget) return;
        if (event.key !== "Enter" && event.key !== " ") return;
        event.preventDefault();
        onOpen(image.id, event.currentTarget);
      }}
      role="group"
      tabIndex={-1}
      aria-label={image.name}
    >
      {!failed && loadRequested ? (
        <img
          ref={imageRef}
          src={imageUrl}
          alt={image.name}
          loading="eager"
          decoding="async"
          fetchPriority={priority ?? "auto"}
          width={image.width}
          height={image.height}
          draggable={false}
          className={loaded ? "loaded" : ""}
          onLoad={markLoaded}
          onError={handleError}
        />
      ) : failed ? (
        <span className="image-fallback" role="img" aria-label={`${image.name} 加载失败`}>
          <ImageIcon size={24} />
        </span>
      ) : null}
      {loaded && !selecting && !image.video && (isLiveImage(image) || isAnimatedImage(image)) && <MediaPreview image={image} />}
      {image.video && <VideoBadge video={image.video} />}
      <button type="button" className="photo-card-open" aria-label={`查看 ${image.name}${isAnimatedImage(image) ? "，GIF 动图" : isLiveImage(image) ? "，live 动态" : ""}`} aria-haspopup="dialog" />
      {favorite && <span className="photo-card-favorite" aria-label="已收藏"><Heart size={13} fill="currentColor" /></span>}
      {onSelect && <button type="button" className="photo-card-select" role="checkbox" aria-checked={selected}
        aria-label={`${selected ? "取消选择" : "选择"} ${image.name}`} title={`${selected ? "取消选择" : "选择"}（按住选择球滑动可多选）`} disabled={selectionDisabled}
        onClick={event => { event.stopPropagation(); onSelect(image.id, event.shiftKey); }}
        onPointerDown={event => event.stopPropagation()}
        onContextMenu={event => { event.preventDefault(); event.stopPropagation(); }}>
        <span><Check size={16} strokeWidth={2.8} /></span>
      </button>}
      <ImageCardActions image={image} onAction={handleAction} onSelect={onSelect ? handleSelect : undefined} selected={selected} selectionDisabled={selectionDisabled} />
    </figure>
  );
});

export function GallerySkeleton() {
  const ref = useRef<HTMLDivElement>(null);
  const { width, gap } = useGalleryMetrics(ref);
  const layout = useMemo(
    () => layoutJustifiedSkeleton({ width, gap }),
    [gap, width],
  );

  return (
    <div
      ref={ref}
      className="skeleton-grid"
      data-layout="justified"
      data-layout-width={width}
      style={{ height: layout.height } as CSSProperties}
      aria-label="正在加载图库"
    >
      {layout.items.map(({ index, style }) => (
        <span
          key={index}
          aria-hidden="true"
          style={style}
        />
      ))}
    </div>
  );
}
