import { useCallback, useRef, useState, type RefObject } from "react";
import { writeHistoryState } from "../selectionHistory";
import { readViewerHistoryEntry, viewerHistoryState, type VideoPanel, type ViewerHistoryEntry } from "../viewerHistory";

type Panel = { name: VideoPanel; imageId: string };
type PendingClose = { next?: VideoPanel; afterClose?: () => void };

export function useVideoPanelHistory(viewerImageId: RefObject<string | null>) {
  const [panel, setPanel] = useState<Panel | null>(null);
  const active = useRef<Panel | null>(null);
  const layer = useRef<ViewerHistoryEntry | null>(null);
  const pending = useRef<PendingClose | null>(null);

  const showPanel = useCallback((next: Panel | null) => {
    active.current = next;
    setPanel(next);
  }, []);

  const openPanel = useCallback((name: VideoPanel) => {
    const imageId = viewerImageId.current;
    if (!imageId || (active.current?.imageId === imageId && active.current.name === name)) return;
    showPanel({ name, imageId });
    const entry = readViewerHistoryEntry(window.history.state);
    if (entry?.videoPlayerOpen && entry.image.id === imageId) {
      try {
        const next = { ...entry, videoPanel: name };
        writeHistoryState(viewerHistoryState(next), window.location.href, Boolean(entry.videoPanel));
        layer.current = next;
      } catch { /* The panel can still be closed locally when history is unavailable. */ }
    }
  }, [showPanel, viewerImageId]);

  const changePanel = useCallback((name: VideoPanel, open: boolean, afterClose?: () => void) => {
    if (pending.current) {
      if (open) pending.current.next = name;
      else if (afterClose) pending.current.afterClose = afterClose;
      return;
    }
    if (open) { openPanel(name); return; }
    if (active.current?.name !== name) { afterClose?.(); return; }

    showPanel(null);
    const entry = readViewerHistoryEntry(window.history.state);
    if (layer.current && entry?.videoPanel === name && entry.image.id === layer.current.image.id) {
      pending.current = { afterClose };
      window.history.back();
    } else {
      afterClose?.();
    }
  }, [openPanel, showPanel]);

  const closeVideoPanel = useCallback(() => {
    if (pending.current) return true;
    const current = active.current;
    if (!current || current.imageId !== viewerImageId.current) return false;
    changePanel(current.name, false);
    return true;
  }, [changePanel, viewerImageId]);

  const restorePanel = useCallback((entry: ViewerHistoryEntry | null, sameGallery: boolean) => {
    const previous = layer.current;
    const closing = pending.current;
    pending.current = null;
    layer.current = entry?.videoPanel ? entry : null;
    showPanel(entry?.videoPanel ? { name: entry.videoPanel, imageId: entry.image.id } : null);
    const sameViewer = sameGallery && entry?.videoPlayerOpen && entry.image.id === viewerImageId.current
      && (previous || entry.videoPanel)
      && (!previous || (previous.session === entry.session && previous.depth === entry.depth && previous.image.id === entry.image.id));
    if (!sameViewer) return false;
    if (closing?.afterClose) closing.afterClose();
    else if (closing?.next) openPanel(closing.next);
    // The video's mounted player keeps its current position on panel traversal.
    return true;
  }, [openPanel, showPanel, viewerImageId]);

  return { videoPanel: panel, changeVideoPanel: changePanel, closeVideoPanel, restoreVideoPanel: restorePanel };
}
