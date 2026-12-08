import { useLayoutEffect, useRef, type ReactNode } from "react";
import { authentication } from "./auth";
import { AuthControls } from "./AuthControls";
import { BookImage, Heart, RefreshCw, Trash2 } from "./icons";
import { formatCount } from "./format";
import type { GallerySection } from "./galleryHistory";
import { useManagement } from "./management";
import type { SidebarNavigation } from "./useSidebarNavigation";

type SidebarProps = {
  navigation: SidebarNavigation;
  section: GallerySection | null;
  albumCount?: number;
  taskControl: ReactNode;
  onChoose: (section: GallerySection) => void;
  onSettings: () => void;
};

function NavigationLinks({ section, albumCount, onChoose }: Pick<SidebarProps, "section" | "albumCount" | "onChoose">) {
  const manager = useManagement();
  const entries = [
    { section: "albums" as const, label: "相册", icon: BookImage, count: albumCount },
    ...authentication.guest ? [] : [
      { section: "favorites" as const, label: "收藏", icon: Heart, count: manager.ready ? manager.favoriteIds.size + manager.favoriteAlbums.size : undefined },
      { section: "trash" as const, label: "回收站", icon: Trash2, count: manager.ready ? manager.trashCount : undefined },
    ],
  ];
  return <nav className="sidebar-nav" aria-label="主导航">
    {[{ label: "浏览", entries: entries.filter(entry => entry.section !== "trash") },
      { label: "存储管理", entries: entries.filter(entry => entry.section === "trash") }].map(group => group.entries.length > 0 &&
      <div key={group.label} className="sidebar-nav-group" role="group" aria-label={group.label}>
        <h3 className="sidebar-group-label" aria-hidden="true">{group.label}</h3>
        <div className="sidebar-nav-items">{group.entries.map(({ section: target, label, icon: Icon, count }) => <a key={target}
          className="sidebar-link" href={`/?view=${target}`} aria-current={section === target ? "page" : undefined} title={label}
          aria-disabled={manager.busy || undefined} onClick={event => {
            if (event.button || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
            event.preventDefault(); if (!manager.busy) onChoose(target);
          }}><Icon size={17} /><span className="sidebar-link-label">{label}</span>
          {count !== undefined && <span className="sidebar-count">{formatCount(count)}</span>}
        </a>)}</div>
      </div>)}
    {!authentication.guest && manager.error && <div className="sidebar-error" role="alert">
      <span>{manager.error}</span><button type="button" aria-label="重试读取管理记录" onClick={() => void manager.refresh()}><RefreshCw size={16} /></button>
    </div>}
  </nav>;
}

function SidebarContent({ navigation, onSettings, taskControl, ...props }: SidebarProps) {
  return <>
    <div className="sidebar-heading" aria-hidden="true" />
    <NavigationLinks {...props} />
    {taskControl}
    <AuthControls visible={navigation.open} onSettings={() => { navigation.closeTransient(); onSettings(); }} />
  </>;
}

function MobileSidebar(props: SidebarProps) {
  const { navigation } = props;
  const ref = useRef<HTMLElement>(null);
  const opened = useRef(false);
  useLayoutEffect(() => {
    const html = document.documentElement.style.overflow, body = document.body.style.overflow;
    document.documentElement.style.overflow = document.body.style.overflow = "hidden";
    return () => {
      document.documentElement.style.overflow = html; document.body.style.overflow = body;
      if (opened.current && !document.querySelector('dialog[open]')) {
        document.querySelector<HTMLButtonElement>(".gallery-sidebar-toggle")?.focus({ preventScroll: true });
      }
    };
  }, []);
  useLayoutEffect(() => {
    if (!navigation.open) return;
    opened.current = true;
    const sidebar = ref.current;
    const first = sidebar?.querySelector<HTMLElement>('[aria-current="page"]') ?? sidebar?.querySelector<HTMLElement>(".sidebar-link");
    first?.focus({ preventScroll: true });
    const key = (event: KeyboardEvent) => {
      if (event.defaultPrevented) return;
      if (event.key === "Escape") { event.preventDefault(); navigation.close(); return; }
      if (event.key !== "Tab") return;
      const items = [...document.querySelectorAll<HTMLElement>('.gallery-sidebar-toggle, .topbar-brand a, #gallery-sidebar a[href], #gallery-sidebar button:not(:disabled)')]
        .filter(item => !item.closest('[inert]') && item.getClientRects().length && getComputedStyle(item).visibility === "visible");
      const active = document.activeElement;
      const index = items.indexOf(active as HTMLElement);
      // An overflowing task list can receive focus from the browser.
      if (index < 0 && sidebar?.contains(active)) return;
      if (index < 0 || (event.shiftKey ? index === 0 : index === items.length - 1)) {
        event.preventDefault(); items[event.shiftKey ? items.length - 1 : 0]?.focus({ preventScroll: true });
      }
    };
    document.addEventListener("keydown", key);
    return () => document.removeEventListener("keydown", key);
  }, [navigation.open, navigation.close]);
  const state = navigation.open ? "open" : navigation.mobileDragging ? "dragging" : "closing";
  return <div className="mobile-nav-layer" data-state={state} inert={!navigation.open} aria-hidden={!navigation.open}>
    <button className="mobile-nav-scrim" type="button" tabIndex={-1} aria-label="关闭图库导航" onClick={navigation.close} />
    <aside ref={ref} id="gallery-sidebar" className="sidebar mobile-sidebar" role="dialog" aria-label="图库导航">
      <SidebarContent {...props} />
    </aside>
  </div>;
}

export function Sidebar({ navigation, ...props }: SidebarProps) {
  if (navigation.compact) return navigation.mobileMounted ? <MobileSidebar navigation={navigation} {...props} /> : null;
  return <aside id="gallery-sidebar" className="sidebar desktop-sidebar" aria-label="图库导航"
    data-open={navigation.open} data-pinned={navigation.pinned} aria-hidden={!navigation.open} inert={!navigation.open}
    onPointerEnter={navigation.enter} onPointerLeave={navigation.leave} onFocus={navigation.cancel}>
    <SidebarContent navigation={navigation} {...props} />
  </aside>;
}
