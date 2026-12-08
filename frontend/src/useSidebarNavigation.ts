import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { useMobileSidebarSwipe } from "./useMobileSidebarSwipe";

const REGION = ".desktop-sidebar, .gallery-sidebar-toggle, .topbar-brand";
type Pointer = { pointerType: string; relatedTarget?: EventTarget | null; buttons?: number };

export function useSidebarNavigation(disabled: boolean) {
  const rootRef = useRef<HTMLDivElement>(null);
  const [compact, setCompact] = useState(() => matchMedia("(max-width: 720px)").matches);
  const [mode, setMode] = useState<"closed" | "hover" | "pinned">("closed");
  const leaveTimer = useRef(0);
  const [mobileMounted, setMobileMounted] = useState(false);
  const [mobileDragging, setMobileDragging] = useState(false);
  const focusOnOpen = useRef(false);
  const cancel = useCallback(() => {
    clearTimeout(leaveTimer.current);
    leaveTimer.current = 0;
  }, []);
  const close = useCallback(() => { cancel(); focusOnOpen.current = false; setMode("closed"); }, [cancel]);
  const closeTransient = useCallback(() => {
    cancel(); setMode(current => !compact && current === "pinned" ? current : "closed");
  }, [cancel, compact]);
  const toggle = (focus = false) => {
    cancel();
    focusOnOpen.current = focus;
    setMode(current => current === "pinned" ? "closed" : "pinned");
  };
  const enter = (event: Pointer) => {
    if (compact || disabled || event.buttons || event.pointerType !== "mouse" || !matchMedia("(hover: hover)").matches) return;
    cancel();
    setMode(current => current === "closed" ? "hover" : current);
  };
  const leave = (event: Pointer) => {
    if (compact || event.pointerType !== "mouse") return;
    if (event.relatedTarget instanceof Element && event.relatedTarget.closest(REGION)) return;
    cancel();
    leaveTimer.current = window.setTimeout(() => {
      leaveTimer.current = 0;
      closeTransient();
    }, 60);
  };
  useEffect(() => {
    const query = matchMedia("(max-width: 720px)");
    const changed = () => setCompact(query.matches);
    query.addEventListener("change", changed);
    return () => query.removeEventListener("change", changed);
  }, []);
  useLayoutEffect(close, [compact, close]);
  useEffect(() => { if (disabled) closeTransient(); }, [disabled, closeTransient]);
  useEffect(() => cancel, [cancel]);
  const open = mode === "pinned" || (!disabled && mode === "hover");
  const swipeEnabled = compact && !disabled && !open;
  const startSwipe = useCallback(() => setMobileDragging(true), []);
  const finishSwipe = useCallback((opened: boolean) => {
    setMobileDragging(false);
    if (opened) setMode("pinned");
  }, []);
  useMobileSidebarSwipe(rootRef, swipeEnabled, startSwipe, finishSwipe);
  useLayoutEffect(() => {
    if (compact && (open || mobileDragging)) { setMobileMounted(true); return; }
    const timer = window.setTimeout(() => setMobileMounted(false), matchMedia("(prefers-reduced-motion: reduce)").matches ? 0 : 240);
    return () => window.clearTimeout(timer);
  }, [compact, open, mobileDragging]);
  useLayoutEffect(() => {
    if (open && focusOnOpen.current) {
      focusOnOpen.current = false;
      const sidebar = document.getElementById("gallery-sidebar");
      const link = sidebar?.querySelector<HTMLElement>('[aria-current="page"]') ?? sidebar?.querySelector<HTMLElement>(".sidebar-link");
      link?.focus({ preventScroll: true });
    }
  }, [open, mode]);
  useEffect(() => {
    if (!open || compact || mode !== "hover") return;
    const outside = (event: PointerEvent) => {
      if (!(event.target instanceof Element) || !event.target.closest(REGION)) close();
    };
    const key = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented) return;
      event.preventDefault(); close();
      document.querySelector<HTMLButtonElement>(".gallery-sidebar-toggle")?.focus({ preventScroll: true });
    };
    const blur = () => closeTransient();
    document.addEventListener("pointerdown", outside);
    document.addEventListener("keydown", key);
    window.addEventListener("blur", blur);
    return () => {
      document.removeEventListener("pointerdown", outside);
      document.removeEventListener("keydown", key);
      window.removeEventListener("blur", blur);
    };
  }, [open, compact, mode, close, closeTransient]);
  return { open, compact, pinned: !compact && mode === "pinned", disabled, rootRef, swipeEnabled, mobileDragging,
    mobileMounted: compact && (open || mobileDragging || mobileMounted),
    enter, leave, cancel, close, closeTransient, toggle };
}

export type SidebarNavigation = ReturnType<typeof useSidebarNavigation>;
