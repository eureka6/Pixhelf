import type { CSSProperties } from "react";
import { createPortal } from "react-dom";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  ChevronUp,
  Play,
  RefreshCw,
  ScanSearch,
  X,
} from "./icons";
import { VideoViewer } from "./VideoViewer";
import { ViewerNavigationButton } from "./ViewerNavigationButton";
import { SlideshowSession, ViewerSlideshow } from "./ViewerSlideshow";
import type { PlayerState } from "./mediaPlayer";
import { useSlideshowTransition } from "./useSlideshowTransition";
import { useViewerNavigation, type NavigationHold } from "./useViewerNavigation";
import { useViewerPreloads } from "./useViewerPreloads";
import { getViewerOriginalSource, invalidateViewerOriginal } from "./viewerOriginalCache";
import type { VideoFrame } from "./videoFrame";
import type { VideoPanel } from "./viewerHistory";
import { ImageCardActions } from "./ImageCardActions";
import { MEDIA_PREVIEW_PLAY_EVENT, MediaPreview } from "./MediaPreview";
import { CARD_MENU_EVENT, useCardInteraction } from "./cardInteraction";
import { useGalleryMetrics } from "./galleryMetrics";
import { SimilarImageGallery, SimilarImageSkeleton } from "./SimilarImages";
import type { GalleryImage, ImageCardAction } from "./types";
import {
  DEFAULT_TRANSFORM,
  clamp,
  drawViewerCanvas,
  initialViewerSourceState,
  isDirectOriginalReady,
  pendingViewerSourceState,
  pointDistance,
  pointMidpoint,
  resolveViewerDisplaySource,
  rubberBand,
  selectViewerSourceStrategy,
  useViewportSize,
  viewerMediaDimensions,
  viewportRenderDimensions,
} from "./viewerLogic";
import type {
  PointerPoint,
  ViewerSourcePresentation,
  ViewerSourceState,
  ViewerTransform,
} from "./viewerLogic";
import {
  canPreloadViewerNeighbors,
  getViewerOriginalAsset,
  getReadyViewerViewportRenderAsset,
  getViewerThumbnailStatus,
  getViewerViewportRenderAsset,
  releaseViewerMedia,
  supportsViewerViewportBitmaps,
  viewerOriginalUrl,
  viewerThumbnailUrl,
} from "./viewerAssets";

const MIN_SCALE = 1;
const MAX_SCALE = 5;
const DOUBLE_TAP_SCALE = 2.5;
const DOUBLE_TAP_DELAY_MS = 280;
const DOUBLE_TAP_DISTANCE_PX = 32;
const DOUBLE_CLICK_DISTANCE_PX = 10;
const OPEN_TAP_GUARD_MS = 360;
const VIEWER_SCROLL_EPSILON = 2;
const WHEEL_HANDOFF_DELAY_MS = 220;
const DETAILS_TOOLBAR_IDLE_MS = 2200;
const MAX_RENDER_EDGE = 4096;
const MOBILE_SWIPE_MOTION_MS = 170;
const MOBILE_SWIPE_CLEANUP_MS = MOBILE_SWIPE_MOTION_MS + 50;
const MOBILE_RENDER_SETTLE_MS = MOBILE_SWIPE_CLEANUP_MS + 16;
const TOUCH_SWIPE_MIN_DISTANCE_PX = 36;
const TOUCH_SWIPE_MAX_DISTANCE_PX = 56;
const TOUCH_SWIPE_DISTANCE_RATIO = 0.08;
const TOUCH_SWIPE_FLICK_MIN_DISTANCE_PX = 20;
const TOUCH_SWIPE_FLICK_VELOCITY = 0.32;
const VIEWER_MEDIA_CONTROL = ".photo-card-controls, .viewer-cover-play";

function ViewerImage({ cacheOriginal = false, ...props }: React.ImgHTMLAttributes<HTMLImageElement> & { cacheOriginal?: boolean }) {
  const ref = useRef<HTMLImageElement>(null);
  useLayoutEffect(() => {
    const element = ref.current;
    const controller = new AbortController();
    if (cacheOriginal && typeof props.src === "string") {
      void getViewerOriginalSource(props.src, controller.signal).then(source => {
        if (element && !controller.signal.aborted) element.src = source;
      }).catch(() => {
        if (!controller.signal.aborted) element?.dispatchEvent(new Event("error"));
      });
    }
    return () => {
      controller.abort();
      element?.removeAttribute("srcset");
      element?.removeAttribute("src");
    };
  }, [cacheOriginal, props.src]);
  return <img {...props} src={cacheOriginal ? undefined : props.src} ref={ref} onError={event => {
    if (cacheOriginal && typeof props.src === "string") invalidateViewerOriginal(props.src);
    props.onError?.(event);
  }} />;
}

function disposeSwipeSnapshot(snapshot: HTMLElement | null): void {
  if (!snapshot) return;
  snapshot.getAnimations().forEach(animation => animation.cancel());
  releaseViewerMedia(snapshot);
  snapshot.remove();
}

type GestureStart = {
  point: PointerPoint;
  transform: ViewerTransform;
  scrollTop: number;
  startedAt: number;
  pointerType: string;
  doubleTap?: boolean;
  tapBlocked?: boolean;
};

type PendingTap = {
  point: PointerPoint;
  pointerType: string;
  at: number;
  timer: number;
};

type GestureMode = "pan" | "navigate" | "page" | "dismiss" | "pinch";

type ViewerPage = "image" | "transition" | "details";

type ViewerScrollSnapshot = {
  imageId: string;
  viewportWidth: number;
  viewportHeight: number;
  detailsTop: number;
  scrollTop: number;
  page: ViewerPage;
};

type PinchStart = {
  distance: number;
  midpoint: PointerPoint;
  transform: ViewerTransform;
};

type ThumbnailLoadState = {
  id: string;
  loaded: boolean;
  failed: boolean;
};

type FullResolutionState = {
  id: string;
  requested: boolean;
  loaded: boolean;
  failed: boolean;
};

type PreparedSwipeSnapshot = {
  imageId: string;
  element: HTMLDivElement;
};

type GestureGeometry = {
  surfaceWidth: number;
  surfaceHeight: number;
  mediaWidth: number;
  mediaHeight: number;
  surfaceBounds: DOMRect;
};

type GestureHandlers = {
  begin: (id: number, point: PointerPoint, pointerType: string, target: EventTarget | null) => void;
  move: (id: number, point: PointerPoint) => void;
  finish: (id: number, point: PointerPoint, pointerType: string) => void;
  cancel: () => void;
};

type NavigationContact = {
  id: number;
  point: PointerPoint;
  latestPoint: PointerPoint;
  pointerType: string;
  startedAt: number;
  button: HTMLElement;
  hold: NavigationHold;
};

type IdleScheduler = Window & {
  requestIdleCallback?: (callback: () => void, options?: { timeout: number }) => number;
  cancelIdleCallback?: (handle: number) => void;
};

export type ImageViewerProps = {
  images: GalleryImage[];
  activeIndex: number;
  hasMore: boolean;
  loadingMore: boolean;
  onNavigate: (direction: -1 | 1, signal?: AbortSignal) => void;
  videoPlayerOpen: boolean;
  onPlayVideo: () => void;
  onSelectEpisode: (image: GalleryImage) => void;
  videoPanel: VideoPanel | null;
  onVideoPanelChange: (name: VideoPanel, open: boolean, afterClose?: () => void) => void;
  onLoadMoreImages: () => Promise<GalleryImage[]>;
  onClose: () => void;
  slideshowRequest?: number;
  onSelectImage?: (image: GalleryImage) => void;
  onSelectImages?: (images: GalleryImage[]) => void;
  onClearSelection?: () => void;
  selectedIds?: ReadonlySet<string>;
  selectionDisabled?: boolean;
  onOpenSimilarImage?: (image: GalleryImage, action?: ImageCardAction, pointerY?: number) => void;
  similarActive: boolean;
  restoringSimilar: boolean;
  similarImages: GalleryImage[];
  similarTotal: number;
  similarHasMore: boolean;
  similarLoading: boolean;
  similarLoadingMore: boolean;
  similarError: string | null;
  onSearchSimilar: (image: GalleryImage) => void;
  onSearchVideoFrame: (image: GalleryImage, frame: VideoFrame) => void;
  similarFrameTime?: number;
  onLoadMoreSimilar: () => void;
  onOpenImage: (image: GalleryImage, action?: ImageCardAction) => void;
};

export function ImageViewer(props: ImageViewerProps) {
  const request = props.slideshowRequest ?? 0;
  const image = props.images[props.activeIndex];
  const start = useRef({ request, imageId: image?.id, firstSlide: true });
  if (start.current.request !== request) start.current = { request, imageId: image?.id, firstSlide: true };
  if (start.current.imageId !== image?.id) start.current.firstSlide = false;
  return <SlideshowSession request={request}>
    {image?.video && props.videoPlayerOpen
      ? <VideoViewer {...props} />
      : <PhotoViewer {...props} firstSlide={start.current.firstSlide} />}
  </SlideshowSession>;
}

function PhotoViewer({
  images,
  activeIndex,
  hasMore,
  loadingMore,
  onNavigate,
  onPlayVideo,
  onLoadMoreImages,
  onClose,
  slideshowRequest = 0,
  firstSlide,
  onSelectImage,
  onSelectImages,
  onClearSelection,
  selectedIds,
  selectionDisabled,
  onOpenSimilarImage,
  similarActive,
  restoringSimilar,
  similarImages,
  similarTotal,
  similarHasMore,
  similarLoading,
  similarLoadingMore,
  similarError,
  onSearchSimilar,
  onLoadMoreSimilar,
  onOpenImage,
}: ImageViewerProps & { firstSlide: boolean }) {
  const sourceImage = images[activeIndex]!;
  const [cloudDimensions, setCloudDimensions] = useState<{ id: string; width: number; height: number } | null>(null);
  const image = sourceImage.cloud && cloudDimensions?.id === sourceImage.id
    ? { ...sourceImage, width: cloudDimensions.width, height: cloudDimensions.height } : sourceImage;
  const videoCover = Boolean(image.video);
  const [slideshowPlaying, setSlideshowPlaying] = useState(false);
  const [slideshowRunning, setSlideshowRunning] = useState(false);
  const [motionState, setMotionState] = useState<{ id: string; state: PlayerState } | null>(null);
  const stageRef = useRef<HTMLElement>(null);
  const surfaceRef = useRef<HTMLDivElement>(null);
  const viewport = useViewportSize(surfaceRef);
  const compactViewport = viewport.width <= 720;
  const mediaDimensions = viewerMediaDimensions(image, viewport);
  const viewportRender = viewportRenderDimensions(image, viewport);
  const viewportBitmapCapable = supportsViewerViewportBitmaps();
  const sourceStrategy = videoCover || image.cloud ? "direct-original" : selectViewerSourceStrategy(
    image,
    viewportRender,
    viewportBitmapCapable,
  );
  const useViewportBitmapRenderer = sourceStrategy === "viewport-upgrade";
  const useSafeCanvasRenderer = sourceStrategy === "bounded-canvas";
  const useCanvasRenderer = sourceStrategy !== "direct-original";
  const canPrevious = activeIndex > 0;
  const canNext = activeIndex < images.length - 1 || hasMore;
  const waitingForNext = loadingMore && activeIndex === images.length - 1;
  const dialogRef = useRef<HTMLDivElement>(null);
  const detailsSectionRef = useRef<HTMLElement>(null);
  const similarSectionRef = useRef<HTMLElement>(null);
  const similarMetrics = useGalleryMetrics(similarSectionRef);
  const gestureSurfaceRef = useRef<HTMLDivElement>(null);
  useCardInteraction(gestureSurfaceRef);
  const mediaRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const pointersRef = useRef(new Map<number, PointerPoint>());
  // An edge hold survives image changes without delaying original rendering.
  const navigationContactRef = useRef<NavigationContact | null>(null);
  const gestureStartRef = useRef<GestureStart | null>(null);
  const pinchStartRef = useRef<PinchStart | null>(null);
  const gestureGeometryRef = useRef<GestureGeometry | null>(null);
  const gestureAxisRef = useRef<"x" | "y" | null>(null);
  const gestureModeRef = useRef<GestureMode | null>(null);
  const pinchedRef = useRef(false);
  const pendingTapRef = useRef<PendingTap | null>(null);
  const dismissTapBlockedUntilRef = useRef(0);
  const dismissingMenuRef = useRef(false);
  const gestureHandlersRef = useRef<GestureHandlers | null>(null);
  const retryTimerRef = useRef(0);
  const sourceUpgradeTimerRef = useRef(0);
  const nativeUpgradeTimerRef = useRef(0);
  const scrollTopRef = useRef(0);
  const scrollPageRef = useRef<ViewerPage>("image");
  const viewerScrollSnapshotRef = useRef<ViewerScrollSnapshot>({
    imageId: image.id,
    viewportWidth: viewport.width,
    viewportHeight: viewport.height,
    detailsTop: viewport.height,
    scrollTop: 0,
    page: "image",
  });
  const wheelZoomBlockedUntilRef = useRef(0);
  const transformFrameRef = useRef(0);
  const pendingTransformRef = useRef<ViewerTransform | null>(null);
  const swipeCleanupTimerRef = useRef(0);
  const swipeOutgoingRef = useRef<HTMLElement | null>(null);
  const preparedSwipeSnapshotRef = useRef<PreparedSwipeSnapshot | null>(null);
  const [contactActive, setContactActive] = useState(false);
  const [menuOpen, setMenuOpen] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [scrollPage, setScrollPage] = useState<ViewerPage>("image");
  // The parent must have its full scroll height before the return animation.
  const showRecommendations = scrollPage !== "image" || restoringSimilar;
  const [detailsToolbarInRange, setDetailsToolbarInRange] = useState(false);
  const [detailsToolbarVisible, setDetailsToolbarVisible] = useState(false);
  const [fullscreen, setFullscreen] = useState(false);
  const [fullscreenAvailable, setFullscreenAvailable] = useState(
    () => typeof document !== "undefined"
      && document.fullscreenEnabled
      && "requestFullscreen" in HTMLElement.prototype,
  );
  const [transform, setTransform] = useState<ViewerTransform>(DEFAULT_TRANSFORM);
  const transformRef = useRef<ViewerTransform>(DEFAULT_TRANSFORM);
  const [thumbnailState, setThumbnailState] = useState<ThumbnailLoadState>({
    id: image.id,
    loaded: getViewerThumbnailStatus(image) === "ready",
    failed: false,
  });
  const directOriginalReady = !videoCover && isDirectOriginalReady(image, sourceStrategy);
  const [loadState, setLoadState] = useState<ViewerSourceState>(
    initialViewerSourceState(image.id, directOriginalReady),
  );
  const [fullResolutionState, setFullResolutionState] = useState<FullResolutionState>({
    id: image.id,
    requested: false,
    loaded: false,
    failed: false,
  });
  const currentLoadState = loadState.id === image.id
    ? loadState
    : initialViewerSourceState(image.id, directOriginalReady);
  const currentFullResolution = fullResolutionState.id === image.id
    ? fullResolutionState
    : { id: image.id, requested: false, loaded: false, failed: false };
  const thumbnailLoaded = thumbnailState.id === image.id
    ? thumbnailState.loaded
    : getViewerThumbnailStatus(image) === "ready";
  const thumbnailFailed = thumbnailState.id === image.id && thumbnailState.failed;
  const fullSource = viewerOriginalUrl(image, currentLoadState.attempt);
  const currentMotionState = motionState?.id === image.id ? motionState.state : "loading";
  const slideshowMotion = !videoCover && slideshowRequest > 0 && Boolean(image.motion);
  const slideshowReady = videoCover ? thumbnailLoaded || thumbnailFailed : slideshowMotion
    ? currentMotionState === "playing" || currentMotionState === "ended" || currentMotionState === "failed"
    : currentLoadState.loaded || currentLoadState.failed;
  const openSlideshowImage = useSlideshowTransition({
    viewerRef: dialogRef, stageRef, mediaRef, imageId: image.id, request: slideshowRequest,
    ready: slideshowReady, onOpen: onOpenImage,
  });

  const viewerIsBusy = (includeSwipe = true) => pointersRef.current.size > 0
    || (includeSwipe && Boolean(dialogRef.current?.hasAttribute("data-swipe-direction")));

  const markOriginalReady = (
    imageId: string,
    attempt: number,
    presentation: ViewerSourcePresentation = "upgrade",
  ) => {
    window.clearTimeout(sourceUpgradeTimerRef.current);
    const commit = () => {
      sourceUpgradeTimerRef.current = 0;
      if (dialogRef.current?.dataset.imageId !== imageId) return;
      if (presentation === "upgrade" && viewerIsBusy()) {
        sourceUpgradeTimerRef.current = window.setTimeout(commit, 48);
        return;
      }
      setLoadState((current) => {
        if (current.id === imageId && current.attempt !== attempt) return current;
        if (
          current.id === imageId
          && current.loaded
          && (current.presentation === "direct" || presentation === "upgrade")
        ) return current;
        return {
          id: imageId,
          attempt,
          loaded: true,
          failed: false,
          presentation,
        };
      });
    };
    commit();
  };

  const markNativeOriginalReady = (original: HTMLImageElement) => {
    const current = () => original.isConnected && dialogRef.current?.dataset.imageId === image.id;
    const commit = () => {
      nativeUpgradeTimerRef.current = 0;
      if (!current()) return;
      if (viewerIsBusy()) {
        nativeUpgradeTimerRef.current = window.setTimeout(commit, 48);
        return;
      }
      setFullResolutionState({ id: image.id, requested: true, loaded: true, failed: false });
    };
    // load only guarantees compressed bytes are available. Explicit decoding
    // avoids making the first zoomed paint synchronously decode a large original.
    const decoded = typeof original.decode === "function" ? original.decode() : Promise.resolve();
    void decoded.then(commit).catch(() => {
      if (current()) setFullResolutionState({ id: image.id, requested: true, loaded: false, failed: true });
    });
  };

  const applyTransformToDom = (next: ViewerTransform) => {
    const media = mediaRef.current;
    if (media) {
      media.style.transform = `translate3d(${next.x}px, ${next.y}px, 0) scale(${next.scale})`;
    }
    const viewer = dialogRef.current;
    if (!viewer) return;
    const surfaceHeight = gestureGeometryRef.current?.surfaceHeight
      ?? surfaceRef.current?.clientHeight
      ?? 640;
    const dismissProgress = next.scale === MIN_SCALE
      ? clamp(Math.max(0, next.y) / Math.max(1, surfaceHeight), 0, 0.45)
      : 0;
    viewer.style.setProperty("--viewer-dismiss-progress", String(dismissProgress));
    const zoomed = next.scale > MIN_SCALE;
    viewer.dataset.zoomed = String(zoomed);
    if (useViewportBitmapRenderer) {
      const nativeActive = zoomed && viewer.dataset.nativeOriginalLoaded === "true";
      viewer.dataset.nativeOriginalActive = String(nativeActive);
      viewer.dataset.displaySource = resolveViewerDisplaySource({
        sourceLoaded: viewer.dataset.fullLoaded === "true",
        thumbnailLoaded: viewer.dataset.thumbnailLoaded === "true",
        viewportBitmapRenderer: true,
        nativeOriginalActive: nativeActive,
      });
    }
  };

  const cancelTransformFrame = () => {
    if (transformFrameRef.current) {
      window.cancelAnimationFrame(transformFrameRef.current);
      transformFrameRef.current = 0;
    }
    pendingTransformRef.current = null;
  };

  const flushStagedTransform = () => {
    const pending = pendingTransformRef.current;
    cancelTransformFrame();
    if (pending) applyTransformToDom(pending);
  };

  const stageTransform = (next: ViewerTransform) => {
    transformRef.current = next;
    pendingTransformRef.current = next;
    if (transformFrameRef.current) return;
    transformFrameRef.current = window.requestAnimationFrame(flushStagedTransform);
  };

  const guardTapDismissal = (duration: number) => {
    dismissTapBlockedUntilRef.current = Math.max(
      dismissTapBlockedUntilRef.current,
      performance.now() + duration,
    );
  };

  const commitTransform = (next: ViewerTransform) => {
    if (transformRef.current.scale > MIN_SCALE && next.scale <= MIN_SCALE) {
      guardTapDismissal(DOUBLE_TAP_DELAY_MS);
    }
    cancelTransformFrame();
    transformRef.current = next;
    applyTransformToDom(next);
    setTransform(next);
  };

  const syncScrollPage = (top: number) => {
    const viewer = dialogRef.current;
    const detailsTop = detailsSectionRef.current?.offsetTop ?? viewer?.clientHeight ?? 0;
    const nextPage: ViewerPage = top <= VIEWER_SCROLL_EPSILON
      ? "image"
      : detailsTop > 0 && top >= detailsTop - VIEWER_SCROLL_EPSILON
        ? "details"
        : "transition";
    if (scrollPageRef.current === nextPage) return;
    scrollPageRef.current = nextPage;
    setScrollPage(nextPage);
    return nextPage;
  };

  const rememberViewerScroll = (
    viewer: HTMLDivElement,
    page = scrollPageRef.current,
  ) => {
    viewerScrollSnapshotRef.current = {
      imageId: image.id,
      viewportWidth: viewport.width,
      viewportHeight: viewport.height,
      detailsTop: detailsSectionRef.current?.offsetTop ?? viewer.clientHeight,
      scrollTop: viewer.scrollTop,
      page,
    };
  };

  const forceViewerScroll = (top: number) => {
    const viewer = dialogRef.current;
    if (!viewer) return;
    viewer.scrollTo({ top, behavior: "instant" });
    scrollTopRef.current = viewer.scrollTop;
    const page = syncScrollPage(viewer.scrollTop) ?? scrollPageRef.current;
    rememberViewerScroll(viewer, page);
  };

  const constrainTransform = (
    next: ViewerTransform,
    geometry = gestureGeometryRef.current,
  ): ViewerTransform => {
    const scale = clamp(next.scale, MIN_SCALE, MAX_SCALE);
    if (scale <= MIN_SCALE) return DEFAULT_TRANSFORM;

    const surface = surfaceRef.current;
    const media = mediaRef.current;
    const surfaceWidth = geometry?.surfaceWidth ?? surface?.clientWidth;
    const surfaceHeight = geometry?.surfaceHeight ?? surface?.clientHeight;
    const mediaWidth = geometry?.mediaWidth ?? media?.offsetWidth;
    const mediaHeight = geometry?.mediaHeight ?? media?.offsetHeight;
    if (
      surfaceWidth === undefined
      || surfaceHeight === undefined
      || mediaWidth === undefined
      || mediaHeight === undefined
    ) return { scale, x: next.x, y: next.y };
    const maximumX = Math.max(0, (mediaWidth * scale - surfaceWidth) / 2);
    const maximumY = Math.max(0, (mediaHeight * scale - surfaceHeight) / 2);
    return {
      scale,
      x: clamp(next.x, -maximumX, maximumX),
      y: clamp(next.y, -maximumY, maximumY),
    };
  };

  const zoomAt = (nextScale: number, point?: PointerPoint) => {
    const surface = surfaceRef.current;
    const current = transformRef.current;
    const scale = clamp(nextScale, MIN_SCALE, MAX_SCALE);
    if (scale <= MIN_SCALE || !surface) {
      commitTransform(DEFAULT_TRANSFORM);
      return;
    }
    if ((dialogRef.current?.scrollTop ?? scrollTopRef.current) > VIEWER_SCROLL_EPSILON) {
      return;
    }
    forceViewerScroll(0);

    const bounds = surface.getBoundingClientRect();
    const center = {
      x: bounds.left + bounds.width / 2,
      y: bounds.top + bounds.height / 2,
    };
    const anchor = point ?? center;
    const imagePoint = {
      x: (anchor.x - center.x - current.x) / current.scale,
      y: (anchor.y - center.y - current.y) / current.scale,
    };
    commitTransform(constrainTransform({
      scale,
      x: anchor.x - center.x - imagePoint.x * scale,
      y: anchor.y - center.y - imagePoint.y * scale,
    }));
  };

  const zoomBy = (amount: number) => {
    zoomAt(transformRef.current.scale + amount);
  };

  const reducedMotion = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;

  const scrollToDetails = (focus = false) => {
    commitTransform(DEFAULT_TRANSFORM);
    wheelZoomBlockedUntilRef.current = performance.now() + WHEEL_HANDOFF_DELAY_MS;
    const viewer = dialogRef.current;
    const details = detailsSectionRef.current;
    if (!viewer || !details) return;
    viewer.scrollTo({
      top: details.offsetTop,
      behavior: reducedMotion() ? "auto" : "smooth",
    });
    if (focus) {
      window.requestAnimationFrame(() => details.focus({ preventScroll: true }));
    }
  };

  const scrollToImage = (focus = false) => {
    wheelZoomBlockedUntilRef.current = performance.now() + WHEEL_HANDOFF_DELAY_MS;
    dialogRef.current?.scrollTo({
      top: 0,
      behavior: reducedMotion() ? "auto" : "smooth",
    });
    if (focus) {
      window.requestAnimationFrame(() => dialogRef.current?.focus({ preventScroll: true }));
    }
  };

  const parkViewerControlFocus = () => {
    const viewer = dialogRef.current;
    const active = document.activeElement;
    if (viewer && (active === document.body || (active instanceof HTMLElement && viewer.contains(active)))) {
      viewer.focus({ preventScroll: true });
    }
  };

  const clearControlPresses = () => {
    dialogRef.current?.querySelectorAll<HTMLElement>(".viewer-close[data-pressed]")
      .forEach(control => { delete control.dataset.pressed; });
  };

  const clearPendingTap = () => {
    const tap = pendingTapRef.current;
    if (tap) window.clearTimeout(tap.timer);
    pendingTapRef.current = null;
  };

  const resetGesture = () => {
    const capturedPointers = Array.from(pointersRef.current.keys());
    pointersRef.current.clear();
    gestureStartRef.current = null;
    pinchStartRef.current = null;
    gestureGeometryRef.current = null;
    gestureAxisRef.current = null;
    gestureModeRef.current = null;
    pinchedRef.current = false;
    clearPendingTap();
    setContactActive(false);
    setDragging(false);
    clearControlPresses();
    // Clear tracked contacts first: releasing capture also emits lostpointercapture.
    const surface = gestureSurfaceRef.current;
    for (const id of capturedPointers) {
      try {
        if (surface?.hasPointerCapture(id)) surface.releasePointerCapture(id);
      } catch {
        // The browser may have already cancelled this contact.
      }
    }
  };

  const clearSwipeMotion = () => {
    window.clearTimeout(swipeCleanupTimerRef.current);
    swipeCleanupTimerRef.current = 0;
    dialogRef.current?.removeAttribute("data-swipe-direction");
    const outgoing = swipeOutgoingRef.current;
    swipeOutgoingRef.current = null;
    disposeSwipeSnapshot(outgoing);
  };

  const prepareSwipeSnapshot = (): PreparedSwipeSnapshot | null => {
    const media = mediaRef.current;
    if (!media) return null;
    const snapshot = media.cloneNode(false) as HTMLDivElement;
    snapshot.classList.add("viewer-swipe-outgoing");
    snapshot.setAttribute("aria-hidden", "true");
    snapshot.tabIndex = -1;
    snapshot.removeAttribute("aria-haspopup");
    const thumbnail = media.querySelector(".viewer-thumbnail")?.cloneNode(false) as HTMLImageElement | undefined;
    if (thumbnail) {
      thumbnail.style.opacity = "1";
      thumbnail.style.filter = "none";
      snapshot.append(thumbnail);
    }
    return {
      imageId: image.id,
      element: snapshot,
    };
  };

  const takePreparedSwipeSnapshot = () => {
    const media = mediaRef.current;
    const prepared = preparedSwipeSnapshotRef.current;
    if (
      !media
      || !prepared
      || prepared.imageId !== image.id
    ) return null;
    preparedSwipeSnapshotRef.current = null;
    const bounds = media.getBoundingClientRect();
    const snapshot = prepared.element;
    Object.assign(snapshot.style, {
      position: "fixed",
      left: `${bounds.left}px`,
      top: `${bounds.top}px`,
      width: `${bounds.width}px`,
      height: `${bounds.height}px`,
      transform: "translate3d(0, 0, 0)",
    });
    document.body.append(snapshot);
    return snapshot;
  };

  const navigateWithSwipeMotion = (direction: -1 | 1) => {
    if (!compactViewport || reducedMotion()) {
      commitTransform(DEFAULT_TRANSFORM);
      onNavigate(direction);
      return;
    }

    clearSwipeMotion();
    const releaseStartedAt = performance.now();
    const outgoing = takePreparedSwipeSnapshot();
    const viewer = dialogRef.current;
    if (viewer) viewer.dataset.swipeDirection = direction > 0 ? "next" : "previous";
    commitTransform(DEFAULT_TRANSFORM);
    onNavigate(direction);
    if (viewer) {
      viewer.dataset.swipeSnapshot = outgoing ? "prepared" : "skipped";
      viewer.dataset.swipeReleaseCostMs = (performance.now() - releaseStartedAt).toFixed(2);
    }

    if (outgoing) {
      swipeOutgoingRef.current = outgoing;
      const travel = Math.max(128, viewport.width * 0.38) * -direction;
      const animation = outgoing.animate(
        [
          { opacity: 1, transform: "translate3d(0, 0, 0) scale(1)" },
          { opacity: 0, transform: `translate3d(${travel}px, 0, 0) scale(.985)` },
        ],
        {
          duration: MOBILE_SWIPE_MOTION_MS,
          easing: "cubic-bezier(.18, .82, .24, 1)",
          fill: "forwards",
        },
      );
      void animation.finished.catch(() => undefined).then(() => {
        if (swipeOutgoingRef.current !== outgoing) return;
        swipeOutgoingRef.current = null;
        disposeSwipeSnapshot(outgoing);
      });
    }

    swipeCleanupTimerRef.current = window.setTimeout(() => {
      dialogRef.current?.removeAttribute("data-swipe-direction");
      const staleOutgoing = swipeOutgoingRef.current;
      swipeOutgoingRef.current = null;
      disposeSwipeSnapshot(staleOutgoing);
      swipeCleanupTimerRef.current = 0;
    }, MOBILE_SWIPE_CLEANUP_MS);
  };

  useLayoutEffect(() => {
    guardTapDismissal(OPEN_TAP_GUARD_MS);
  }, []);

  // A new render size reuses the current pixels and gesture state.
  useLayoutEffect(() => {
    window.clearTimeout(retryTimerRef.current);
    window.clearTimeout(sourceUpgradeTimerRef.current);
    sourceUpgradeTimerRef.current = 0;
    resetGesture();
    commitTransform(DEFAULT_TRANSFORM);
    wheelZoomBlockedUntilRef.current = 0;
    setThumbnailState({
      id: image.id,
      loaded: getViewerThumbnailStatus(image) === "ready",
      failed: false,
    });
    const originalReady = isDirectOriginalReady(image, sourceStrategy);
    setLoadState(initialViewerSourceState(image.id, originalReady));
    setFullResolutionState({
      id: image.id,
      requested: false,
      loaded: false,
      failed: false,
    });
  }, [
    image.id,
    sourceStrategy,
  ]);

  useLayoutEffect(() => {
    const viewer = dialogRef.current;
    if (!viewer) return;
    const previous = viewerScrollSnapshotRef.current;
    const imageChanged = previous.imageId !== image.id;
    const viewportChanged = previous.viewportWidth !== viewport.width
      || previous.viewportHeight !== viewport.height;

    if (transformRef.current.scale > MIN_SCALE) {
      if (imageChanged || viewportChanged) forceViewerScroll(0);
      commitTransform(constrainTransform(transformRef.current));
    } else if (imageChanged) {
      // Navigation starts each image at the top, while a resize keeps the current
      // position inside the image or details page.
      forceViewerScroll(0);
    } else if (viewportChanged) {
      const previousDetailsTop = Math.max(
        1,
        previous.detailsTop || previous.viewportHeight,
      );
      const nextDetailsTop = detailsSectionRef.current?.offsetTop ?? viewport.height;
      // Preserve an in-flight scroll when resizing has not moved the page boundary.
      if (nextDetailsTop === previousDetailsTop) {
        rememberViewerScroll(viewer);
        return;
      }
      const wasInDetails = previous.page === "details"
        || previous.scrollTop >= previousDetailsTop - VIEWER_SCROLL_EPSILON;
      const nextTop = wasInDetails
        ? nextDetailsTop + Math.max(0, previous.scrollTop - previousDetailsTop)
        : previous.page === "transition"
          ? nextDetailsTop * clamp(previous.scrollTop / previousDetailsTop, 0, 1)
          : 0;
      const maximumScroll = Math.max(0, viewer.scrollHeight - viewer.clientHeight);
      forceViewerScroll(clamp(nextTop, 0, maximumScroll));
    } else {
      rememberViewerScroll(viewer);
    }
  }, [image.id, viewport.width, viewport.height]);

  useLayoutEffect(() => {
    const viewer = dialogRef.current;
    const stage = stageRef.current;
    const surface = surfaceRef.current;
    if (!viewer || !stage || !surface) return;
    const visualViewport = window.visualViewport;
    let frame = 0;
    const update = () => {
      window.cancelAnimationFrame(frame);
      frame = 0;
      // Keep the gesture's coordinate system fixed until the contact ends.
      if (pointersRef.current.size) return;
      // Measure the visible part of the image page without following its scroll.
      const stageTop = stage.getBoundingClientRect().top + viewer.scrollTop;
      const viewportTop = (visualViewport?.offsetTop ?? 0) - stageTop;
      const visibleTop = Math.max(0, viewportTop);
      const visibleBottom = Math.min(stage.clientHeight,
        viewportTop + (visualViewport?.height ?? viewer.clientHeight));
      const offset = (visibleTop + visibleBottom - surface.clientHeight) / 2;
      viewer.style.setProperty("--viewer-frame-offset", `${offset}px`);
      viewer.style.setProperty("--viewer-visible-bottom", `${visibleBottom}px`);
    };
    const schedule = () => {
      if (!frame) frame = window.requestAnimationFrame(update);
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(stage);
    observer.observe(surface);
    observer.observe(viewer);
    window.addEventListener("resize", schedule);
    visualViewport?.addEventListener("resize", schedule);
    visualViewport?.addEventListener("scroll", schedule);
    document.addEventListener("fullscreenchange", schedule);
    return () => {
      window.cancelAnimationFrame(frame);
      observer.disconnect();
      window.removeEventListener("resize", schedule);
      visualViewport?.removeEventListener("resize", schedule);
      visualViewport?.removeEventListener("scroll", schedule);
      document.removeEventListener("fullscreenchange", schedule);
    };
  }, [contactActive]);

  useEffect(() => {
    const previouslyFocused = document.activeElement instanceof HTMLElement
      ? document.activeElement
      : null;
    const root = document.getElementById("root");
    const rootWasInert = root?.inert ?? false;
    const htmlOverflow = document.documentElement.style.overflow;
    const bodyOverflow = document.body.style.overflow;
    root && (root.inert = true);
    document.documentElement.style.overflow = "hidden";
    document.body.style.overflow = "hidden";
    const frame = window.requestAnimationFrame(() => {
      dialogRef.current?.focus({ preventScroll: true });
    });

    return () => {
      window.cancelAnimationFrame(frame);
      if (root) root.inert = rootWasInert;
      document.documentElement.style.overflow = htmlOverflow;
      document.body.style.overflow = bodyOverflow;
      if (previouslyFocused?.isConnected) previouslyFocused.focus({ preventScroll: true });
    };
  }, []);

  useEffect(() => {
    const viewer = dialogRef.current;
    const details = detailsSectionRef.current;
    const similar = similarSectionRef.current;
    const toolbar = details?.querySelector<HTMLElement>(".viewer-details-toolbar");
    if (!viewer || !details || !similar || !toolbar) return;

    let idleTimer = 0;
    let hovered = false;
    const reveal = () => {
      window.clearTimeout(idleTimer);
      const viewerTop = viewer.getBoundingClientRect().top;
      const similarBounds = similar.getBoundingClientRect();
      const scrollMargin = Number.parseFloat(getComputedStyle(similar).scrollMarginTop) || 0;
      const inRange = similar.dataset.similarActive === "true"
        && viewer.scrollTop > VIEWER_SCROLL_EPSILON
        && similarBounds.top <= viewerTop + scrollMargin + VIEWER_SCROLL_EPSILON
        && similarBounds.bottom > viewerTop;
      setDetailsToolbarInRange(inRange);
      if (!inRange) {
        hovered = false;
        setDetailsToolbarVisible(false);
        return;
      }
      setDetailsToolbarVisible(true);
      idleTimer = window.setTimeout(() => {
        if (!hovered && !toolbar.matches(":focus-visible")) {
          setDetailsToolbarVisible(false);
        }
      }, DETAILS_TOOLBAR_IDLE_MS);
    };
    const enterToolbar = (event: PointerEvent) => {
      if (event.pointerType === "touch") return;
      hovered = true;
      reveal();
    };
    const leaveToolbar = () => {
      hovered = false;
      reveal();
    };

    const layoutObserver = new ResizeObserver(reveal);
    layoutObserver.observe(viewer);
    layoutObserver.observe(similar);

    reveal();
    viewer.addEventListener("scroll", reveal, { passive: true });
    details.addEventListener("pointermove", reveal, { passive: true });
    details.addEventListener("pointerdown", reveal, { passive: true });
    details.addEventListener("keydown", reveal);
    toolbar.addEventListener("pointerenter", enterToolbar);
    toolbar.addEventListener("pointerleave", leaveToolbar);
    toolbar.addEventListener("focusin", reveal);
    toolbar.addEventListener("focusout", reveal);
    return () => {
      window.clearTimeout(idleTimer);
      layoutObserver.disconnect();
      viewer.removeEventListener("scroll", reveal);
      details.removeEventListener("pointermove", reveal);
      details.removeEventListener("pointerdown", reveal);
      details.removeEventListener("keydown", reveal);
      toolbar.removeEventListener("pointerenter", enterToolbar);
      toolbar.removeEventListener("pointerleave", leaveToolbar);
      toolbar.removeEventListener("focusin", reveal);
      toolbar.removeEventListener("focusout", reveal);
    };
  }, [image.id]);

  useEffect(() => {
    const updateFullscreenState = () => {
      setFullscreen(document.fullscreenElement === dialogRef.current);
    };
    setFullscreenAvailable(Boolean(
      document.fullscreenEnabled && dialogRef.current?.requestFullscreen,
    ));
    updateFullscreenState();
    document.addEventListener("fullscreenchange", updateFullscreenState);
    return () => {
      document.removeEventListener("fullscreenchange", updateFullscreenState);
      if (document.fullscreenElement === dialogRef.current) {
        void document.exitFullscreen().catch(() => undefined);
      }
    };
  }, []);

  useEffect(() => {
    if (
      scrollPage === "image"
      || scrollPageRef.current === "image"
      || similarActive
    ) return;
    onSearchSimilar(image);
  }, [image, onSearchSimilar, scrollPage, similarActive]);

  useEffect(() => {
    if (!thumbnailLoaded || similarActive || similarLoading || similarError || slideshowRunning || !canPreloadViewerNeighbors()) return;
    const timer = window.setTimeout(() => onSearchSimilar(image), 120);
    return () => clearTimeout(timer);
  }, [image.id, thumbnailLoaded, similarActive, similarLoading, similarError, slideshowRunning, onSearchSimilar]);

  const similarThumbnailsRef = useRef(new Map<string, HTMLImageElement>());
  useEffect(() => () => {
    for (const img of similarThumbnailsRef.current.values()) img.removeAttribute("src");
    similarThumbnailsRef.current.clear();
  }, [image.id]);
  useEffect(() => {
    if (!similarActive) return;
    const thumbnails = similarThumbnailsRef.current;
    if (!showRecommendations && canPreloadViewerNeighbors()) {
      for (const item of similarImages.slice(0, 12)) {
        const url = viewerThumbnailUrl(item);
        if (thumbnails.has(url)) continue;
        const img = new Image();
        img.decoding = "async";
        img.fetchPriority = "low";
        img.src = url;
        thumbnails.set(url, img);
      }
    } else if (showRecommendations) {
      for (const img of thumbnails.values()) img.setAttribute("fetchpriority", "high");
    }
  }, [similarActive, similarImages, showRecommendations]);

  const toggleFullscreen = async () => {
    try {
      if (document.fullscreenElement === dialogRef.current) {
        await document.exitFullscreen();
      } else {
        await dialogRef.current?.requestFullscreen();
      }
    } catch (error) {
      console.warn("Pixhelf could not change fullscreen mode", error);
    }
  };

  const navigation = useViewerNavigation({
    viewerRef: dialogRef,
    canPrevious,
    canNext: activeIndex < images.length - 1,
    hasMore,
    onNavigate: (direction, signal) => {
      parkViewerControlFocus();
      onNavigate(direction, signal);
    },
    onLoadMoreImages,
  });

  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Tab") {
        const focusable = Array.from(
          dialogRef.current?.querySelectorAll<HTMLElement>(
            'button:not(:disabled):not([aria-disabled="true"]), a[href], [tabindex]:not([tabindex="-1"])',
          ) ?? [],
        ).filter((element) => !element.closest("[inert]") && element.getClientRects().length > 0);
        if (!focusable.length) return;
        const first = focusable[0];
        const last = focusable[focusable.length - 1];
        if (document.activeElement === dialogRef.current) {
          event.preventDefault();
          (event.shiftKey ? last : first).focus();
        } else if (event.shiftKey && document.activeElement === first) {
          event.preventDefault();
          last.focus();
        } else if (!event.shiftKey && document.activeElement === last) {
          event.preventDefault();
          first.focus();
        }
        return;
      }
      if (event.metaKey || event.ctrlKey || event.altKey) return;
      switch (event.key) {
        case "Escape":
          if (document.fullscreenElement === dialogRef.current) return;
          event.preventDefault();
          onClose();
          break;
        case "+":
        case "=":
          event.preventDefault();
          zoomBy(0.5);
          break;
        case "-":
          event.preventDefault();
          zoomBy(-0.5);
          break;
        case "0":
          event.preventDefault();
          commitTransform(DEFAULT_TRANSFORM);
          break;
        case "ArrowDown":
        case "PageDown":
          if (
            transformRef.current.scale <= MIN_SCALE &&
            (dialogRef.current?.scrollTop ?? 0) < (detailsSectionRef.current?.offsetTop ?? Infinity)
          ) {
            event.preventDefault();
            scrollToDetails(true);
          }
          break;
        case "ArrowUp":
        case "PageUp":
          if (
            transformRef.current.scale <= MIN_SCALE &&
            (dialogRef.current?.scrollTop ?? 0) > 1
          ) {
            event.preventDefault();
            scrollToImage(true);
          }
          break;
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [image.id, onClose, viewport.width, viewport.height]);

  useViewerPreloads(images, activeIndex, viewport, viewportBitmapCapable, videoCover ? thumbnailLoaded : currentLoadState.loaded,
    contactActive || dragging || transform.scale > MIN_SCALE || scrollPage !== "image");

  useEffect(() => {
    if (
      !useViewportBitmapRenderer
      || currentFullResolution.requested
      || transform.scale <= MIN_SCALE
    ) return;
    setFullResolutionState((current) => current.id === image.id
      ? { ...current, requested: true, failed: false }
      : { id: image.id, requested: true, loaded: false, failed: false });
  }, [
    currentFullResolution.requested,
    image.id,
    transform.scale,
    useViewportBitmapRenderer,
  ]);

  useEffect(() => {
    if (!compactViewport || reducedMotion()) {
      disposeSwipeSnapshot(preparedSwipeSnapshotRef.current?.element ?? null);
      preparedSwipeSnapshotRef.current = null;
      return;
    }
    let disposed = false;
    let prepared: PreparedSwipeSnapshot | null = null;
    let idleHandle = 0;
    let fallbackTimer = 0;
    const prepare = () => {
      if (disposed) return;
      prepared = prepareSwipeSnapshot();
      if (prepared) preparedSwipeSnapshotRef.current = prepared;
    };
    const idleScheduler = window as IdleScheduler;
    if (idleScheduler.requestIdleCallback) {
      idleHandle = idleScheduler.requestIdleCallback(prepare, { timeout: 180 });
    } else {
      fallbackTimer = globalThis.setTimeout(prepare, 32);
    }
    return () => {
      disposed = true;
      if (idleHandle) idleScheduler.cancelIdleCallback?.(idleHandle);
      globalThis.clearTimeout(fallbackTimer);
      if (preparedSwipeSnapshotRef.current === prepared) {
        preparedSwipeSnapshotRef.current = null;
        disposeSwipeSnapshot(prepared?.element ?? null);
      }
    };
  }, [
    compactViewport,
    image.id,
    thumbnailLoaded,
    viewportRender.height,
    viewportRender.width,
  ]);

  useEffect(() => () => {
    window.clearTimeout(retryTimerRef.current);
    window.clearTimeout(sourceUpgradeTimerRef.current);
    window.clearTimeout(nativeUpgradeTimerRef.current);
    window.clearTimeout(swipeCleanupTimerRef.current);
    cancelTransformFrame();
    disposeSwipeSnapshot(swipeOutgoingRef.current);
    swipeOutgoingRef.current = null;
    disposeSwipeSnapshot(preparedSwipeSnapshotRef.current?.element ?? null);
    preparedSwipeSnapshotRef.current = null;
  }, []);

  const handleOriginalError = () => {
    const { attempt } = currentLoadState;
    if (dialogRef.current?.dataset.imageId !== image.id) return;
    if (attempt === 0) {
      window.clearTimeout(retryTimerRef.current);
      retryTimerRef.current = window.setTimeout(() => {
        if (dialogRef.current?.dataset.imageId !== image.id) return;
        setLoadState((current) => current.id === image.id && current.attempt !== attempt
          ? current
          : pendingViewerSourceState(image.id, attempt + 1));
      }, 900);
      return;
    }
    setLoadState((current) => current.id === image.id && current.attempt !== attempt
      ? current
      : pendingViewerSourceState(image.id, attempt, true));
  };

  const retryOriginal = () => {
    window.clearTimeout(retryTimerRef.current);
    setLoadState(pendingViewerSourceState(
      image.id,
      currentLoadState.attempt + 1,
    ));
  };

  useLayoutEffect(() => {
    const canvas = canvasRef.current;
    return () => {
      window.clearTimeout(nativeUpgradeTimerRef.current);
      if (!canvas) return;
      canvas.width = 0;
      canvas.height = 0;
    };
  }, [fullSource, useCanvasRenderer]);

  useLayoutEffect(() => {
    if (
      !useViewportBitmapRenderer
      || viewerIsBusy()
    ) return;
    const asset = getReadyViewerViewportRenderAsset(
      image,
      viewportRender.width,
      viewportRender.height,
      currentLoadState.attempt,
    );
    const canvas = canvasRef.current;
    if (!asset?.bitmap || !canvas) return;
    const sourceKey = `${fullSource}@${asset.width}x${asset.height}`;
    try {
      if (canvas.dataset.renderedSource !== sourceKey) {
        drawViewerCanvas(canvas, asset.bitmap, asset.width, asset.height, sourceKey);
      }
      markOriginalReady(image.id, currentLoadState.attempt, "direct");
    } catch (error) {
      console.warn("Pixhelf could not reuse the prepared viewer image", error);
    }
  }, [
    fullSource,
    image.id,
    useViewportBitmapRenderer,
    viewportRender.height,
    viewportRender.width,
  ]);

  useEffect(() => {
    if (!useCanvasRenderer) return;
    let disposed = false;
    let frame = 0;
    let settleTimer = 0;
    const attempt = currentLoadState.attempt;
    const viewportAsset = useViewportBitmapRenderer
      ? getViewerViewportRenderAsset(
        image,
        viewportRender.width,
        viewportRender.height,
        attempt,
        "high",
      )
      : null;
    const originalAsset = useSafeCanvasRenderer
      ? getViewerOriginalAsset(image, attempt, "high")
      : null;

    const renderOriginal = () => {
      const status = viewportAsset?.status ?? originalAsset?.status;
      if (disposed || status === "loading") return;
      if (status === "failed") {
        handleOriginalError();
        return;
      }
      try {
        const renderScale = useViewportBitmapRenderer
          ? 1
          : Math.min(1, MAX_RENDER_EDGE / Math.max(1, image.width, image.height));
        const renderWidth = viewportAsset?.width
          ?? Math.max(1, Math.round(image.width * renderScale));
        const renderHeight = viewportAsset?.height
          ?? Math.max(1, Math.round(image.height * renderScale));
        const source = viewportAsset?.bitmap ?? originalAsset?.element;
        const canvas = canvasRef.current;
        if (!canvas || !source) throw new Error("canvas renderer is unavailable");
        const sourceKey = `${fullSource}@${renderWidth}x${renderHeight}`;
        if (canvas.dataset.renderedSource !== sourceKey) {
          drawViewerCanvas(canvas, source, renderWidth, renderHeight, sourceKey);
        }

        window.clearTimeout(retryTimerRef.current);
        markOriginalReady(image.id, attempt);
      } catch (error) {
        if (disposed) return;
        console.warn("Pixhelf could not render the original image", error);
        handleOriginalError();
      }
    };

    const scheduleRender = () => {
      if (disposed || frame || settleTimer) return;
      const swipeInProgress = useViewportBitmapRenderer
        && dialogRef.current?.hasAttribute("data-swipe-direction");
      if (viewerIsBusy(useViewportBitmapRenderer)) {
        settleTimer = window.setTimeout(() => {
          settleTimer = 0;
          scheduleRender();
        }, swipeInProgress ? MOBILE_RENDER_SETTLE_MS : 48);
        return;
      }
      frame = window.requestAnimationFrame(() => {
        frame = 0;
        if (viewerIsBusy(useViewportBitmapRenderer)) {
          scheduleRender();
          return;
        }
        renderOriginal();
      });
    };

    scheduleRender();
    const pending = viewportAsset ?? originalAsset;
    if (pending?.status === "loading") void pending.promise.then(scheduleRender);
    return () => {
      disposed = true;
      if (frame) window.cancelAnimationFrame(frame);
      window.clearTimeout(settleTimer);
    };
  }, [
    fullSource,
    image.id,
    image.width,
    image.height,
    useCanvasRenderer,
    useSafeCanvasRenderer,
    useViewportBitmapRenderer,
    viewportRender.height,
    viewportRender.width,
  ]);

  const beginContact = (id: number, point: PointerPoint, pointerType: string) => {
    if (pointersRef.current.has(id)) return;
    if (pointerType !== "mouse" && pointersRef.current.size === 0) clearSwipeMotion();
    if (pointersRef.current.size === 0) {
      setContactActive(true);
      const viewer = dialogRef.current;
      if (viewer && pointerType !== "touch") forceViewerScroll(viewer.scrollTop);
      const surface = surfaceRef.current;
      const media = mediaRef.current;
      if (surface && media) {
        gestureGeometryRef.current = {
          surfaceWidth: surface.clientWidth,
          surfaceHeight: surface.clientHeight,
          mediaWidth: media.offsetWidth,
          mediaHeight: media.offsetHeight,
          surfaceBounds: surface.getBoundingClientRect(),
        };
      }
    }
    pointersRef.current.set(id, point);

    if (pointersRef.current.size === 1) {
      const previous = pendingTapRef.current;
      const startedAt = performance.now();
      const distance = pointerType === "mouse" ? DOUBLE_CLICK_DISTANCE_PX : DOUBLE_TAP_DISTANCE_PX;
      // Hold the dismissal as soon as a new contact begins, before it turns into a tap or drag.
      clearPendingTap();
      gestureStartRef.current = {
        point,
        transform: transformRef.current,
        scrollTop: dialogRef.current?.scrollTop ?? 0,
        startedAt,
        pointerType,
        doubleTap: previous?.pointerType === pointerType
          && startedAt - previous.at <= DOUBLE_TAP_DELAY_MS
          && pointDistance(previous.point, point) <= distance,
        tapBlocked: dismissingMenuRef.current,
      };
      gestureAxisRef.current = null;
      gestureModeRef.current = null;
    } else if (pointersRef.current.size === 2) {
      const [first, second] = Array.from(pointersRef.current.values());
      pinchedRef.current = true;
      gestureModeRef.current = "pinch";
      if ((dialogRef.current?.scrollTop ?? scrollTopRef.current) <= VIEWER_SCROLL_EPSILON) {
        pinchStartRef.current = {
          distance: Math.max(1, pointDistance(first, second)),
          midpoint: pointMidpoint(first, second),
          transform: transformRef.current,
        };
      } else {
        pinchStartRef.current = null;
      }
    }
  };

  const moveContact = (id: number, point: PointerPoint) => {
    if (!pointersRef.current.has(id)) return;
    pointersRef.current.set(id, point);

    if (pointersRef.current.size >= 2 && pinchStartRef.current) {
      setDragging(true);
      const [first, second] = Array.from(pointersRef.current.values());
      const start = pinchStartRef.current;
      const midpoint = pointMidpoint(first, second);
      const scale = clamp(
        start.transform.scale * pointDistance(first, second) / start.distance,
        MIN_SCALE,
        MAX_SCALE,
      );
      const bounds = gestureGeometryRef.current?.surfaceBounds
        ?? surfaceRef.current?.getBoundingClientRect();
      if (!bounds) return;
      const center = {
        x: bounds.left + bounds.width / 2,
        y: bounds.top + bounds.height / 2,
      };
      const imagePoint = {
        x: (start.midpoint.x - center.x - start.transform.x) / start.transform.scale,
        y: (start.midpoint.y - center.y - start.transform.y) / start.transform.scale,
      };
      stageTransform(constrainTransform({
        scale,
        x: midpoint.x - center.x - imagePoint.x * scale,
        y: midpoint.y - center.y - imagePoint.y * scale,
      }));
      return;
    }
    if (pointersRef.current.size >= 2 || pinchedRef.current) return;

    const start = gestureStartRef.current;
    if (!start || pointersRef.current.size !== 1) return;
    const deltaX = point.x - start.point.x;
    const deltaY = point.y - start.point.y;
    if (!gestureAxisRef.current && Math.hypot(deltaX, deltaY) > 7) {
      setDragging(true);
      clearControlPresses();
      gestureAxisRef.current = Math.abs(deltaX) >= Math.abs(deltaY) ? "x" : "y";
      gestureModeRef.current = start.transform.scale > MIN_SCALE
        ? "pan"
        : start.scrollTop > VIEWER_SCROLL_EPSILON
          ? "page"
          : gestureAxisRef.current === "x"
            ? "navigate"
            : deltaY < 0
              ? "page"
              : "dismiss";
    }

    if (gestureModeRef.current === "pan") {
      forceViewerScroll(0);
      stageTransform(constrainTransform({
        ...start.transform,
        x: start.transform.x + deltaX,
        y: start.transform.y + deltaY,
      }));
      return;
    }

    const surface = surfaceRef.current;
    if (gestureModeRef.current === "navigate") {
      const navigationAvailable = deltaX < 0 ? canNext : deltaX > 0 && canPrevious;
      const maximumTravel = Math.max(
        1,
        (gestureGeometryRef.current?.surfaceWidth ?? surface?.clientWidth ?? 360) * 0.94,
      );
      stageTransform({
        scale: 1,
        x: navigationAvailable
          ? clamp(deltaX * 0.92, -maximumTravel, maximumTravel)
          : rubberBand(deltaX, Math.max(72, maximumTravel * 0.22)) * 0.38,
        y: 0,
      });
    } else if (gestureModeRef.current === "page") {
      // Native touch scrolling supplies momentum and can be stopped by the next contact.
      if (start.pointerType === "touch") return;
      const viewer = dialogRef.current;
      if (viewer) {
        const maximumScroll = Math.max(0, viewer.scrollHeight - viewer.clientHeight);
        forceViewerScroll(clamp(start.scrollTop - deltaY, 0, maximumScroll));
        if (transformRef.current.x || transformRef.current.y) stageTransform(DEFAULT_TRANSFORM);
        return;
      }
    } else if (gestureModeRef.current === "dismiss") {
      stageTransform({
        scale: 1,
        x: 0,
        y: rubberBand(
          Math.max(0, deltaY),
          Math.max(
            80,
            (gestureGeometryRef.current?.surfaceHeight ?? surface?.clientHeight ?? 640) * 0.2,
          ),
        ),
      });
    }
  };

  const handleImageTap = (point: PointerPoint, start: GestureStart) => {
    const viewer = dialogRef.current;
    const target = document.elementFromPoint(point.x, point.y);
    if (!viewer || viewer.scrollTop > VIEWER_SCROLL_EPSILON || !target
      || !gestureSurfaceRef.current?.contains(target)
      || target.closest(".viewer-nav") || target.closest(VIEWER_MEDIA_CONTROL)) return;

    if (start.doubleTap) {
      guardTapDismissal(DOUBLE_TAP_DELAY_MS);
      zoomAt(transformRef.current.scale > MIN_SCALE ? MIN_SCALE : DOUBLE_TAP_SCALE, point);
      return;
    }

    const media = mediaRef.current;
    const replayMotion = start.transform.scale <= MIN_SCALE && image.motion && media?.contains(target);
    const timer = window.setTimeout(() => {
      if (pendingTapRef.current?.timer !== timer) return;
      pendingTapRef.current = null;
      if (!viewer.isConnected || viewer.scrollTop > VIEWER_SCROLL_EPSILON || mediaRef.current !== media) return;
      if (replayMotion) media?.dispatchEvent(new Event(MEDIA_PREVIEW_PLAY_EVENT));
      // Classify dismissal at press time, including taps released after the guard expires.
      else if (start.startedAt >= dismissTapBlockedUntilRef.current) onClose();
    }, DOUBLE_TAP_DELAY_MS);
    pendingTapRef.current = { point, pointerType: start.pointerType, at: performance.now(), timer };
  };

  const finishContact = (
    id: number,
    point: PointerPoint,
    pointerType: string,
  ) => {
    if (!pointersRef.current.has(id)) return;
    flushStagedTransform();
    const pointerCount = pointersRef.current.size;
    pointersRef.current.delete(id);

    if (pointerCount > 1) {
      const remaining = pointersRef.current.values().next().value as PointerPoint | undefined;
      pinchStartRef.current = null;
      if (remaining) {
        gestureStartRef.current = {
          point: remaining,
          transform: transformRef.current,
          scrollTop: dialogRef.current?.scrollTop ?? 0,
          startedAt: performance.now(),
          pointerType,
        };
      }
      return;
    }

    setContactActive(false);
    setDragging(false);
    clearControlPresses();
    const start = gestureStartRef.current;
    const gestureMode = gestureModeRef.current;
    gestureStartRef.current = null;
    pinchStartRef.current = null;
    gestureAxisRef.current = null;
    gestureModeRef.current = null;
    const wasPinched = pinchedRef.current;
    pinchedRef.current = false;
    if (wasPinched) {
      guardTapDismissal(DOUBLE_TAP_DELAY_MS);
      commitTransform(constrainTransform(transformRef.current));
      gestureGeometryRef.current = null;
      return;
    }
    if (!start) {
      gestureGeometryRef.current = null;
      return;
    }

    const deltaX = point.x - start.point.x;
    const deltaY = point.y - start.point.y;
    const elapsed = Math.max(1, performance.now() - start.startedAt);
    const isTap = !start.tapBlocked && !gestureMode && Math.hypot(deltaX, deltaY) < 10 && elapsed < 500;

    if (start.transform.scale > MIN_SCALE) {
      if (isTap) {
        handleImageTap(point, start);
        gestureGeometryRef.current = null;
        return;
      }
      commitTransform(constrainTransform(transformRef.current));
      gestureGeometryRef.current = null;
      return;
    }

    const surface = surfaceRef.current;
    const surfaceWidth = gestureGeometryRef.current?.surfaceWidth
      ?? surface?.clientWidth
      ?? 360;
    const isTouchSwipe = start.pointerType === "touch";
    const horizontalDistance = Math.abs(deltaX);
    const horizontalThreshold = isTouchSwipe
      ? clamp(
        surfaceWidth * TOUCH_SWIPE_DISTANCE_RATIO,
        TOUCH_SWIPE_MIN_DISTANCE_PX,
        TOUCH_SWIPE_MAX_DISTANCE_PX,
      )
      : Math.max(54, surfaceWidth * 0.11);
    const horizontalFlick = horizontalDistance > (
      isTouchSwipe ? TOUCH_SWIPE_FLICK_MIN_DISTANCE_PX : 30
    ) && horizontalDistance / elapsed > (
      isTouchSwipe ? TOUCH_SWIPE_FLICK_VELOCITY : 0.48
    );
    const verticalThreshold = Math.max(
      84,
      (gestureGeometryRef.current?.surfaceHeight ?? surface?.clientHeight ?? 640) * 0.12,
    );
    const verticalFlick = deltaY > 38 && deltaY / elapsed > 0.52;

    if (
      gestureMode === "navigate" &&
      horizontalDistance > Math.abs(deltaY) &&
      (horizontalDistance >= horizontalThreshold || horizontalFlick)
    ) {
      if (deltaX < 0 && canNext) {
        navigateWithSwipeMotion(1);
        gestureGeometryRef.current = null;
        return;
      }
      if (deltaX > 0 && canPrevious) {
        navigateWithSwipeMotion(-1);
        gestureGeometryRef.current = null;
        return;
      }
    }
    if (gestureMode === "page") {
      gestureGeometryRef.current = null;
      return;
    }
    if (
      gestureMode === "dismiss" &&
      deltaY > Math.abs(deltaX) &&
      (deltaY >= verticalThreshold || verticalFlick)
    ) {
      onClose();
      gestureGeometryRef.current = null;
      return;
    }

    commitTransform(DEFAULT_TRANSFORM);
    if (isTap) {
      handleImageTap(point, start);
    }
    gestureGeometryRef.current = null;
  };

  const finishNavigationContact = (commitTap = false, releaseCapture = true) => {
    const contact = navigationContactRef.current;
    navigationContactRef.current = null;
    if (!contact) return;
    delete contact.button.dataset.pressed;
    contact.hold.finish(commitTap);
    const surface = gestureSurfaceRef.current;
    if (releaseCapture && contact.pointerType !== "touch") {
      try {
        if (surface?.hasPointerCapture(contact.id)) surface.releasePointerCapture(contact.id);
      } catch {
        // The browser may have already cancelled this contact.
      }
    }
  };

  const promoteNavigationContact = (contact: NavigationContact) => {
    finishNavigationContact(false, false);
    // A second finger may join after a held contact has moved across the image.
    // Pinch from that live position; an uncommitted drag keeps its original origin.
    beginContact(contact.id, contact.hold.repeating ? contact.latestPoint : contact.point, contact.pointerType);
    if (gestureStartRef.current && !contact.hold.repeating) gestureStartRef.current.startedAt = contact.startedAt;
  };

  const beginSurfaceContact: GestureHandlers["begin"] = (id, point, pointerType, target) => {
    const contact = navigationContactRef.current;
    if (contact) {
      if (contact.id === id) return;
      // A second finger turns an edge hold into the same pinch as anywhere else.
      promoteNavigationContact(contact);
    }
    const button = target instanceof Element ? target.closest<HTMLElement>(".viewer-nav") : null;
    if (button && pointersRef.current.size === 0) {
      clearPendingTap();
      const direction = button.dataset.navigationDirection === "-1" ? -1 : 1;
      const available = button.getAttribute("aria-disabled") !== "true";
      navigationContactRef.current = {
        id, point, latestPoint: point, pointerType, button, startedAt: performance.now(),
        hold: available ? navigation.beginHold(direction, pointerType === "touch") : { repeating: false, finish: () => {} },
      };
      if (available) button.dataset.pressed = "true";
      return;
    }
    beginContact(id, point, pointerType);
  };

  const moveSurfaceContact = (id: number, point: PointerPoint) => {
    const contact = navigationContactRef.current;
    if (contact?.id === id) {
      contact.latestPoint = point;
      // Once the long press wins, keep its direction until release. Moving before
      // that point still starts the usual swipe, page scroll, dismiss or image pan.
      if (contact.hold.repeating) return;
      if (pointDistance(contact.point, point) <= 7) return;
      promoteNavigationContact(contact);
    }
    moveContact(id, point);
  };

  const finishSurfaceContact: GestureHandlers["finish"] = (id, point, pointerType) => {
    if (navigationContactRef.current?.id === id) moveSurfaceContact(id, point);
    if (navigationContactRef.current?.id === id) finishNavigationContact(true);
    else finishContact(id, point, pointerType);
  };

  const cancelContacts = () => {
    finishNavigationContact();
    flushStagedTransform();
    const settled = constrainTransform(transformRef.current);
    resetGesture();
    commitTransform(settled);
  };

  const beginPointer = (event: React.PointerEvent<HTMLDivElement>) => {
    // Touch input is handled by non-passive native TouchEvent listeners below. Keeping
    // it out of this path prevents browsers that emit both event families from applying
    // every movement twice.
    if (event.pointerType === "touch") return;
    if (event.button !== 0) return;
    if (event.target instanceof Element && event.target.closest(VIEWER_MEDIA_CONTROL)) return;
    event.preventDefault();
    try {
      event.currentTarget.setPointerCapture(event.pointerId);
    } catch {
      // Some pen/browser combinations do not allow capture here.
    }
    beginSurfaceContact(
      event.pointerId,
      { x: event.clientX, y: event.clientY },
      event.pointerType,
      event.target,
    );
  };

  const movePointer = (event: React.PointerEvent<HTMLDivElement>) => {
    if (event.pointerType === "touch") return;
    if (!pointersRef.current.has(event.pointerId) && navigationContactRef.current?.id !== event.pointerId) return;
    if (event.buttons === 0) {
      cancelContacts();
      return;
    }
    event.preventDefault();
    moveSurfaceContact(event.pointerId, { x: event.clientX, y: event.clientY });
  };

  const finishPointer = (event: React.PointerEvent<HTMLDivElement>) => {
    if (event.pointerType === "touch" || event.button !== 0) return;
    finishSurfaceContact(
      event.pointerId,
      { x: event.clientX, y: event.clientY },
      event.pointerType,
    );
    try {
      event.currentTarget.releasePointerCapture(event.pointerId);
    } catch {
      // The browser may have released capture already.
    }
  };

  const cancelPointer = (event: React.PointerEvent<HTMLDivElement>) => {
    if (event.pointerType !== "touch" && (
      pointersRef.current.has(event.pointerId) || navigationContactRef.current?.id === event.pointerId
    )) cancelContacts();
  };

  gestureHandlersRef.current = {
    begin: beginSurfaceContact,
    move: moveSurfaceContact,
    finish: finishSurfaceContact,
    cancel: cancelContacts,
  };

  useEffect(() => {
    const surface = gestureSurfaceRef.current;
    if (!surface) return;

    const controlContact = (event: Event) => event.target instanceof Element
      && Boolean(event.target.closest(VIEWER_MEDIA_CONTROL));
    const handleViewerContact = (event: PointerEvent) => {
      const viewer = dialogRef.current;
      if (!viewer || !(event.target instanceof Node) || !viewer.contains(event.target)) return;
      const onSurface = surface.contains(event.target) && !controlContact(event);
      // Read the popover before its document listener handles the outside press.
      dismissingMenuRef.current = onSurface && Boolean(viewer.querySelector(".photo-card-menu:popover-open"));
      if (!onSurface || dismissingMenuRef.current || event.button !== 0) {
        clearPendingTap();
        if (gestureStartRef.current) gestureStartRef.current.tapBlocked = true;
      }
    };
    const openImageMenu = () => {
      gestureHandlersRef.current?.cancel();
    };
    const interruptGesture = () => gestureHandlersRef.current?.cancel();
    const handleVisibility = () => { if (document.hidden) interruptGesture(); };
    const touchPoint = (touch: Touch): PointerPoint => ({
      x: touch.clientX,
      y: touch.clientY,
    });
    const handleTouchStart = (event: TouchEvent) => {
      if (controlContact(event)) return;
      for (const touch of Array.from(event.changedTouches)) {
        gestureHandlersRef.current?.begin(touch.identifier, touchPoint(touch), "touch", touch.target);
      }
      if (event.cancelable && (pointersRef.current.size > 1 || transformRef.current.scale > MIN_SCALE)) {
        event.preventDefault();
      }
    };
    const handleTouchMove = (event: TouchEvent) => {
      if (controlContact(event)) return;
      for (const touch of Array.from(event.changedTouches)) {
        gestureHandlersRef.current?.move(touch.identifier, touchPoint(touch));
      }
      if (event.cancelable && (navigationContactRef.current?.hold.repeating
        || (gestureModeRef.current && gestureModeRef.current !== "page"))) {
        event.preventDefault();
      }
    };
    const handleTouchEnd = (event: TouchEvent) => {
      if (controlContact(event)) return;
      if (event.cancelable && gestureModeRef.current !== "page") event.preventDefault();
      for (const touch of Array.from(event.changedTouches)) {
        gestureHandlersRef.current?.finish(touch.identifier, touchPoint(touch), "touch");
      }
    };
    const handleTouchCancel = (event: TouchEvent) => {
      if (controlContact(event)) return;
      gestureHandlersRef.current?.cancel();
    };

    surface.addEventListener(CARD_MENU_EVENT, openImageMenu, true);
    surface.addEventListener("touchstart", handleTouchStart, { passive: false });
    surface.addEventListener("touchmove", handleTouchMove, { passive: false });
    surface.addEventListener("touchend", handleTouchEnd, { passive: false });
    surface.addEventListener("touchcancel", handleTouchCancel, { passive: false });
    window.addEventListener("pointerdown", handleViewerContact, true);
    window.addEventListener("blur", interruptGesture);
    window.addEventListener("pagehide", interruptGesture);
    window.addEventListener("keydown", interruptGesture);
    document.addEventListener("visibilitychange", handleVisibility);
    return () => {
      surface.removeEventListener(CARD_MENU_EVENT, openImageMenu, true);
      surface.removeEventListener("touchstart", handleTouchStart);
      surface.removeEventListener("touchmove", handleTouchMove);
      surface.removeEventListener("touchend", handleTouchEnd);
      surface.removeEventListener("touchcancel", handleTouchCancel);
      window.removeEventListener("pointerdown", handleViewerContact, true);
      window.removeEventListener("blur", interruptGesture);
      window.removeEventListener("pagehide", interruptGesture);
      window.removeEventListener("keydown", interruptGesture);
      document.removeEventListener("visibilitychange", handleVisibility);
      finishNavigationContact();
      clearPendingTap();
    };
  }, []);

  const handleViewerScroll = (event: React.SyntheticEvent<HTMLDivElement, Event>) => {
    const viewer = event.currentTarget;
    const previousTop = scrollTopRef.current;
    const nextTop = viewer.scrollTop;
    if (transformRef.current.scale > MIN_SCALE && nextTop > VIEWER_SCROLL_EPSILON) {
      forceViewerScroll(0);
      return;
    }
    scrollTopRef.current = nextTop;
    const page = syncScrollPage(nextTop) ?? scrollPageRef.current;
    rememberViewerScroll(viewer, page);
    if (nextTop > VIEWER_SCROLL_EPSILON || previousTop > VIEWER_SCROLL_EPSILON) {
      clearPendingTap();
      wheelZoomBlockedUntilRef.current = performance.now() + WHEEL_HANDOFF_DELAY_MS;
    }
  };

  const handleWheel = (event: React.WheelEvent<HTMLDivElement>) => {
    clearPendingTap();
    const now = performance.now();
    const scrollTop = dialogRef.current?.scrollTop ?? scrollTopRef.current;
    if (scrollTop > VIEWER_SCROLL_EPSILON) {
      if (event.ctrlKey) event.preventDefault();
      return;
    }
    const currentScale = transformRef.current.scale;
    if (currentScale <= MIN_SCALE && !event.ctrlKey && event.deltaY > 0) {
      if (now < wheelZoomBlockedUntilRef.current) event.preventDefault();
      return;
    }
    if (now < wheelZoomBlockedUntilRef.current) {
      event.preventDefault();
      return;
    }
    event.preventDefault();
    const deltaMultiplier = event.deltaMode === WheelEvent.DOM_DELTA_LINE
      ? 16
      : event.deltaMode === WheelEvent.DOM_DELTA_PAGE
        ? surfaceRef.current?.clientHeight ?? viewport.height
        : 1;
    const normalizedDelta = clamp(event.deltaY * deltaMultiplier, -160, 160);
    const nextScale = currentScale * Math.exp(-normalizedDelta * 0.002);
    if (currentScale > MIN_SCALE && nextScale <= MIN_SCALE) {
      wheelZoomBlockedUntilRef.current = now + WHEEL_HANDOFF_DELAY_MS;
    }
    zoomAt(nextScale, { x: event.clientX, y: event.clientY });
  };

  const liveTransform = transformRef.current;
  const viewerStyle = {
    "--viewer-dismiss-progress": String(
      liveTransform.scale === 1
        ? clamp(
          Math.max(0, liveTransform.y)
            / Math.max(1, gestureGeometryRef.current?.surfaceHeight ?? surfaceRef.current?.clientHeight ?? 640),
          0,
          0.45,
        )
        : 0,
    ),
  } as CSSProperties;
  const mediaWidth = mediaDimensions.width;
  const mediaHeight = mediaDimensions.height;
  const nativeOriginalActive = currentFullResolution.loaded
    && liveTransform.scale > MIN_SCALE;
  const displaySource = resolveViewerDisplaySource({
    sourceLoaded: currentLoadState.loaded,
    thumbnailLoaded,
    viewportBitmapRenderer: useViewportBitmapRenderer,
    nativeOriginalActive,
  });
  const renderer = sourceStrategy === "viewport-upgrade"
    ? "viewport-bitmap"
    : sourceStrategy === "bounded-canvas"
      ? "safe-canvas"
      : "native";
  const mediaStyle = {
    width: `${mediaWidth}px`,
    height: `${mediaHeight}px`,
    aspectRatio: `${image.width} / ${image.height}`,
    transform: `translate3d(${liveTransform.x}px, ${liveTransform.y}px, 0) scale(${liveTransform.scale})`,
  } as CSSProperties;
  const viewer = (
    <div
      ref={dialogRef}
      className="image-viewer"
      role="dialog"
      aria-modal="true"
      aria-label={`${videoCover ? "视频封面" : "图片查看器"}：${image.name}`}
      data-media-type={videoCover ? "video-cover" : undefined}
      data-image-id={image.id}
      data-image-name={image.name}
      data-full-loaded={currentLoadState.loaded}
      data-full-failed={currentLoadState.failed}
      data-source-presentation={currentLoadState.presentation}
      data-source-strategy={sourceStrategy}
      data-thumbnail-loaded={thumbnailLoaded}
      data-thumbnail-failed={thumbnailFailed}
      data-display-source={displaySource}
      data-native-original-requested={currentFullResolution.requested}
      data-native-original-loaded={currentFullResolution.loaded}
      data-native-original-active={nativeOriginalActive}
      data-zoomed={liveTransform.scale > MIN_SCALE}
      data-dragging={dragging}
      data-page={scrollPage}
      data-renderer={renderer}
      data-control-system="unified"
      data-ui-layout="floating"
      data-scroll-mode="continuous"
      data-mouse-side-navigation="true"
      data-mobile-swipe-motion="interruptible"
      data-mobile-gesture-renderer="raf-dom"
      data-mobile-original-policy={useViewportBitmapRenderer ? "zoom-only" : "direct"}
      tabIndex={-1}
      onScroll={handleViewerScroll}
      style={viewerStyle}
    >
      <section ref={stageRef} className="viewer-stage" aria-label="图片浏览区域">
        <div className="viewer-backdrop" aria-hidden="true" />

      <header className="viewer-header">
        <button type="button" className="viewer-control viewer-close" onClick={onClose}
          data-slideshow-playing={slideshowRequest > 0 && slideshowPlaying}
          aria-description={slideshowRequest > 0 ? slideshowPlaying ? "幻灯片播放中" : "幻灯片已暂停" : undefined}
          onPointerDown={event => {
            if (event.button === 0 && event.isPrimary) event.currentTarget.dataset.pressed = "true";
          }}
          onPointerUp={event => { delete event.currentTarget.dataset.pressed; }}
          onPointerCancel={event => { delete event.currentTarget.dataset.pressed; }}
          onPointerLeave={event => { delete event.currentTarget.dataset.pressed; }}
          onLostPointerCapture={event => { delete event.currentTarget.dataset.pressed; }}
          aria-label="关闭查看器" title="关闭查看器 (Esc)">
          <X size={26} strokeWidth={2.1} />
        </button>
      </header>

      <div
        ref={gestureSurfaceRef}
        className="viewer-gesture-surface"
        onPointerDown={beginPointer}
        onPointerMove={movePointer}
        onPointerUp={finishPointer}
        onPointerCancel={cancelPointer}
        onLostPointerCapture={event => {
          // Touch releases implicit capture before touchend commits its tap.
          if (navigationContactRef.current && (event.pointerType !== "touch" || event.buttons !== 0)) finishNavigationContact();
          else if (event.target === event.currentTarget) cancelPointer(event);
        }}
        onWheel={handleWheel}
      >
        <div ref={surfaceRef} className="viewer-image-frame">
          <div className="viewer-media-center">
            <div key={image.id} ref={mediaRef} className="viewer-media" style={mediaStyle}
              data-slideshow-motion={slideshowMotion && !firstSlide && currentMotionState !== "failed"}
              data-image-id={image.id} data-image-name={image.name} tabIndex={0}
              aria-label={`${videoCover ? "视频封面" : "图片"}：${image.name}`} aria-haspopup="menu">
              <ViewerImage
                key={`thumbnail-${image.id}`}
                className="viewer-thumbnail"
                src={viewerThumbnailUrl(image)}
                width={image.width}
                height={image.height}
                alt=""
                aria-hidden="true"
                loading="eager"
                decoding="async"
                fetchPriority="high"
                draggable={false}
                onLoad={() => setThumbnailState({
                  id: image.id,
                  loaded: true,
                  failed: false,
                })}
                onError={() => setThumbnailState({
                  id: image.id,
                  loaded: false,
                  failed: true,
                })}
              />
              {videoCover ? (
                <button type="button" className="viewer-cover-play" aria-label="播放视频" onClick={onPlayVideo}>
                  <Play size={28} fill="currentColor" strokeWidth={0} aria-hidden="true" />
                </button>
              ) : useCanvasRenderer ? (
                <canvas
                  ref={canvasRef}
                  key={fullSource}
                  className="viewer-original viewer-original-canvas"
                  role="img"
                  aria-label={image.name}
                  data-original-url={fullSource}
                />
              ) : (
                <ViewerImage
                  key={fullSource}
                  cacheOriginal
                  className="viewer-original"
                  src={fullSource}
                  width={image.width}
                  height={image.height}
                  alt={image.name}
                  loading="eager"
                  decoding="async"
                  fetchPriority="high"
                  draggable={false}
                  onLoad={(event) => {
                    const original = event.currentTarget;
                    if (image.cloud && original.naturalWidth && original.naturalHeight
                      && (original.naturalWidth !== image.width || original.naturalHeight !== image.height)) {
                      setCloudDimensions({ id: image.id, width: original.naturalWidth, height: original.naturalHeight });
                    }
                    window.clearTimeout(retryTimerRef.current);
                    const decoded = typeof original.decode === "function"
                      ? original.decode().catch(() => undefined)
                      : Promise.resolve();
                    void decoded.then(() => {
                      if (original.isConnected) markOriginalReady(image.id, currentLoadState.attempt);
                    });
                  }}
                  onError={handleOriginalError}
                />
              )}
              {useViewportBitmapRenderer && currentFullResolution.requested && (
                <ViewerImage
                  key={`native-original-${fullSource}`}
                  cacheOriginal
                  className="viewer-original viewer-native-original"
                  src={fullSource}
                  width={image.width}
                  height={image.height}
                  alt=""
                  aria-hidden="true"
                  loading="eager"
                  decoding="async"
                  fetchPriority="high"
                  draggable={false}
                  onLoad={event => markNativeOriginalReady(event.currentTarget)}
                  onError={() => setFullResolutionState({
                    id: image.id,
                    requested: true,
                    loaded: false,
                    failed: true,
                  })}
                />
              )}
              {!videoCover && image.motion && <MediaPreview image={image} autoPlay playbackRequest={slideshowRequest}
                paused={slideshowRequest > 0 && !slideshowRunning}
                onStateChange={state => setMotionState({ id: image.id, state })} />}
              <ImageCardActions image={image} selected={selectedIds?.has(image.id)} selectionDisabled={selectionDisabled} onSelect={onSelectImage ? () => onSelectImage(image) : undefined}
                onMenuChange={setMenuOpen}
                fullscreen={fullscreen} onToggleFullscreen={fullscreenAvailable ? () => void toggleFullscreen() : undefined} onAction={action => {
                if (action === "view") {
                  commitTransform(DEFAULT_TRANSFORM);
                  scrollToImage(true);
                } else onOpenImage(image, action);
              }} />
            </div>
          </div>
        </div>
        <ViewerNavigationButton direction={-1} disabled={!canPrevious} navigation={navigation} />
        <ViewerNavigationButton direction={1} disabled={!canNext} loading={waitingForNext} navigation={navigation} />
      </div>
      {slideshowRequest > 0 && <ViewerSlideshow key={slideshowRequest} viewerRef={dialogRef}
        onPlayingChange={setSlideshowPlaying}
        onPlaybackChange={setSlideshowRunning}
        mediaState={currentMotionState}
        images={images} activeIndex={activeIndex} hasMore={hasMore} onLoadMore={onLoadMoreImages}
        ready={slideshowReady}
        blocked={contactActive || dragging || menuOpen || scrollPage !== "image" || transform.scale > MIN_SCALE}
        onOpen={openSlideshowImage} />}

      {!videoCover && currentLoadState.failed && (!slideshowMotion || currentMotionState === "failed") && (
        <button type="button" className="viewer-load-error" onClick={retryOriginal}>
          <RefreshCw size={15} />
          <span>原图加载失败，点击重试</span>
        </button>
      )}
      </section>

      <section
        ref={detailsSectionRef}
        className="viewer-details-page"
        tabIndex={-1}
        aria-label="更多推荐"
        data-details-image-name={image.name}
      >
        <div className="viewer-details-inner">
          <header
            className="viewer-details-header"
            data-visible={detailsToolbarVisible}
            inert={!detailsToolbarInRange}
          >
            <button type="button" className="viewer-control viewer-details-toolbar viewer-details-return"
              onClick={() => scrollToImage(true)} aria-label="返回图片" title="返回图片">
              <ChevronUp size={19} strokeWidth={1.8} />
            </button>
          </header>

          <div className="viewer-details-content">
            <section
                ref={similarSectionRef}
                className={`viewer-similar-section${similarActive ? "" : " is-idle"}`}
                tabIndex={-1}
                aria-labelledby={similarActive ? "viewer-similar-title" : undefined}
                data-similar-active={similarActive}
              >
                {similarActive && showRecommendations && (
                  <>
                    <div className="viewer-similar-heading">
                      <div>
                        <h3 id="viewer-similar-title">更多推荐</h3>
                      </div>
                      <ScanSearch size={20} aria-hidden="true" />
                    </div>

                    {similarLoading && !similarImages.length ? (
                      <SimilarImageSkeleton metrics={similarMetrics} />
                    ) : similarError && !similarImages.length ? (
                      <div className="viewer-similar-error" role="alert">
                        <span>{similarError}</span>
                        <button type="button" onClick={() => onSearchSimilar(image)}>
                          <RefreshCw size={15} />
                          重试
                        </button>
                      </div>
                    ) : similarImages.length ? (
                      <SimilarImageGallery
                        images={similarImages}
                        total={similarTotal}
                        metrics={similarMetrics}
                        hasMore={similarHasMore}
                        loadingMore={similarLoadingMore}
                        error={similarError}
                        onLoadMore={onLoadMoreSimilar}
                        onOpen={onOpenSimilarImage ?? onOpenImage}
                        selectedIds={selectedIds}
                        onSelect={onSelectImage}
                        onSelectAll={onSelectImages}
                        onClearSelection={onClearSelection}
                        selectionDisabled={selectionDisabled}
                      />
                    ) : (
                      <div className="viewer-similar-empty">
                        <ScanSearch size={22} />
                        <span>暂时没有更多推荐</span>
                      </div>
                    )}
                  </>
                )}
            </section>
          </div>
        </div>
      </section>
    </div>
  );

  return createPortal(viewer, document.body);
}
