import { useCallback, useEffect, useRef, useState } from "react";
import { getSimilarImages, searchByUploadedImage } from "../api";
import { appendUniqueImages } from "../galleryImages";
import type { GalleryImage } from "../types";
import type { SimilarImagePageState } from "../viewerHistory";
import type { VideoFrame } from "../videoFrame";
import { errorMessage } from "./errors";

const EMPTY_SIMILAR_IMAGE_PAGE: SimilarImagePageState = {
  source: null,
  images: [],
  total: 0,
  nextOffset: null,
};

type SearchState = { page: SimilarImagePageState; loading: boolean; loadingMore: boolean; error: string | null };
type SearchRequest = { source: GalleryImage | null; controller: AbortController; pending: Promise<GalleryImage[]> | null };
const EMPTY_STATE: SearchState = { page: EMPTY_SIMILAR_IMAGE_PAGE, loading: false, loadingMore: false, error: null };

export function useViewerSimilarSearch(backgroundComplete: boolean, revision?: string) {
  const [{ page: similarPage, loading: similarLoading, loadingMore: similarLoadingMore, error: similarError }, setState] = useState(EMPTY_STATE);
  const requestRef = useRef<SearchRequest | null>(null);
  const firstPagesRef = useRef(new Map<string, SimilarImagePageState>());
  const revisionRef = useRef(revision);
  const backgroundCompletionRef = useRef(backgroundComplete);
  useEffect(() => () => requestRef.current?.controller.abort(), []);

  // One controller owns the first page and every subsequent page of a query.
  const replaceRequest = useCallback((source: GalleryImage | null) => {
    requestRef.current?.controller.abort();
    return requestRef.current = { source, controller: new AbortController(), pending: null };
  }, []);

  const restoreSimilarSearch = useCallback((page: SimilarImagePageState | null) => {
    replaceRequest(page?.source ?? null);
    setState({ ...EMPTY_STATE, page: page ?? EMPTY_SIMILAR_IMAGE_PAGE });
  }, [replaceRequest]);
  const resetSimilarSearch = useCallback(() => restoreSimilarSearch(null), [restoreSimilarSearch]);

  const loadPage = useCallback((page: SimilarImagePageState, offset: number, initial: boolean): Promise<GalleryImage[]> => {
    const { source, frame } = page;
    if (!source) return Promise.resolve([]);
    const request = initial ? replaceRequest(source) : requestRef.current;
    if (!request || request.source !== source || request.controller.signal.aborted) return Promise.resolve([]);
    if (request.pending) return request.pending;
    const { signal } = request.controller;
    setState(current => ({ page: initial ? page : current.page, loading: initial, loadingMore: !initial, error: null }));
    const options = { offset, limit: 30, exclude: source.id, mode: page.mode };
    request.pending = (frame ? searchByUploadedImage(frame.file, options, signal)
      : getSimilarImages(source.id, options, signal))
      .then(result => {
        if (signal.aborted) return [];
        if (initial && !frame) {
          const cache = firstPagesRef.current;
          cache.delete(source.id);
          cache.set(source.id, { ...page, images: result.items, total: result.total, nextOffset: result.nextOffset });
          if (cache.size > 12) cache.delete(cache.keys().next().value!);
        }
        setState(current => ({ ...EMPTY_STATE, page: {
          ...page, images: initial ? result.items : appendUniqueImages(current.page.images, result.items),
          total: result.total, nextOffset: result.nextOffset,
        } }));
        return result.items;
      }).catch(reason => {
        if (!signal.aborted) setState(current => ({
          ...current, loading: false, loadingMore: false,
          error: errorMessage(reason, initial ? "无法加载推荐内容" : "无法继续加载推荐内容"),
        }));
        return [];
      }).finally(() => { request.pending = null; });
    return request.pending;
  }, [replaceRequest]);

  const searchSimilar = useCallback((source: GalleryImage, force = false, capturedFrame?: VideoFrame) => {
    const sameSource = similarPage.source?.id === source.id;
    const frame = capturedFrame ?? (sameSource ? similarPage.frame : undefined);
    if (!force && sameSource && (similarLoading || !similarError)) return;

    const cache = firstPagesRef.current;
    const cached = !force && !frame ? cache.get(source.id) : undefined;
    if (cached) {
      cache.delete(source.id);
      cache.set(source.id, cached);
      restoreSimilarSearch({ ...cached, source });
      return;
    }
    if (force) cache.delete(source.id);

    void loadPage({ source, frame, mode: frame ? undefined : "recommend", images: [], total: 0, nextOffset: null }, 0, true);
  }, [similarError, similarLoading, similarPage.source?.id, similarPage.frame, loadPage, restoreSimilarSearch]);

  const searchVideoFrame = useCallback((source: GalleryImage, frame: VideoFrame) => {
    searchSimilar(source, true, frame);
  }, [searchSimilar]);

  useEffect(() => {
    const changed = (backgroundComplete && !backgroundCompletionRef.current) || revisionRef.current !== revision;
    revisionRef.current = revision;
    backgroundCompletionRef.current = backgroundComplete;
    if (!changed) return;
    firstPagesRef.current.clear();
    // Keep a populated recommendation list stable for this viewing session.
    // Replacing it with a skeleton clamps scrollTop and discards later pages.
    // Empty or pending results can benefit from the new index immediately.
    if (similarPage.source && !similarPage.images.length) searchSimilar(similarPage.source, true);
  }, [searchSimilar, similarPage.source, similarPage.images.length, backgroundComplete, revision]);

  const loadMoreSimilar = useCallback((): Promise<GalleryImage[]> => {
    const offset = similarPage.nextOffset;
    return similarLoading || offset === null ? Promise.resolve([]) : loadPage(similarPage, offset, false);
  }, [similarLoading, similarPage, loadPage]);

  return { similarPage, similarLoading, similarLoadingMore, similarError,
    resetSimilarSearch, restoreSimilarSearch, searchSimilar, searchVideoFrame, loadMoreSimilar };
}
