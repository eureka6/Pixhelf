import logoMark from "./assets/pixhelf-mark.svg?inline";
import { BookImage, ImageIcon, Menu, MoreHorizontal, SidebarMenu, Search, Settings, Upload, UserRound } from "./icons";
import type { GallerySection } from "./galleryHistory";
import type { SidebarNavigation } from "./useSidebarNavigation";
import { ToolbarPopover } from "./ToolbarPopover";
import { imageFilterLabels } from "./GalleryFilters";
import { SearchDialog, type SearchDialogProps } from "./SearchDialog";
import { useSearchHistory } from "./useSearchHistory";
import { authentication } from "./auth";

export function HomeHeader({
  hidden, onReveal, searchOpen, onSearchOpenChange, onHome,
  menuOpen, onMenuOpenChange, onUpload, onSettings,
  onSelectionTarget, onAlbums, section, navigation, ...searchProps
}: SearchDialogProps & {
  navigation: SidebarNavigation;
  onAlbums: () => void;
  section: GallerySection;
  hidden: boolean;
  onReveal: () => void;
  searchOpen: boolean;
  onSearchOpenChange: (open: boolean) => void;
  onHome: () => void;
  menuOpen: boolean;
  onMenuOpenChange: (open: boolean) => void;
  onUpload: () => void;
  onSettings: () => void;
  onSelectionTarget: (element: HTMLDivElement | null) => void;
}) {
  const { compact } = navigation;
  const searchHistory = useSearchHistory();
  const filterCount = searchProps.filters ? imageFilterLabels(searchProps.filters, "", searchProps.categories).length : 0;

  const searchButton = (<button type="button" className={compact ? "mobile-tab search-toggle" : "icon-button search-toggle"} aria-label="搜索" title="搜索"
          aria-haspopup="dialog" aria-expanded={searchOpen} aria-controls="gallery-search-dialog"
          data-active={Boolean(searchProps.search || filterCount)} onClick={() => {
            onReveal(); navigation.closeTransient(); onMenuOpenChange(false); onSearchOpenChange(true);
          }}>
          <Search size={compact ? 19 : 21} />{compact && <span className="mobile-tab-label">搜索</span>}
          {Boolean(searchProps.search || filterCount) && <span className="search-active-dot" />}
        </button>);
  const actionsMenu = (<ToolbarPopover id="gallery-actions" open={menuOpen} autoDismiss
          onOpenChange={open => { onReveal(); if (open) navigation.closeTransient(); onMenuOpenChange(open); }}
          openLabel="更多操作" closeLabel="关闭菜单" panelLabel="首页操作" panelRole="menu"
          icon={<><MoreHorizontal size={compact ? 19 : 22} />{compact && <span className="mobile-tab-label">更多</span>}</>} rootClassName={compact ? "mobile-more" : "topbar-menu"}
          triggerClassName={compact ? "mobile-tab gallery-menu-toggle" : "gallery-menu-toggle"} panelClassName={compact ? "gallery-menu-panel mobile-more-panel" : "gallery-menu-panel"}>
          <div onKeyDown={event => {
            if (event.defaultPrevented || !["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
            event.preventDefault();
            const items = Array.from(event.currentTarget.querySelectorAll<HTMLElement>("[role=menuitem]"));
            const current = items.indexOf(document.activeElement as HTMLElement);
            const next = event.key === "Home" ? 0 : event.key === "End" ? items.length - 1
              : (current + (event.key === "ArrowDown" ? 1 : -1) + items.length) % items.length;
            items[next]?.focus();
          }}>
            {!authentication.guest && <>
              <button type="button" role="menuitem" aria-haspopup="dialog" onClick={() => { onMenuOpenChange(false); onUpload(); }}>
                <Upload size={18} /><span>上传图片和视频</span>
              </button>
              <button type="button" role="menuitem" aria-haspopup="dialog" onClick={() => { onMenuOpenChange(false); onSettings(); }}>
                <Settings size={18} /><span>设置</span>
              </button>
            </>}
            {authentication.guest && <a role="menuitem" href="/login"><UserRound size={18} /><span>管理员登录</span></a>}
          </div>
        </ToolbarPopover>);
  return <>
    <header className="topbar" data-hidden={hidden} onFocus={onReveal}>
      <button type="button" className="icon-button sidebar-toggle-button gallery-sidebar-toggle" aria-controls="gallery-sidebar"
        disabled={navigation.disabled && !menuOpen}
        aria-expanded={navigation.open} aria-pressed={compact ? undefined : navigation.pinned}
        aria-label={compact ? navigation.open ? "收起侧栏" : "展开侧栏" : navigation.pinned ? "收起侧栏" : "固定侧栏"}
        data-mode={compact ? "mobile" : navigation.pinned ? "pinned" : "automatic"}
        title={compact ? navigation.open ? "收起侧栏" : "展开侧栏" : navigation.pinned ? "收起侧栏" : "悬停展开，点击固定侧栏"}
        onPointerEnter={navigation.enter} onPointerLeave={navigation.leave}
        onClick={event => {
          onReveal(); onMenuOpenChange(false);
          navigation.toggle(event.detail === 0);
        }}>
        {compact ? <Menu size={22} /> : <SidebarMenu size={22} pinned={navigation.pinned} />}
      </button>
      <div className="topbar-brand" inert={hidden} aria-hidden={hidden}
        onPointerEnter={event => { if (navigation.open) navigation.enter(event); }} onPointerLeave={navigation.leave}>
        <a className="brand brand-lockup" href="/" aria-label="主页" title="主页" onClick={event => {
          if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
          event.preventDefault();
          onHome();
        }}>
          <img className="brand-mark" src={logoMark} width="32" height="32" alt="" />
          <span className="brand-name">Pixhelf</span>
        </a>
      </div>
      <div className="topbar-actions" role="toolbar" aria-label="首页工具" inert={hidden || navigation.mobileMounted} aria-hidden={hidden || navigation.mobileMounted}>
        {!compact && searchButton}
        {!compact && actionsMenu}
      </div>
    </header>
    <div className="bottom-dock" data-navigation-hidden={compact && hidden} data-menu-open={menuOpen}
      data-drawer-visible={navigation.mobileMounted} inert={navigation.mobileMounted} aria-hidden={navigation.mobileMounted} onFocus={onReveal}>
      <div className="bottom-selection" ref={onSelectionTarget} />
      {compact && <div className="mobile-navigation-slot" inert={hidden} aria-hidden={hidden}>
        <nav className="mobile-bottom-nav" aria-label="底部导航" onPointerDown={onReveal}>
          <button type="button" className="mobile-tab" aria-current={section === "library" ? "page" : undefined} onClick={onHome}><ImageIcon size={19} /><span className="mobile-tab-label">图库</span></button>
          <button type="button" className="mobile-tab" aria-current={section === "albums" ? "page" : undefined} onClick={onAlbums}><BookImage size={19} /><span className="mobile-tab-label">相册</span></button>
          {searchButton}{actionsMenu}
        </nav>
      </div>}
    </div>
    {searchOpen && <SearchDialog {...searchProps} history={searchHistory} onClose={() => onSearchOpenChange(false)} />}
  </>;
}
