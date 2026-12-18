import { useCallback, useEffect, useRef, useState } from "react";
import { getGallery, getImages, getStatus, takeInitialBootstrap } from "../api";
import { captureGalleryViewportAnchor } from "../galleryViewport";
import type { GalleryRestorePosition } from "./useGalleryResume";
import { appendUniqueImages } from "../galleryImages";
import type { GalleryImage, GallerySummary, ImageFilters, ThumbnailStatus } from "../types";
import { useDebounced } from "../hooks/useDebounced";
import { errorMessage } from "./errors";
import { startVisiblePolling } from "./visiblePolling";

const PAGE_SIZE = 60;
const GALLERY_POLL_INTERVAL_MS = 10_000;

type ImagePageState = {
  filenameFallback?: boolean;
  images: GalleryImage[];
  total: number;
  offset: number;
  nextOffset: number | null;
};

type ImageNavigation = { key: string; offset: number; limit?: number; targetOffset?: number };
const containsOffset = (page: ImagePageState, offset: number) =>
  offset >= page.offset && offset < page.offset + page.images.length;

const EMPTY_IMAGE_PAGE: ImagePageState = {
  images: [],
  total: 0,
  offset: 0,
  nextOffset: null,
};

function backgroundJobsComplete(status: ThumbnailStatus): boolean {
  return status.backgroundComplete && status.textSearch.backgroundComplete;
}

// Owns bootstrap, polling and homepage pagination. Filter changes invalidate a page
// synchronously, before effects run, so old load-more callbacks cannot append to it.
export function useGalleryData(search: string, imageFilters: ImageFilters, exploreSeed: string, enabled = true,
  initialPage?: { offset: number; limit: number }, album = "", collection: "library" | "favorites" = "library", restore?: (position: GalleryRestorePosition) => void) {
  // Module preloading must not consume the pending first-scan document.
  const [bootstrap] = useState(takeInitialBootstrap);
  const [reloadToken, setReloadToken] = useState(0);
  const [summaryToken, refreshSummary] = useState(0);
  const hasInitialImages = Boolean(bootstrap && enabled && collection === "library" && !album && !initialPage && !search.trim()
    && imageFilters.kind === "all" && imageFilters.orientation === "all" && imageFilters.sort === "timeline");
  const [summary, setSummary] = useState<GallerySummary | null>(
    bootstrap?.summary ?? null,
  );
  const [status, setStatus] = useState<ThumbnailStatus | null>(
    bootstrap?.status ?? null,
  );
  const [imagePage, setImagePageState] = useState<ImagePageState>(() => (
    hasInitialImages && bootstrap
      ? {
          images: bootstrap.images.items,
          total: bootstrap.images.total,
          offset: bootstrap.images.offset,
          nextOffset: bootstrap.images.nextOffset,
        }
      : EMPTY_IMAGE_PAGE
  ));
  const imagePageRef = useRef(imagePage);
  const setImagePage = useCallback((page: ImagePageState) => {
    // Invalidate old pagination callbacks before the next render flushes effects.
    imagePageRef.current = page;
    setImagePageState(page);
  }, []);
  const [loading, setLoading] = useState(!hasInitialImages && enabled);
  const [loadingMore, setLoadingMore] = useState(false);
  const [loadingPrevious, setLoadingPrevious] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const textSearchReady = Boolean(
    collection !== "favorites" && status?.backgroundComplete
    && status.textSearch.enabled
    && status.textSearch.backgroundComplete
    && status.textSearch.ready > 0,
  );
  const textSearchMode: "filename" | "indexing" | "semantic" = collection !== "favorites" && status?.textSearch.enabled
    ? textSearchReady
      ? "semantic"
      : status.backgroundComplete && status.textSearch.backgroundComplete
        ? "filename"
        : "indexing"
    : "filename";
  const delayedSearch = useDebounced(
    search.trim(),
    collection !== "favorites" && status?.textSearch.enabled ? 500 : 250,
  );
  const debouncedSearch = search.trim() ? delayedSearch : "";
  const requestKey = `${enabled}:${collection}:${album}:${debouncedSearch}:${imageFilters.kind}:${imageFilters.orientation}:${imageFilters.sort}:${exploreSeed}`;
  const [navigation, setNavigation] = useState<ImageNavigation | null>(
    () => initialPage ? { key: requestKey, ...initialPage } : null,
  );
  const previousNavigationRef = useRef(navigation);
  const pendingPageRef = useRef<ImageNavigation | null>(null);
  const requestScopeRef = useRef({ key: requestKey, reloadToken, textSearchReady });
  if (requestScopeRef.current.key !== requestKey || requestScopeRef.current.reloadToken !== reloadToken
    || requestScopeRef.current.textSearchReady !== textSearchReady) {
    requestScopeRef.current = { key: requestKey, reloadToken, textSearchReady };
  }
  const loadedRequestScopeRef = useRef(requestScopeRef.current);
  const loadedRequestKey = useRef(requestKey);
  const requestKeyRef = useRef(requestKey);
  requestKeyRef.current = requestKey;
  const requestImages = useCallback((offset: number, signal: AbortSignal, limit = PAGE_SIZE, filenameOnly = false) => getImages({
    filenameOnly,
    collection, album, search: debouncedSearch,
    ...imageFilters, sort: debouncedSearch && imageFilters.sort === "timeline" ? "default" : imageFilters.sort,
    seed: exploreSeed, offset, limit,
  }, signal), [collection, album, debouncedSearch, exploreSeed, imageFilters]);
  const requestVersionRef = useRef(0);
  const summaryRevisionRef = useRef<string | null>(
    bootstrap?.summary.revision ?? null,
  );
  const skipInitialImagesRef = useRef(hasInitialImages);
  const loadMoreControllerRef = useRef<AbortController | null>(null);
  const loadMorePromiseRef = useRef<Promise<GalleryImage[]> | null>(null);
  const loadMoreDirectionRef = useRef(false);
  const pageControllerRef = useRef<AbortController | null>(null);

  useEffect(() => () => {
    requestVersionRef.current += 1;
    loadMoreControllerRef.current?.abort();
    pageControllerRef.current?.abort();
  }, []);

  useEffect(() => {
    if (summaryToken === 0 && bootstrap) return;
    const controller = new AbortController();
    getGallery(controller.signal)
      .then((next) => {
        if (controller.signal.aborted) return;
        summaryRevisionRef.current = next.revision;
        setSummary(next);
      })
      .catch((reason: unknown) => {
        if (!controller.signal.aborted) {
          setError(errorMessage(reason, "无法读取图库"));
        }
      });
    return () => controller.abort();
  }, [summaryToken]);

  useEffect(() => startVisiblePolling(async signal => {
    const next = await getGallery(signal);
    if (signal.aborted) return GALLERY_POLL_INTERVAL_MS;
    const previousRevision = summaryRevisionRef.current;
    if (previousRevision !== next.revision) {
      summaryRevisionRef.current = next.revision;
      setSummary(next);
      if (previousRevision) setReloadToken((value) => value + 1);
    }
    return GALLERY_POLL_INTERVAL_MS;
  }, GALLERY_POLL_INTERVAL_MS), []);

  useEffect(() => {
    const initialDelay = bootstrap
      ? (backgroundJobsComplete(bootstrap.status) ? 10_000 : 1_500)
      : 0;
    return startVisiblePolling(async signal => {
      const next = await getStatus(signal);
      if (!signal.aborted) setStatus(next);
      return backgroundJobsComplete(next) ? 10_000 : 1_500;
    }, initialDelay);
  }, []);

  useEffect(() => {
    const navigating = navigation !== previousNavigationRef.current;
    previousNavigationRef.current = navigation;
    if (skipInitialImagesRef.current) {
      skipInitialImagesRef.current = false;
      return;
    }
    const requestVersion = ++requestVersionRef.current;
    loadMoreControllerRef.current?.abort();
    loadMoreControllerRef.current = null;
    loadMorePromiseRef.current = null;
    setLoadingMore(false);
    setLoadingPrevious(false);
    setError(null);
    const keepingPage = enabled && loadedRequestKey.current === requestKey;
    loadedRequestKey.current = requestKey;
    if (!keepingPage) setImagePage(EMPTY_IMAGE_PAGE);
    if (!enabled) {
      setLoading(false);
      return;
    }
    const target = navigation?.key === requestKey ? navigation : null;
    if (navigating && keepingPage && loadedRequestScopeRef.current === requestScopeRef.current && target?.targetOffset !== undefined
      && containsOffset(imagePageRef.current, target.targetOffset)) {
      pendingPageRef.current = null;
      setLoading(false);
      return;
    }
    const request: ImageNavigation = target ? { ...target } : { key: requestKey, offset: 0, limit: PAGE_SIZE };
    const current = imagePageRef.current;
    const refreshing = keepingPage && !navigating && current.images.length > 0
      && loadedRequestScopeRef.current.reloadToken !== reloadToken;
    const gallery = refreshing && window.scrollY > 1 ? document.querySelector<HTMLElement>(".content .justified-gallery") : null;
    const anchor = gallery && restore ? captureGalleryViewportAnchor(gallery, true) : null;
    const row = anchor ? current.images.findIndex(image => image.id === anchor.imageId) : -1;
    const absolute = current.offset + row;
    if (anchor && row >= 0) {
      request.offset = Math.max(0, absolute - PAGE_SIZE);
      request.limit = PAGE_SIZE * 2;
    }
    const scope = requestScopeRef.current;
    const controller = new AbortController();
    pageControllerRef.current = controller;
    pendingPageRef.current = request;
    setLoading(true);
    requestImages(request.offset, controller.signal, request.limit ?? PAGE_SIZE)
      .then(page => {
        if (!controller.signal.aborted && !page.items.length && page.total > 0 && page.offset > 0) {
          return requestImages(Math.max(0, page.total - PAGE_SIZE), controller.signal);
        }
        return page;
      })
      .then((page) => {
        if (controller.signal.aborted || requestVersion !== requestVersionRef.current || scope !== requestScopeRef.current) return;
        const nextPage = {
          images: page.items,
          filenameFallback: page.filenameFallback,
          total: page.total,
          offset: page.offset,
          nextOffset: page.nextOffset,
        };
        loadedRequestScopeRef.current = scope;
        if (anchor && row >= 0 && page.items.length) restore?.({ anchor, offset: absolute });
        setImagePage(nextPage);
        setLoading(false);
      })
      .catch((reason: unknown) => {
        if (!controller.signal.aborted && requestVersion === requestVersionRef.current && scope === requestScopeRef.current) {
          setError(errorMessage(reason, "无法读取图片"));
        }
      })
      .finally(() => {
        if (pageControllerRef.current === controller) pageControllerRef.current = null;
        if (pendingPageRef.current === request) pendingPageRef.current = null;
        if (!controller.signal.aborted && requestVersion === requestVersionRef.current && scope === requestScopeRef.current) {
          setLoading(false);
        }
      });
    return () => {
      controller.abort();
      if (pageControllerRef.current === controller) pageControllerRef.current = null;
      if (pendingPageRef.current === request) pendingPageRef.current = null;
      const loadMoreController = loadMoreControllerRef.current;
      loadMoreControllerRef.current = null;
      loadMorePromiseRef.current = null;
      loadMoreController?.abort();
    };
  }, [enabled, requestImages, reloadToken, textSearchReady, setImagePage, navigation, restore]);

  const loadAdjacent = useCallback(function loadAdjacent(previous: boolean): Promise<GalleryImage[]> {
    if (requestKeyRef.current !== requestKey) return Promise.resolve([]);
    const current = imagePageRef.current;
    if (previous && current.offset === 0) return Promise.resolve([]);
    const offset = previous ? Math.max(0, current.offset - PAGE_SIZE) : current.nextOffset;
    if (!enabled || loading || offset === null) return Promise.resolve([]);
    const pending = loadMorePromiseRef.current;
    if (pending) {
      if (loadMoreDirectionRef.current === previous) return pending;
      const version = requestVersionRef.current;
      // Viewer navigation must receive the following page, never a pending prepend.
      return pending.then(() => version === requestVersionRef.current ? loadAdjacent(previous) : []);
    }

    const controller = new AbortController();
    const requestVersion = requestVersionRef.current;
    loadMoreControllerRef.current = controller;
    loadMoreDirectionRef.current = previous;
    if (previous) setLoadingPrevious(true);
    else setLoadingMore(true);

    const promise = (async () => {
      try {
        const page = await requestImages(offset, controller.signal, previous ? current.offset - offset : PAGE_SIZE, current.filenameFallback);
        if (controller.signal.aborted || requestVersion !== requestVersionRef.current) return [];
        if (page.filenameFallback && !current.filenameFallback) throw new Error("语义搜索暂时不可用，请重试");
        const images = previous ? appendUniqueImages(page.items, current.images) : appendUniqueImages(current.images, page.items);
        setImagePage({ images, filenameFallback: current.filenameFallback, total: page.total, offset: previous ? page.offset : current.offset,
          nextOffset: previous ? current.nextOffset : page.nextOffset });
        return previous ? images.slice(0, images.length - current.images.length) : images.slice(current.images.length);
      } catch (reason) {
        if (!controller.signal.aborted && requestVersion === requestVersionRef.current) {
          setError(errorMessage(reason, "无法继续加载图片"));
        }
        return [];
      } finally {
        if (loadMoreControllerRef.current === controller) {
          loadMoreControllerRef.current = null;
          loadMorePromiseRef.current = null;
          if (requestVersion === requestVersionRef.current) {
            setLoadingMore(false);
            setLoadingPrevious(false);
          }
        }
      }
    })();
    loadMorePromiseRef.current = promise;
    return promise;
  }, [enabled, requestImages, requestKey, loading, setImagePage]);
  const loadMoreLibrary = useCallback(() => loadAdjacent(false), [loadAdjacent]);
  const loadPreviousLibrary = useCallback(() => loadAdjacent(true), [loadAdjacent]);
  const jumpToOffset = useCallback((offset: number) => {
    if (!enabled || requestKeyRef.current !== requestKey || !Number.isSafeInteger(offset) || offset < 0) return;
    const current = imagePageRef.current;
    const inCurrentPage = loadedRequestKey.current === requestKey && loadedRequestScopeRef.current === requestScopeRef.current
      && containsOffset(current, offset);
    const pending = pendingPageRef.current;
    if (inCurrentPage && !pending) return;
    // Nearby targets can use the request already in flight, without restarting it.
    if (!inCurrentPage && pending?.key === requestKey && offset >= pending.offset
      && offset < pending.offset + (pending.limit ?? PAGE_SIZE)) return;
    requestVersionRef.current += 1;
    skipInitialImagesRef.current = false;
    pageControllerRef.current?.abort();
    loadMoreControllerRef.current?.abort();
    loadMoreControllerRef.current = null;
    loadMorePromiseRef.current = null;
    setLoading(!inCurrentPage);
    setLoadingMore(false);
    setLoadingPrevious(false);
    setError(null);
    // Include the surrounding rows so landing does not immediately trigger a
    // prepend and reflow the newly displayed date group.
    const next: ImageNavigation = { key: requestKey, offset: Math.max(0, offset - PAGE_SIZE),
      limit: PAGE_SIZE * 2, targetOffset: offset };
    pendingPageRef.current = inCurrentPage ? null : next;
    setNavigation(next);
  }, [enabled, requestKey]);
  const reloadGallery = useCallback(() => {
    refreshSummary(value => value + 1);
    setReloadToken(value => value + 1);
  }, []);
  const resetLibrary = useCallback(() => {
    requestVersionRef.current += 1;
    skipInitialImagesRef.current = false;
    loadMoreControllerRef.current?.abort();
    pageControllerRef.current?.abort();
    pendingPageRef.current = null;
    loadMoreControllerRef.current = null;
    loadMorePromiseRef.current = null;
    setImagePage(EMPTY_IMAGE_PAGE);
    setLoading(true);
    setLoadingMore(false);
    setLoadingPrevious(false);
    setError(null);
    setNavigation(null);
    reloadGallery();
  }, [setImagePage, reloadGallery]);

  return { summary, status, imagePage, loading, loadingMore, loadingPrevious, error, setError,
    debouncedSearch, textSearchReady, textSearchMode, loadMoreLibrary, loadPreviousLibrary, jumpToOffset,
    reloadToken, reloadGallery, resetLibrary };
}
