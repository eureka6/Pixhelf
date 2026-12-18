import { Albums, type AlbumsHandle } from "./Albums";
import { Sidebar } from "./Sidebar";
import { TrashView } from "./TrashView";
import { useSidebarNavigation } from "./useSidebarNavigation";
import { currentLocation, type GalleryLocation } from "./galleryHistory";
import { ChevronLeft } from "./icons";
import { useGalleryData } from "./app/useGalleryData";
import { useGalleryFileDrop } from "./app/useGalleryFileDrop";
import { useUploadQueue } from "./app/useUploadQueue";
import { readGalleryResume, useRememberGalleryPosition, type GalleryRestorePosition } from "./app/useGalleryResume";
import { useGalleryTimeline } from "./app/useGalleryTimeline";
import { PhotoTimeline } from "./PhotoTimeline";
import { updateTimelinePosition } from "./timelinePosition";
import type { TimelineNavigation } from "./galleryTimeline";
import { useViewerSimilarSearch } from "./app/useViewerSimilarSearch";
import { useViewerReturn } from "./app/useViewerReturn";
import { errorMessage } from "./app/errors";
import { useVisualViewport } from "./hooks/useVisualViewport";
import { galleryLookahead } from "./networkPolicy";
import { UploadDialog } from "./UploadDialog";
import { SettingsDialog } from "./SettingsDialog";
import {
  ImageIcon,
  LoaderCircle,
  RefreshCw,
  Upload,
} from "./icons";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { formatCount } from "./format";
import { HomeHeader } from "./HomeHeader";
import { BackgroundTasks } from "./BackgroundTasks";
import { useAutoHideTopbar } from "./useAutoHideTopbar";
import { DEFAULT_IMAGE_FILTERS, imageFilterLabels } from "./GalleryFilters";
import { contentCategory } from "./contentCategories";
import { authentication } from "./auth";
import {
  captureViewerAnchor,
  captureGalleryViewportAnchor,
  imageCardById,
} from "./galleryViewport";
import { ImageViewer } from "./ImageViewer";
import { PhotoInformationDialog } from "./PhotoInformationDialog";
import { ImageSearchSummary } from "./ImageSearch";
import { useImageSimilarity } from "./useImageSimilarity";
import type { ImageSimilarityPage, ImageSearchSource } from "./useImageSimilarity";
import { appendUniqueImages } from "./galleryImages";
import { GallerySkeleton } from "./JustifiedGallery";
import { SelectableGallery, type SelectableGalleryHandle } from "./SelectableGallery";
import { MANAGEMENT_CHANGED, useManagement } from "./management";
import { ensureSelectionHistory, handleSelectionHistory, withoutSelectionHistory, writeHistoryState } from "./selectionHistory";
import { useSelectionDismiss } from "./useSelectionDismiss";
import {
  getContentCategories,
  getSimilarImages,
  searchByUploadedImage,
} from "./api";
import type {
  ContentCategory,
  GalleryImage,
  ImageCardAction,
  ImageFilters,
  TimelineDay,
} from "./types";
import {
  prepareViewerImages,
  releaseViewerAssets,
  VIEWER_PAGE_PREFETCH_DISTANCE,
} from "./viewerAssets";
import { useViewerAssetLifecycle } from "./useViewerAssetLifecycle";
import { stopMediaPreview } from "./MediaPreview";
import { galleryHistoryState, readViewerHistoryEntry, viewerHistoryState, type SimilarImagePageState, type ViewerBranch, type ViewerHistoryEntry } from "./viewerHistory";
import { useVideoPanelHistory } from "./app/useVideoPanelHistory";

import { createGalleryHistoryKey, galleryHistoryUrl, readGalleryHistory, restoreImageSearchSource, storeImageSearchSource, withGalleryHistory, type GalleryHistoryEntry } from "./galleryHistory";

const SIMILAR_PAGE_SIZE = 30;

function createExploreSeed(): string {
  const values = new Uint32Array(4);
  window.crypto.getRandomValues(values);
  return Array.from(values, (value) => value.toString(16).padStart(8, "0")).join("");
}

function App() {
  const manager = useManagement();
  useVisualViewport();
  const [initialHistory] = useState(() => readGalleryHistory(window.history.state));
  const [galleryLocation, setGalleryLocation] = useState<GalleryLocation>(initialHistory?.location ?? currentLocation());
  const [savedPosition] = useState(() => {
    const resume = galleryLocation.section === "library" ? readGalleryResume() : null;
    // The library keeps a more recent scroll/filter snapshot than a past viewer entry.
    if (!initialHistory?.source && resume) return resume;
    return initialHistory ? {
      search: initialHistory.search, filters: initialHistory.filters, seed: initialHistory.seed,
      anchor: initialHistory.position?.anchor ?? null, offset: initialHistory.position?.offset ?? 0,
    } : resume;
  });
  const galleryHistoryRef = useRef<GalleryHistoryEntry>(initialHistory ?? {
    version: 1, key: createGalleryHistoryKey(), source: null, location: galleryLocation,
    search: savedPosition?.search ?? "", filters: savedPosition?.filters ?? DEFAULT_IMAGE_FILTERS,
    seed: savedPosition?.seed ?? "", position: null, results: null,
  });
  const historyRestoreRef = useRef<GalleryHistoryEntry | null>(null);
  const searchNavigationRef = useRef(0);
  const [restorePosition, setRestorePosition] = useState<GalleryRestorePosition | null>(() => savedPosition?.anchor
    ? { anchor: savedPosition.anchor, offset: savedPosition.offset } : null);
  const positionRestored = useCallback(() => setRestorePosition(null), []);
  const [querySource, setQuerySource] = useState<ImageSearchSource | null>(() => initialHistory ? restoreImageSearchSource(initialHistory) : null);
  const [queryRestore, setQueryRestore] = useState<ImageSimilarityPage | null>(initialHistory?.results ?? null);
  const browsingImageSearch = Boolean(querySource);
  const viewingAlbums = !browsingImageSearch && galleryLocation.section === "albums" && !galleryLocation.path;
  const viewingFavorites = !browsingImageSearch && galleryLocation.section === "favorites";
  const viewingTrash = !browsingImageSearch && galleryLocation.section === "trash";
  const privateSection = authentication.guest && (viewingFavorites || viewingTrash);
  const albumPath = galleryLocation.section === "albums" ? galleryLocation.path : "";
  const [search, setSearch] = useState(savedPosition?.search ?? "");
  const [searchOpen, setSearchOpen] = useState(false);
  const [imageFilters, setImageFilters] = useState<ImageFilters>(savedPosition?.filters ?? DEFAULT_IMAGE_FILTERS);
  const [exploreSeed, setExploreSeed] = useState(savedPosition?.seed ?? "");
  const { summary, status, imagePage, loading, loadingMore, loadingPrevious, error, setError,
    debouncedSearch, textSearchReady, textSearchMode, loadMoreLibrary, loadPreviousLibrary, jumpToOffset,
    reloadToken, reloadGallery, resetLibrary,
  } = useGalleryData(search, imageFilters, exploreSeed, !browsingImageSearch && !viewingAlbums && !viewingTrash && !privateSection,
    savedPosition?.anchor ? { offset: Math.max(0, savedPosition.offset - 60), limit: 120 } : undefined, albumPath, viewingFavorites ? "favorites" : "library", setRestorePosition);
  const favoriteAlbums = useMemo(() => summary?.albums.filter(album => manager.favoriteAlbums.has(album.path)) ?? [], [summary?.albums, manager.favoriteAlbums]);
  const timelineEnabled = !browsingImageSearch && !viewingAlbums && !viewingFavorites && !viewingTrash && !search.trim() && imageFilters.sort === "timeline";
  const { timeline, error: timelineError, retry: retryTimeline } = useGalleryTimeline(timelineEnabled, imageFilters, summary?.revision, albumPath);
  const [activeTimelineDate, setActiveTimelineDate] = useState("");
  const [timelineNavigation, setTimelineNavigation] = useState<TimelineNavigation | null>(null);
  const timelineNavigationToken = useRef(0);
  const [categories, setCategories] = useState<ContentCategory[]>([]);
  const [categoriesHint, setCategoriesHint] = useState("正在读取分类…");
  const categoriesController = useRef<AbortController | undefined>(undefined);
  useEffect(() => {
    const controller = new AbortController();
    categoriesController.current = controller;
    void getContentCategories(controller.signal).then(value => {
      if (!controller.signal.aborted) { setCategories(value); setCategoriesHint(""); }
    }).catch(() => {
      if (!controller.signal.aborted) setCategoriesHint("分类暂时无法读取，请刷新重试。");
    });
    return () => controller.abort();
  }, []);
  const [menuOpen, setMenuOpen] = useState(false);
  const [uploadOpen, setUploadOpen] = useState(false);
  const uploadQueue = useUploadQueue();
  const { reset: resetUploads, addDrop: addUploadDrop } = uploadQueue;
  const uploadDestination = albumPath.startsWith("@openlist/") ? "" : albumPath;
  const openUpload = () => { resetUploads(uploadDestination); setUploadOpen(true); };
  const closeUpload = () => {
    if (!uploadQueue.started) resetUploads(uploadDestination);
    setUploadOpen(false);
  };
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [infoImage, setInfoImage] = useState<GalleryImage | null>(null);
  const imageSimilarity = useImageSimilarity(querySource, browsingImageSearch, queryRestore);
  const [selectionToolbar, setSelectionToolbar] = useState<HTMLDivElement | null>(null);
  const [selectedIds, setSelectedIds] = useState<ReadonlySet<string>>(new Set());
  const galleryLayoutRef = useRef<SelectableGalleryHandle>(null);
  const favoriteAlbumsRef = useRef<AlbumsHandle>(null);
  const imageSelectionChanged = useCallback((ids: ReadonlySet<string>) => {
    setSelectedIds(ids);
    if (ids.size) favoriteAlbumsRef.current?.clearSelection();
  }, []);
  const albumSelectionChanged = useCallback((ids: ReadonlySet<string>) => {
    if (ids.size) galleryLayoutRef.current?.clearSelection();
  }, []);
  const [viewerImageId, setViewerImageId] = useState<string | null>(null);
  const openDroppedUpload = useCallback((transfer: DataTransfer) => {
    if (!resetUploads(uploadDestination)) return;
    setMenuOpen(false);
    setUploadOpen(true);
    void addUploadDrop(transfer);
  }, [resetUploads, addUploadDrop, uploadDestination]);
  const uploadDragging = useGalleryFileDrop(!authentication.guest && !uploadOpen && !searchOpen
    && !settingsOpen && !infoImage && !viewerImageId && !manager.busy && !uploadQueue.pending, openDroppedUpload);
  const [slideshowRequest, setSlideshowRequest] = useState(0);
  const [viewerDiscoveredImages, setViewerDiscoveredImages] = useState<GalleryImage[]>([]);
  const [viewerBranch, setViewerBranch] = useState<ViewerBranch | null>(null);
  const viewerBranchRef = useRef<ViewerBranch | null>(null);
  const [viewerLoadingMore, setViewerLoadingMore] = useState(false);
  const viewerLoadJobRef = useRef<{ images: GalleryImage[]; controller: AbortController; promise: Promise<GalleryImage[]> } | null>(null);
  const updateViewerBranch = useCallback((branch: ViewerBranch | null) => {
    viewerBranchRef.current = branch;
    setViewerBranch(branch);
  }, []);
  const { similarPage, similarLoading, similarLoadingMore, similarError,
    resetSimilarSearch, restoreSimilarSearch, searchSimilar, searchVideoFrame, loadMoreSimilar,
  } = useViewerSimilarSearch(Boolean(
    status?.backgroundComplete && (!status.textSearch.enabled || status.textSearch.backgroundComplete),
  ), summary?.revision);
  const { viewerReturnRequest, viewerAnchorRef, beginViewerReturn, cancelViewerReturn } = useViewerReturn(viewerImageId);
  const navigation = useSidebarNavigation(Boolean(searchOpen || menuOpen || uploadOpen || viewerImageId
    || viewerReturnRequest || settingsOpen || infoImage));
  const topbar = useAutoHideTopbar(Boolean(searchOpen || menuOpen || uploadOpen || viewerImageId
    || viewerReturnRequest || settingsOpen || infoImage || navigation.open || navigation.mobileMounted
    || uploadQueue.pending), querySource);
  const filterLabels = imageFilterLabels(imageFilters, textSearchReady ? search : "", categories);
  const viewerImageIdRef = useRef<string | null>(null);
  const [videoPlayerOpen, setVideoPlayerOpen] = useState(false);
  const videoPlayerEntryRef = useRef<ViewerHistoryEntry | null>(null);
  const slideshowAfterPlayerRef = useRef(false);
  const { videoPanel, changeVideoPanel, closeVideoPanel, restoreVideoPanel } = useVideoPanelHistory(viewerImageIdRef);
  const viewerHistoryActiveRef = useRef(false);
  const viewerHistoryClosingRef = useRef(false);
  const { images, total, nextOffset } = browsingImageSearch ? imageSimilarity : imagePage;
  const pageLoadingMore = browsingImageSearch ? imageSimilarity.loadingMore : loadingMore;
  const pageLoading = browsingImageSearch ? imageSimilarity.loading : loading;
  const pageError = browsingImageSearch ? imageSimilarity.error : error;
  const visibleImages = useMemo(() => browsingImageSearch && search.trim()
    ? images.filter(image => image.name.toLocaleLowerCase().includes(search.trim().toLocaleLowerCase())) : images,
  [browsingImageSearch, images, search]);
  const selectionActive = selectedIds.size > 0;
  const clearSelection = useCallback(() => {
    galleryLayoutRef.current?.clearSelection();
    setSelectedIds(new Set());
  }, []);
  const navigateTimeline = useCallback((day: TimelineDay, offset = day.offset) => {
    if (!timelineEnabled || manager.busy) return;
    setRestorePosition(null);
    if (selectionActive) clearSelection();
    topbar.reveal();
    setActiveTimelineDate(day.date);
    updateTimelinePosition({ date: day.date, offset });
    setTimelineNavigation({ date: day.date, offset, token: ++timelineNavigationToken.current });
    jumpToOffset(offset);
  }, [timelineEnabled, manager.busy, selectionActive, clearSelection, topbar.reveal, jumpToOffset]);
  useRememberGalleryPosition({ images: imagePage.images, offset: imagePage.offset, search, filters: imageFilters, seed: exploreSeed,
    enabled: galleryLocation.section === "library" && !browsingImageSearch && !loading && !loadingPrevious && !viewerImageId && !viewerReturnRequest
      && !restorePosition && !manager.busy && search.trim() === debouncedSearch });
  const selectionStateRef = useRef({ active: selectionActive, clear: clearSelection });
  selectionStateRef.current = { active: selectionActive, clear: clearSelection };
  useSelectionDismiss(selectionActive, manager.busy, Boolean(viewerImageId), clearSelection);
  useEffect(() => {
    const changed = (event: Event) => {
      const action = (event as CustomEvent<string>).detail;
      if (action === "purge") return;
      if (action !== "favorite" && action !== "upload") {
        setViewerImageId(null);
        setViewerDiscoveredImages([]);
        updateViewerBranch(null);
        viewerLoadJobRef.current?.controller.abort();
        if (browsingImageSearch) imageSimilarity.retry();
      }
      if (action !== "favorite" || viewingFavorites) reloadGallery();
    };
    window.addEventListener(MANAGEMENT_CHANGED, changed);
    return () => window.removeEventListener(MANAGEMENT_CHANGED, changed);
  }, [browsingImageSearch, viewingFavorites, imageSimilarity.retry, reloadGallery]);
  const viewerImages = useMemo(
    () => viewerBranch?.images ?? appendUniqueImages(visibleImages, viewerDiscoveredImages),
    [visibleImages, viewerDiscoveredImages, viewerBranch],
  );

  const firstFilterRender = useRef(true);
  useLayoutEffect(() => {
    if (firstFilterRender.current) {
      firstFilterRender.current = false;
      if (savedPosition?.anchor) return;
    }
    const restoring = historyRestoreRef.current;
    if (restoring) {
      // The debounced library query must catch up before restoring its page and anchor.
      if (!restoring.source && search.trim() !== debouncedSearch) return;
      historyRestoreRef.current = null;
      setRestorePosition(restoring.position);
      if (!restoring.source && restoring.position) jumpToOffset(restoring.position.offset);
      if (!restoring.position) window.scrollTo({ top: 0, left: 0, behavior: "instant" });
      return;
    }
    window.scrollTo({ top: 0, left: 0, behavior: "auto" });
    setTimelineNavigation(null);
    setRestorePosition(null);
  }, [querySource, debouncedSearch, exploreSeed, imageFilters]);

  useLayoutEffect(() => {
    viewerImageIdRef.current = viewerImageId;
  }, [viewerImageId]);

  useEffect(() => () => {
    releaseViewerAssets();
    viewerLoadJobRef.current?.controller.abort();
  }, []);

  const loadMore = browsingImageSearch ? imageSimilarity.loadMore : loadMoreLibrary;

  const resetHome = useCallback(() => {
    navigation.closeTransient();
    clearSelection();
    setRestorePosition(null);
    resetLibrary();
    setQuerySource(null);
    setQueryRestore(null);
    setSearch("");
    setSearchOpen(false);
    setExploreSeed("");
    setImageFilters(DEFAULT_IMAGE_FILTERS);
    setMenuOpen(false);
    setInfoImage(null);
    setSlideshowRequest(0);
    setVideoPlayerOpen(false);
    videoPlayerEntryRef.current = null;
    slideshowAfterPlayerRef.current = false;
    viewerImageIdRef.current = null;
    setViewerImageId(null);
    setViewerDiscoveredImages([]);
    updateViewerBranch(null);
    viewerLoadJobRef.current?.controller.abort();
    cancelViewerReturn();
    resetSimilarSearch();
  }, [resetSimilarSearch, clearSelection, cancelViewerReturn, resetLibrary, navigation.closeTransient]);

  const saveCurrentGalleryHistory = useCallback(() => {
    const gallery = document.querySelector<HTMLElement>(".content .justified-gallery");
    const anchor = gallery && window.scrollY > 1 ? captureGalleryViewportAnchor(gallery, true) : null;
    const index = anchor ? visibleImages.findIndex(image => image.id === anchor.imageId) : -1;
    const entry: GalleryHistoryEntry = { ...galleryHistoryRef.current, location: galleryLocation, scrollY: window.scrollY, search, filters: imageFilters, seed: exploreSeed,
      position: anchor && index >= 0 ? { anchor, offset: (querySource ? 0 : imagePage.offset) + index } : null,
      results: querySource && !imageSimilarity.loading && !imageSimilarity.error
        ? { images: imageSimilarity.images, total: imageSimilarity.total, nextOffset: imageSimilarity.nextOffset } : null };
    galleryHistoryRef.current = entry;
    let state = withGalleryHistory(entry);
    const viewer = readViewerHistoryEntry(state);
    if (viewer) {
      const viewerRoot = document.querySelector<HTMLElement>(".image-viewer");
      const card = viewerRoot && viewerRoot.scrollTop > 2
        ? Array.from(viewerRoot.querySelectorAll<HTMLElement>(".viewer-similar-card")).find(card => {
          const bounds = card.getBoundingClientRect();
          return bounds.bottom > 64 && bounds.top < window.innerHeight;
        }) : null;
      const returnAnchor = card && viewerRoot ? { ...captureViewerAnchor(card, undefined, viewerRoot), imageId: card.dataset.imageId! } : null;
      state = withGalleryHistory(entry, viewerHistoryState({ ...viewer,
        similarPage: similarPage.source?.id === viewer.image.id ? similarPage : viewer.similarPage, returnAnchor }));
    }
    writeHistoryState(state, window.location.href, true);
  }, [galleryLocation, search, imageFilters, exploreSeed, querySource, imagePage.offset, visibleImages, imageSimilarity, similarPage]);

  useEffect(() => {
    if (pageLoading || loadingPrevious || viewerReturnRequest || restorePosition) return;
    let timer = 0;
    const remember = () => { clearTimeout(timer); saveCurrentGalleryHistory(); };
    const scroll = () => { clearTimeout(timer); timer = window.setTimeout(remember, 120); };
    remember();
    window.addEventListener("scroll", scroll, { passive: true });
    window.addEventListener("pagehide", remember);
    return () => { clearTimeout(timer); window.removeEventListener("scroll", scroll); window.removeEventListener("pagehide", remember); };
  }, [saveCurrentGalleryHistory, pageLoading, loadingPrevious, viewerReturnRequest, restorePosition]);

  const openImageSearch = useCallback((source: ImageSearchSource) => {
    const navigation = ++searchNavigationRef.current;
    void storeImageSearchSource(source).then(storedSource => {
      if (navigation !== searchNavigationRef.current) return;
      saveCurrentGalleryHistory();
      const entry: GalleryHistoryEntry = { version: 1, key: createGalleryHistoryKey(), source: storedSource,
        search: "", filters: DEFAULT_IMAGE_FILTERS, seed: "", position: null, results: null };
      writeHistoryState(withGalleryHistory(entry, withoutSelectionHistory(galleryHistoryState())), galleryHistoryUrl(entry));
      galleryHistoryRef.current = entry;
      viewerHistoryActiveRef.current = false;
      viewerHistoryClosingRef.current = false;
      historyRestoreRef.current = null;
      resetHome();
      setQuerySource(restoreImageSearchSource(entry));
    }).catch(reason => {
      if (navigation === searchNavigationRef.current) setError(errorMessage(reason, "无法打开图片搜索，请重试"));
    });
  }, [resetHome, saveCurrentGalleryHistory]);
  const openSimilarSearch = useCallback((image: GalleryImage) => {
    openImageSearch({ kind: "gallery", imageId: image.id, image });
  }, [openImageSearch]);

  const sentinelRef = useRef<HTMLDivElement>(null);
  const previousSentinelRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const sentinel = previousSentinelRef.current;
    if (!sentinel || browsingImageSearch || imagePage.offset === 0 || loading || loadingMore || loadingPrevious || error || viewerImageId) return;
    const lookahead = galleryLookahead(window.innerHeight).page;
    let active = true;
    const gallery = sentinel.parentElement?.querySelector<HTMLElement>(".justified-gallery");
    const observer = new IntersectionObserver(([entry]) => {
      // The notification can predate a prepend's anchor correction or a jump.
      // Check the live boundary, just as forward pagination does.
      if (active && entry?.isIntersecting && gallery && Number(gallery.dataset.layoutWidth) > 0
        && gallery.getBoundingClientRect().height > 0 && sentinel.getBoundingClientRect().bottom >= -lookahead
        && sentinel.getBoundingClientRect().top <= window.innerHeight) void loadPreviousLibrary();
    }, { rootMargin: `${lookahead}px 0px 0px` });
    observer.observe(sentinel);
    return () => { active = false; observer.disconnect(); };
  }, [browsingImageSearch, imagePage.offset, loading, loadingMore, loadingPrevious, error, viewerImageId, loadPreviousLibrary]);
  useEffect(() => {
    const sentinel = sentinelRef.current;
    if (!sentinel || nextOffset === null || pageLoading || pageLoadingMore || loadingPrevious || pageError || viewerImageId) return;
    const lookahead = galleryLookahead(window.innerHeight).page;
    let active = true;
    const gallery = sentinel.parentElement?.querySelector<HTMLElement>(".justified-gallery");
    const ready = () => !gallery || (Number(gallery.dataset.layoutWidth) > 0 && gallery.getBoundingClientRect().height > 0);
    const observer = new IntersectionObserver(
      ([entry]) => {
        // A queued notification may describe the position before a scroll or resize.
        if (active && entry.isIntersecting && ready()
          && sentinel.getBoundingClientRect().top <= window.innerHeight + lookahead) void loadMore();
      },
      { rootMargin: `${lookahead}px 0px` },
    );
    // Do not treat the gallery's unmeasured, zero-height first frame as an empty page.
    const layout = new ResizeObserver(() => {
      if (!ready()) return;
      layout.disconnect();
      observer.observe(sentinel);
    });
    if (ready()) observer.observe(sentinel);
    else layout.observe(gallery!);
    return () => { active = false; layout.disconnect(); observer.disconnect(); };
  }, [loadMore, nextOffset, pageLoading, pageLoadingMore, loadingPrevious, pageError, viewerImageId]);

  const viewerIndex = viewerImageId
    ? viewerBranch?.index ?? viewerImages.findIndex((image) => image.id === viewerImageId)
    : -1;
  const galleryViewerIndex = viewerImageId
    ? images.findIndex((image) => image.id === viewerImageId)
    : -1;
  const viewerImage = viewerIndex >= 0 ? viewerImages[viewerIndex] : null;
  useViewerAssetLifecycle(viewerImages, viewerIndex);
  const similarActive = Boolean(
    viewerImage && similarPage.source?.id === viewerImage.id,
  );
  const viewerCanLoadMore = Boolean(viewerImage && (viewerBranch ? viewerBranch.nextOffset !== null : nextOffset !== null));

  const recordViewerHistory = useCallback((snapshot: GalleryImage, branch: ViewerBranch | null, replace = false,
    similarPage: SimilarImagePageState | null = null, returnAnchor: ViewerHistoryEntry["returnAnchor"] = null,
    keepVideoPlayerOpen = false) => {
    const current = readViewerHistoryEntry(window.history.state);
    const sameImage = replace && current?.image.id === snapshot.id;
    const entry: ViewerHistoryEntry = { version: 3, image: snapshot, branch,
      depth: branch ? branch.parent.depth + 1 : 1,
      session: current?.session ?? `${Date.now()}-${Math.random()}`, similarPage, returnAnchor,
      detached: replace ? current?.detached : undefined,
      videoPlayerOpen: keepVideoPlayerOpen || (sameImage ? current.videoPlayerOpen : undefined),
      videoPanel: sameImage ? current.videoPanel : undefined };
    try {
      writeHistoryState(viewerHistoryState(entry), window.location.href, Boolean(replace && current));
      viewerHistoryActiveRef.current = true;
      viewerHistoryClosingRef.current = false;
      if (entry.videoPlayerOpen) videoPlayerEntryRef.current = entry;
    } catch {
      viewerHistoryActiveRef.current = false;
    }
    return entry;
  }, []);

  const loadMoreViewer = useCallback((): Promise<GalleryImage[]> => {
    const branch = viewerBranchRef.current;
    if (!branch) return loadMore();
    if (branch.nextOffset === null) return Promise.resolve([]);
    const pending = viewerLoadJobRef.current;
    if (pending?.images === branch.images) return pending.promise;
    pending?.controller.abort();
    const controller = new AbortController();
    setViewerLoadingMore(true);
    const options = { offset: branch.nextOffset, limit: SIMILAR_PAGE_SIZE, exclude: branch.source.id, mode: branch.mode };
    const job = { images: branch.images, controller, promise: Promise.resolve([] as GalleryImage[]) };
    job.promise = (async () => {
      try {
        const page = await (branch.frame ? searchByUploadedImage(branch.frame.file, options, controller.signal)
          : getSimilarImages(branch.source.id, options, controller.signal));
        const current = viewerBranchRef.current;
        if (controller.signal.aborted || current?.images !== branch.images) return [];
        const next = { ...current, images: appendUniqueImages(current.images, page.items), total: page.total, nextOffset: page.nextOffset };
        updateViewerBranch(next);
        const entry = readViewerHistoryEntry(window.history.state);
        recordViewerHistory(next.images[next.index]!, next, true, entry?.similarPage, entry?.returnAnchor);
        return next.images.slice(current.images.length);
      } catch (reason) {
        if (!controller.signal.aborted) setError(errorMessage(reason, "无法继续加载相似图片"));
        return [];
      } finally {
        if (viewerLoadJobRef.current === job) {
          viewerLoadJobRef.current = null;
          setViewerLoadingMore(false);
        }
      }
    })();
    viewerLoadJobRef.current = job;
    return job.promise;
  }, [loadMore, recordViewerHistory, updateViewerBranch]);

  const closeViewerState = useCallback(() => {
    setSlideshowRequest(0);
    setVideoPlayerOpen(false);
    videoPlayerEntryRef.current = null;
    slideshowAfterPlayerRef.current = false;
    const currentImageId = viewerImageIdRef.current;
    if (!currentImageId) return;
    const hasGallery = Boolean(document.querySelector(".content .justified-gallery"));
    const anchor = viewerAnchorRef.current ?? {
      cardRatio: 0.5,
      viewportRatio: 0.5,
      fallbackScrollY: window.scrollY,
    };
    beginViewerReturn(hasGallery ? {
      ...anchor,
      imageId: currentImageId,
    } : null);
    if (!hasGallery) viewerAnchorRef.current = null;
    resetSimilarSearch();
    setViewerDiscoveredImages([]);
    updateViewerBranch(null);
    viewerLoadJobRef.current?.controller.abort();
    viewerImageIdRef.current = null;
    setViewerImageId(null);
  }, [resetSimilarSearch, updateViewerBranch, beginViewerReturn]);

  const restoreViewerFromHistory = useCallback((requested: ViewerHistoryEntry, returning = false, startSlideshow = false) => {
    setSlideshowRequest(startSlideshow ? 1 : 0);
    const child = viewerBranchRef.current;
    const currentImageId = viewerImageIdRef.current;
    let entry = requested;
    if (returning && child && currentImageId) {
      const parent = child.parent;
      entry = { ...parent, similarPage: { source: child.source, images: child.images, total: child.total,
        nextOffset: child.nextOffset, frame: child.frame, mode: child.mode },
        returnAnchor: parent.returnAnchor ? { ...parent.returnAnchor, imageId: currentImageId } : null };
      try { writeHistoryState(viewerHistoryState(entry), window.location.href, true); } catch { /* Restoring the UI still works. */ }
    }
    beginViewerReturn(entry.returnAnchor ? { ...entry.returnAnchor, parentImageId: entry.image.id } : null, returning);
    const snapshot = entry.image;
    setVideoPlayerOpen(Boolean(entry.videoPlayerOpen));
    videoPlayerEntryRef.current = entry.videoPlayerOpen ? entry : null;
    updateViewerBranch(entry.branch);
    viewerLoadJobRef.current?.controller.abort();
    const card = imageCardById(snapshot.id);
    if (!currentImageId) viewerAnchorRef.current = card ? captureViewerAnchor(card) : null;
    const candidates = entry.branch?.images ?? appendUniqueImages(images, [snapshot]);
    const index = candidates.findIndex(image => image.id === snapshot.id);
    prepareViewerImages(candidates, index);
    restoreSimilarSearch(entry.similarPage);
    setViewerDiscoveredImages(current => appendUniqueImages(current, [snapshot]));
    viewerImageIdRef.current = snapshot.id;
    setViewerImageId(snapshot.id);
  }, [images, restoreSimilarSearch, updateViewerBranch, beginViewerReturn]);

  const openViewer = useCallback((
    imageId: string,
    card: HTMLElement,
    pointerY?: number,
    action: ImageCardAction = "view",
  ) => {
    const snapshot = images.find((image) => image.id === imageId);
    if (!snapshot) return;
    if (action === "details") { setInfoImage(snapshot); return; }
    if (action === "similar") { openSimilarSearch(snapshot); return; }
    setSlideshowRequest(current => action === "slideshow" ? current + 1 : 0);
    setVideoPlayerOpen(false);
    videoPlayerEntryRef.current = null;
    if (!viewerImageIdRef.current) {
      saveCurrentGalleryHistory();
      if (!authentication.guest) ensureSelectionHistory();
      recordViewerHistory(snapshot, null);
    }
    viewerAnchorRef.current = captureViewerAnchor(card, pointerY);
    stopMediaPreview();
    prepareViewerImages(images, images.findIndex((image) => image.id === imageId));
    resetSimilarSearch();
    setViewerDiscoveredImages([]);
    updateViewerBranch(null);
    viewerLoadJobRef.current?.controller.abort();
    cancelViewerReturn();
    viewerImageIdRef.current = imageId;
    setViewerImageId(imageId);
  }, [recordViewerHistory, images, openSimilarSearch, resetSimilarSearch, updateViewerBranch, cancelViewerReturn, saveCurrentGalleryHistory]);

  const openVideoPlayer = useCallback(() => {
    if (viewerHistoryClosingRef.current || videoPlayerOpen || !viewerImage?.video) return;
    stopMediaPreview();
    resetSimilarSearch();
    cancelViewerReturn();
    setSlideshowRequest(0);
    setVideoPlayerOpen(true);
    const entry = readViewerHistoryEntry(window.history.state);
    if (!viewerHistoryActiveRef.current || entry?.image.id !== viewerImage.id) return;
    try {
      const playerEntry = { ...entry, videoPlayerOpen: true, similarPage: null, returnAnchor: null };
      writeHistoryState(viewerHistoryState(playerEntry), window.location.href);
      videoPlayerEntryRef.current = playerEntry;
    } catch { /* The player can still be closed locally. */ }
  }, [cancelViewerReturn, resetSimilarSearch, videoPlayerOpen, viewerImage]);

  const closeVideoPlayer = useCallback((startSlideshow = false) => {
    if (!videoPlayerOpen) return false;
    if (viewerHistoryClosingRef.current) return true;
    const entry = readViewerHistoryEntry(window.history.state);
    if (videoPlayerEntryRef.current && entry?.videoPlayerOpen) {
      slideshowAfterPlayerRef.current = startSlideshow;
      viewerHistoryClosingRef.current = true;
      window.history.back();
    } else {
      setVideoPlayerOpen(false);
      if (startSlideshow) setSlideshowRequest(1);
    }
    return true;
  }, [videoPlayerOpen]);

  const closeViewer = useCallback(() => {
    if (closeVideoPanel()) return;
    if (closeVideoPlayer()) return;
    setSlideshowRequest(0);
    if (!viewerImageIdRef.current || viewerHistoryClosingRef.current) return;
    const entry = readViewerHistoryEntry(window.history.state);
    if (viewerHistoryActiveRef.current && entry && !entry.detached && entry.depth < window.history.length) {
      viewerHistoryClosingRef.current = true;
      window.history.back();
      return;
    }
    const parent = viewerBranchRef.current?.parent;
    if (parent) {
      restoreViewerFromHistory(parent, true);
      const restored = readViewerHistoryEntry(window.history.state);
      if (restored) writeHistoryState(viewerHistoryState({ ...restored, detached: true }), window.location.href, true);
    } else {
      try { writeHistoryState(galleryHistoryState(), window.location.href, true); } catch { /* History can be unavailable. */ }
      viewerHistoryActiveRef.current = false;
      closeViewerState();
    }
  }, [closeVideoPanel, closeVideoPlayer, closeViewerState, restoreViewerFromHistory]);

  const selectViewerImage = useCallback((image: GalleryImage) => {
    galleryLayoutRef.current?.select(image);
  }, []);
  const selectViewerImages = useCallback((images: GalleryImage[]) => {
    galleryLayoutRef.current?.selectAll(images);
  }, []);

  useEffect(() => {
    const applyHistoryState = (state: unknown) => {
      const gallery = readGalleryHistory(state);
      const changedGallery = gallery && gallery.key !== galleryHistoryRef.current.key;
      let entry = readViewerHistoryEntry(state);
      if (restoreVideoPanel(entry, !changedGallery)) return;
      const playerEntry = videoPlayerEntryRef.current;
      const returningToCover = !changedGallery && entry && !entry.videoPlayerOpen
        && playerEntry?.session === entry.session && playerEntry.depth === entry.depth;
      const startSlideshow = Boolean(returningToCover && slideshowAfterPlayerRef.current);
      slideshowAfterPlayerRef.current = false;
      if (returningToCover && entry) {
        if (playerEntry.image.id === entry.image.id) {
          entry = { ...entry, returnAnchor: null };
        } else {
          // Episode navigation replaces the player entry. Show the episode the user just watched.
          entry = { ...entry, image: playerEntry.image, branch: playerEntry.branch, similarPage: null, returnAnchor: null };
          try { writeHistoryState(viewerHistoryState(entry), window.location.href, true); } catch { /* Restore the cover locally. */ }
        }
      }
      ++searchNavigationRef.current;
      if (changedGallery) {
        galleryHistoryRef.current = gallery;
        historyRestoreRef.current = gallery;
        resetHome();
        setQuerySource(restoreImageSearchSource(gallery));
        setQueryRestore(gallery.results);
        setGalleryLocation(gallery.location ?? { section: "library", path: "" });
        if (gallery.location?.section === "albums" && !gallery.location.path) requestAnimationFrame(() => window.scrollTo(0, gallery.scrollY ?? 0));
        setSearch(gallery.search);
        setImageFilters(gallery.filters);
        setExploreSeed(gallery.seed);
      }
      viewerHistoryActiveRef.current = Boolean(entry);
      viewerHistoryClosingRef.current = false;
      if (entry) {
        const parent = viewerBranchRef.current?.parent;
        const returningToParent = !changedGallery && !returningToCover
          && Boolean(parent && parent.session === entry.session && parent.depth === entry.depth);
        restoreViewerFromHistory(entry, returningToParent, startSlideshow);
      } else if (viewerImageIdRef.current) {
        closeViewerState();
      }
    };
    const onPopState = (event: PopStateEvent) => {
      const selection = selectionStateRef.current;
      if (!handleSelectionHistory(event, selection.active, selection.clear)) applyHistoryState(event.state);
    };
    window.addEventListener("popstate", onPopState);
    const currentEntry = readViewerHistoryEntry(window.history.state);
    viewerHistoryActiveRef.current = Boolean(currentEntry);
    if (currentEntry && !viewerImageIdRef.current) {
      restoreVideoPanel(currentEntry, true);
      restoreViewerFromHistory(currentEntry);
    }
    return () => window.removeEventListener("popstate", onPopState);
  }, [closeViewerState, restoreVideoPanel, restoreViewerFromHistory, resetHome]);

  useEffect(() => {
    if (!viewerImageId || !viewerCanLoadMore) return;
    const index = viewerBranch?.index ?? galleryViewerIndex;
    const count = viewerBranch?.images.length ?? images.length;
    if (index >= 0 && index >= count - VIEWER_PAGE_PREFETCH_DISTANCE) void loadMoreViewer();
  }, [galleryViewerIndex, images.length, loadMoreViewer, viewerCanLoadMore, viewerImageId, viewerBranch]);

  const showViewerImage = useCallback((candidate: GalleryImage, branch: ViewerBranch | null, keepVideoPlayerOpen = false) => {
    if (viewerHistoryClosingRef.current) return;
    const entry = readViewerHistoryEntry(window.history.state);
    if (!keepVideoPlayerOpen || entry?.videoPlayerOpen) {
      recordViewerHistory(candidate, branch, true, null, null, keepVideoPlayerOpen);
    }
    setVideoPlayerOpen(keepVideoPlayerOpen);
    if (!keepVideoPlayerOpen) videoPlayerEntryRef.current = null;
    updateViewerBranch(branch);
    setViewerDiscoveredImages(current => appendUniqueImages(current, [candidate]));
    const candidates = branch?.images ?? appendUniqueImages(viewerImages, [candidate]);
    const index = candidates.findIndex(image => image.id === candidate.id);
    prepareViewerImages(candidates, index);
    viewerImageIdRef.current = candidate.id;
    setViewerImageId(candidate.id);
    resetSimilarSearch();
    cancelViewerReturn();
  }, [recordViewerHistory, resetSimilarSearch, updateViewerBranch, viewerImages, cancelViewerReturn]);

  const selectVideoEpisode = useCallback((candidate: GalleryImage) => {
    if (!candidate.video || candidate.id === viewerImageIdRef.current) return;
    const branch = viewerBranchRef.current;
    const index = branch?.images.findIndex(image => image.id === candidate.id) ?? -1;
    showViewerImage(candidate, branch && index >= 0 ? { ...branch, index } : null, true);
  }, [showViewerImage]);

  const openViewerImage = useCallback((candidate: GalleryImage, action: ImageCardAction = "view") => {
    if (action === "details") { setInfoImage(candidate); return; }
    if (action === "similar") { openSimilarSearch(candidate); return; }
    if (action === "slideshow") {
      if (closeVideoPlayer(true)) return;
      setSlideshowRequest(current => current + 1);
    }
    if (candidate.id === viewerImageIdRef.current) return;
    const branch = viewerBranchRef.current;
    const index = branch?.images.findIndex(image => image === candidate) ?? -1;
    showViewerImage(candidate, branch && index >= 0 ? { ...branch, index } : null);
  }, [closeVideoPlayer, openSimilarSearch, showViewerImage]);

  const openRelatedViewerImage = useCallback((candidate: GalleryImage, action: ImageCardAction = "view", pointerY?: number) => {
    if (action !== "view" && action !== "slideshow") { openViewerImage(candidate, action); return; }
    if (!viewerImage || candidate.id === viewerImage.id) return;
    const index = similarPage.images.findIndex(image => image.id === candidate.id);
    const viewer = document.querySelector<HTMLElement>(".image-viewer");
    const card = imageCardById(candidate.id, viewer?.querySelector(".viewer-similar-gallery") ?? null);
    if (index < 0 || !viewer || !card) return;
    setSlideshowRequest(current => action === "slideshow" ? current + 1 : 0);
    const returnAnchor = { ...captureViewerAnchor(card, pointerY, viewer), imageId: candidate.id };
    const parent = recordViewerHistory(viewerImage, viewerBranch, true, similarPage, returnAnchor);
    const branch: ViewerBranch = { ...similarPage, source: viewerImage, index, parent };
    viewerLoadJobRef.current?.controller.abort();
    stopMediaPreview();
    recordViewerHistory(candidate, branch);
    setVideoPlayerOpen(false);
    videoPlayerEntryRef.current = null;
    updateViewerBranch(branch);
    prepareViewerImages(branch.images, index);
    resetSimilarSearch();
    cancelViewerReturn();
    viewerImageIdRef.current = candidate.id;
    setViewerImageId(candidate.id);
  }, [openViewerImage, recordViewerHistory, resetSimilarSearch, similarPage, updateViewerBranch, viewerBranch, viewerImage, cancelViewerReturn]);

  const navigateViewer = useCallback((direction: -1 | 1, signal?: AbortSignal) => {
    const currentImageId = viewerImageIdRef.current;
    if (!currentImageId || viewerHistoryClosingRef.current || signal?.aborted) return;
    const branch = viewerBranchRef.current;
    const candidates = branch?.images ?? viewerImages;
    const currentIndex = candidates.findIndex(image => image.id === currentImageId);
    if (currentIndex < 0) return;
    const target = candidates[currentIndex + direction];
    if (target) {
      showViewerImage(target, branch ? { ...branch, index: currentIndex + direction } : null);
      return;
    }
    if (direction < 0 || !viewerCanLoadMore) return;
    const startingBranch = branch;
    void loadMoreViewer().then(incoming => {
      const next = incoming[0];
      if (!next || signal?.aborted || viewerImageIdRef.current !== currentImageId) return;
      const branch = viewerBranchRef.current;
      if (startingBranch && (!branch || branch.source !== startingBranch.source || branch.index !== startingBranch.index)) return;
      showViewerImage(next, branch ? { ...branch, index: branch.images.indexOf(next) } : null);
    });
  }, [loadMoreViewer, showViewerImage, viewerCanLoadMore, viewerImages]);

  const changeSearch = (value: string) => {
    setSearch(value);
    setViewerImageId(null);
  };
  const changeFilters = (next: ImageFilters, reshuffle = false) => {
    clearSelection();
    resetLibrary();
    setImageFilters({ ...next });
    setExploreSeed(current => next.sort === "explore" ? (reshuffle || !current ? createExploreSeed() : current) : "");
    setViewerImageId(null);
  };
  const changeContent = (query: string) => {
    if (query || contentCategory(search, categories)) changeSearch(query);
  };
  const resetFilters = () => {
    changeFilters(DEFAULT_IMAGE_FILTERS);
    changeSearch("");
  };
  const navigateGallery = (next: GalleryLocation) => {
    ++searchNavigationRef.current;
    saveCurrentGalleryHistory();
    const entry: GalleryHistoryEntry = { version: 1, key: createGalleryHistoryKey(), source: null,
      location: next, search: "", filters: DEFAULT_IMAGE_FILTERS, seed: "", position: null, results: null };
    writeHistoryState(withGalleryHistory(entry, withoutSelectionHistory(galleryHistoryState())), galleryHistoryUrl(entry));
    galleryHistoryRef.current = entry;
    historyRestoreRef.current = null;
    viewerHistoryActiveRef.current = false;
    viewerHistoryClosingRef.current = false;
    resetHome(); setGalleryLocation(next); window.scrollTo(0, 0); topbar.reveal();
  };
  const goHome = () => navigateGallery({ section: "library", path: "" });

  return (
    <div
      ref={navigation.rootRef}
      className="app-shell"
      data-topbar-hidden={topbar.hidden}
      data-sidebar-pinned={navigation.pinned}
      data-sidebar-collapsed={!navigation.open}
      data-mobile-navigation-open={navigation.compact && navigation.open}
      data-sidebar-swipe-enabled={navigation.swipeEnabled}
      data-viewer-returning={Boolean(viewerReturnRequest)}
      data-viewer-return-image-id={viewerReturnRequest?.imageId}
    >
      <div className="topbar-surface" aria-hidden="true" />
      <HomeHeader
        navigation={navigation}
        hidden={topbar.hidden}
        onReveal={topbar.reveal}
        search={search}
        searchOpen={searchOpen}
        onSearchOpenChange={setSearchOpen}
        searchMode={viewingAlbums || viewingTrash ? "filename" : textSearchMode}
        searchPlaceholder={viewingTrash ? "搜索回收站" : viewingFavorites ? "搜索收藏" : undefined}
        showCategories={!viewingFavorites && !viewingTrash && !privateSection}
        similarSearch={browsingImageSearch}
        onSearchChange={changeSearch}
        onHome={goHome}
        onAlbums={() => navigateGallery({ section: "albums", path: "" })}
        section={galleryLocation.section}
        albumsSearch={viewingAlbums}
        menuOpen={menuOpen}
        onMenuOpenChange={setMenuOpen}
        onUpload={openUpload}
        onSettings={() => setSettingsOpen(true)}
        onImageSearch={file => openImageSearch({ kind: "upload", file })}
        onSelectionTarget={setSelectionToolbar}
        filters={browsingImageSearch || viewingAlbums || viewingTrash || privateSection ? null : imageFilters}
        onFiltersChange={changeFilters}
        onContentChange={changeContent}
        onResetFilters={resetFilters}
        categories={categories}
        categoriesHint={categoriesHint}
      />
      <Sidebar navigation={navigation} section={browsingImageSearch ? null : galleryLocation.section}
        taskControl={<BackgroundTasks status={status} upload={uploadQueue.progress} management={manager.progress}
          onViewUpload={() => { navigation.closeTransient(); setUploadOpen(true); }} />}
        albumCount={summary?.albums.length} onSettings={() => setSettingsOpen(true)} onChoose={section => navigateGallery({ section, path: "" })} />
      <div
        className="request-progress"
        data-visible={pageLoading}
        role="progressbar"
        aria-label="正在更新图库"
        aria-hidden={!pageLoading}
      >
        <span key={reloadToken} />
      </div>
      <main className="content" inert={navigation.mobileMounted} data-timeline={timelineEnabled} data-timeline-scrollbar={Boolean(timeline && timeline.total > 1)}
        aria-busy={pageLoading || pageLoadingMore || loadingPrevious}>
        {privateSection ? <div className="empty-state"><strong>此页面仅管理员可见</strong><a href="/login">管理员登录</a></div>
        : viewingTrash ? <TrashView search={search} toolbarTarget={selectionToolbar} />
        : viewingAlbums ? <Albums albums={summary?.albums} search={search} toolbarTarget={selectionToolbar} onOpen={path => navigateGallery({ section: "albums", path })} /> : <>
        {viewingFavorites && <>
          <header className="management-page-heading"><h1>收藏</h1><span>喜欢的照片、视频和相册</span></header>
          {favoriteAlbums.length > 0 && <div className="favorite-albums"><Albums title="收藏的相册" albums={favoriteAlbums} search={search}
            ref={favoriteAlbumsRef} onSelectionChange={albumSelectionChanged}
            toolbarTarget={selectionToolbar} onOpen={path => navigateGallery({ section: "albums", path })} /></div>}
          <h2 className="favorites-images-title">照片与视频</h2>
        </>}
        {albumPath && !browsingImageSearch && <><a className="album-back" href="/?view=albums" onClick={event => { if (event.button || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return; event.preventDefault(); navigateGallery({ section: "albums", path: "" }); }}><ChevronLeft size={17} />返回相册</a><header className="albums-heading"><h1>{summary?.albums.find(album => album.path === albumPath)?.name ?? albumPath.split("/").pop()}</h1></header></>}
        {!browsingImageSearch && imagePage.filenameFallback && <div className="error-banner" role="status">
          <span>语义搜索暂时不可用，本次仅按文件名搜索。</span>
          <button type="button" onClick={reloadGallery}>重试语义搜索</button>
        </div>}
        {pageError && (
          <div className="error-banner" role="alert">
            <span>{pageError}</span>
            <button
              type="button"
              onClick={() => browsingImageSearch ? imageSimilarity.retry() : reloadGallery()}
              aria-label={browsingImageSearch ? "重试" : "重新加载"}
              title={browsingImageSearch ? "重试" : "重新加载"}
            >
              <RefreshCw size={17} />
            </button>
          </div>
        )}
        {timelineError && <div className="error-banner" role="alert"><span>{timelineError}</span>
          <button type="button" aria-label="重新读取时间轴" onClick={retryTimeline}><RefreshCw size={17} /></button></div>}

        {querySource && <ImageSearchSummary source={querySource} name={imageSimilarity.reference?.name}
          total={total} loading={pageLoading} onReplace={() => setSearchOpen(true)} onClear={goHome} />}
        {!browsingImageSearch && filterLabels.length > 0 && <div className="gallery-filter-summary" role="status">
          <span>{filterLabels.join(" · ")}<small>{loading ? <span className="sr-only">正在筛选</span> : `${formatCount(total)} 项`}</small></span>
          <div className="gallery-filter-actions">
            {imageFilters.sort === "explore" && <button type="button" className="gallery-filter-reset gallery-reshuffle" disabled={loading || total < 2}
              aria-busy={loading} title="保留当前条件，重新打乱顺序" onClick={() => changeFilters(imageFilters, true)}><RefreshCw size={14} className={loading ? "spin" : ""} />换一组</button>}
            <button type="button" className="gallery-filter-reset" aria-label="重置搜索与筛选" onClick={resetFilters}>重置</button>
          </div>
        </div>}
        {!browsingImageSearch && imagePage.offset > 0 && <div ref={previousSentinelRef} className="timeline-before" aria-live="polite">
          {loadingPrevious && <LoaderCircle className="spin" size={18} aria-label="正在读取前面的照片" />}
        </div>}
        {visibleImages.length ? (
          <SelectableGallery
            key={`${galleryLocation.section}:${albumPath}:${browsingImageSearch}:${debouncedSearch}:${exploreSeed}:${imageFilters.kind}:${imageFilters.orientation}:${imageFilters.sort}`}
            ref={galleryLayoutRef}
            toolbarTarget={selectionToolbar}
            onSelectionChange={imageSelectionChanged}
            images={visibleImages}
            timeline={timelineEnabled}
            timelineOffset={imagePage.offset}
            timelineTotal={total}
            timelineNavigation={timelineNavigation}
            restorePosition={restorePosition}
            onPositionRestored={positionRestored}
            onDateChange={setActiveTimelineDate}
            anchorImageId={viewerReturnRequest?.imageId ?? viewerImageId}
            preserveViewport={viewerIndex < 0 && !viewerReturnRequest && !pageLoading}
            onOpen={openViewer}
          />
        ) : pageLoading ? (
          <GallerySkeleton />
        ) : browsingImageSearch && pageError ? null : browsingImageSearch ? (
          <div className="empty-state"><ImageIcon size={30} strokeWidth={1.6} />
            <strong>{search.trim() ? "没有匹配的结果" : "没有找到相似图片"}</strong>
            <span>{search.trim() ? "试试其他文件名" : "换一张图片试试"}</span>
          </div>
        ) : viewingFavorites ? (
          <div className="empty-state"><ImageIcon size={30} strokeWidth={1.6} />
            <strong>{search.trim() || filterLabels.length ? "没有符合条件的收藏" : "暂无收藏的照片或视频"}</strong>
            <span>{search.trim() || filterLabels.length ? "请调整搜索或筛选条件" : "在图片菜单或多选工具栏中收藏，之后可在这里查看"}</span>
          </div>
        ) : (
          <div className="empty-state">
            <ImageIcon size={30} strokeWidth={1.6} />
            <strong>{filterLabels.length ? "没有符合筛选条件的内容" : summary?.total === 0 ? "图库暂无内容" : "没有找到图片或视频"}</strong>
            <span>
              {summary?.total === 0
                ? "添加图片或视频后将自动显示"
                : textSearchReady && debouncedSearch
                  ? "换一种自然语言描述，或减少限定词"
                  : "请调整搜索或筛选条件"}
            </span>
          </div>
        )}

        <div ref={sentinelRef} className="load-sentinel" aria-live="polite">
          {pageLoadingMore && <LoaderCircle className="spin" size={21} aria-label="加载更多" />}
          {!pageLoading && nextOffset === null && visibleImages.length > 0 && (
            <span>{browsingImageSearch ? `已显示 ${formatCount(visibleImages.length)} 张${search.trim() ? "匹配图片" : "相似图片"}`
              : imagePage.offset > 0 ? timelineEnabled ? "已到最早的照片" : "已到末尾" : `已显示全部 ${formatCount(total)} 项`}</span>
          )}
        </div>
        </>}
      </main>
      {timeline && !viewerImageId && !searchOpen && !settingsOpen && !uploadOpen && !infoImage && !manager.busy && (
        <PhotoTimeline days={timeline.days} activeDate={activeTimelineDate} pending={loading} onNavigate={navigateTimeline} />
      )}
      {uploadDragging && <div className="gallery-upload-drop" aria-hidden="true">
        <span><Upload size={26} strokeWidth={1.5} />松开以添加图片或文件夹</span>
      </div>}
      {uploadOpen && !authentication.guest && <UploadDialog albums={summary?.albums.filter(album => !album.path.startsWith("@openlist/")) ?? []}
        queue={uploadQueue} onClose={closeUpload} onFinish={() => { resetUploads(uploadDestination); setUploadOpen(false); }} />}
      {settingsOpen && !authentication.guest && (
        <SettingsDialog
          onClose={() => setSettingsOpen(false)}
          onCategoriesSaved={next => { categoriesController.current?.abort(); setCategories(next); setCategoriesHint(""); }}
        />
      )}
      {viewerIndex >= 0 && (
        <ImageViewer
          images={viewerImages}
          activeIndex={viewerIndex}
          hasMore={viewerCanLoadMore}
          loadingMore={pageLoadingMore || viewerLoadingMore}
          onNavigate={navigateViewer}
          videoPlayerOpen={videoPlayerOpen}
          onPlayVideo={openVideoPlayer}
          onSelectEpisode={selectVideoEpisode}
          videoPanel={videoPanel?.imageId === viewerImageId ? videoPanel.name : null}
          onVideoPanelChange={changeVideoPanel}
          onLoadMoreImages={loadMoreViewer}
          onClose={closeViewer}
          slideshowRequest={slideshowRequest}
          onSelectImage={authentication.guest ? undefined : selectViewerImage}
          selectedIds={selectedIds}
          onSelectImages={authentication.guest ? undefined : selectViewerImages}
          onClearSelection={clearSelection}
          selectionDisabled={manager.busy}
          similarActive={similarActive}
          restoringSimilar={viewerReturnRequest?.parentImageId === viewerImageId}
          similarImages={similarActive ? similarPage.images : []}
          similarTotal={similarActive ? similarPage.total : 0}
          similarHasMore={similarActive && similarPage.nextOffset !== null}
          similarLoading={similarActive && similarLoading}
          similarLoadingMore={similarActive && similarLoadingMore}
          similarError={similarActive ? similarError : null}
          onSearchSimilar={searchSimilar}
          onSearchVideoFrame={searchVideoFrame}
          similarFrameTime={similarActive ? similarPage.frame?.time : undefined}
          onLoadMoreSimilar={loadMoreSimilar}
          onOpenImage={openViewerImage}
          onOpenSimilarImage={openRelatedViewerImage}
        />
      )}
      {infoImage && <PhotoInformationDialog image={infoImage} onClose={() => setInfoImage(null)} />}
    </div>
  );
}

export default App;
