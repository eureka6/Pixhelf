import { forwardRef, useCallback, useEffect, useImperativeHandle, useLayoutEffect, useMemo, useRef, useState } from "react";
import { formatFileSize } from "./format";
import type { Album } from "./types";
import { authentication } from "./auth";
import { BookImage, Check, Download, FolderInput, Heart, Share, Trash2, X } from "./icons";
import { MAX_SELECTION, MANAGEMENT_CHANGED, managementRequest, useManagement, type ManagementAction } from "./management";
import { SelectionBar } from "./SelectionBar";
import { ContextMenu, type MenuPoint } from "./SelectionMenu";
import { DirectoryTree } from "./DirectoryTree";
import { useModalDialog } from "./useModalDialog";
import { CARD_MENU_EVENT, useCardInteraction, type CardMenuRequest } from "./cardInteraction";
import { useSelectionGestures } from "./selectionGestures";
import { useSelectionKeyboard } from "./selection";

export type AlbumsHandle = { clearSelection: () => void };
export const Albums = forwardRef<AlbumsHandle, {
  albums: Album[] | undefined; search: string; toolbarTarget: HTMLDivElement | null; onOpen: (path: string) => void; title?: string;
  onSelectionChange?: (ids: ReadonlySet<string>) => void;
}>(function Albums({ albums, search, toolbarTarget, onOpen, title = "相册", onSelectionChange }, ref) {
  const manager = useManagement();
  const [ids, setIds] = useState<ReadonlySet<string>>(new Set());
  const [menu, setMenu] = useState<{ album: Album; point: MenuPoint } | null>(null);
  const [dialog, setDialog] = useState<{ kind: "move" | "trash" | "rename" | "download"; ids: string[] } | null>(null);
  const visible = useMemo(() => albums?.filter(album => `${album.name}\n${album.path}`.toLocaleLowerCase().includes(search.trim().toLocaleLowerCase())) ?? [], [albums, search]);
  const grid = useRef<HTMLDivElement>(null), marquee = useRef<HTMLDivElement>(null);
  const [rects, setRects] = useState<{ id: string; left: number; top: number; width: number; height: number }[]>([]);
  const closeMenu = useCallback(() => setMenu(null), []);
  const clear = useCallback(() => setIds(new Set()), []);
  useImperativeHandle(ref, () => ({ clearSelection: clear }), [clear]);
  useLayoutEffect(() => { onSelectionChange?.(ids); }, [ids, onSelectionChange]);
  useEffect(() => {
    const paths = new Set(visible.map(album => album.path));
    setIds(current => {
      const next = new Set([...current].filter(path => paths.has(path)));
      return next.size === current.size ? current : next;
    });
  }, [visible]);
  const selectAll = useCallback(() => setIds(new Set(visible.slice(0, MAX_SELECTION).map(album => album.path))), [visible]);
  const toggle = (path: string) => setIds(current => {
    const next = new Set(current); if (!next.delete(path) && next.size < MAX_SELECTION) next.add(path); return next;
  });
  useSelectionKeyboard(ids.size > 0, manager.busy, clear, selectAll);
  useCardInteraction(grid, !authentication.guest);
  useLayoutEffect(() => {
    const element = grid.current;
    if (!element) return;
    const measure = () => { const bounds = element.getBoundingClientRect();
      setRects([...element.querySelectorAll<HTMLElement>(".album-card")].map(card => { const r = card.getBoundingClientRect();
        return { id: card.dataset.albumPath!, left: r.left - bounds.left, top: r.top - bounds.top, width: r.width, height: r.height }; })); };
    measure(); const resize = new ResizeObserver(measure); resize.observe(element); return () => resize.disconnect();
  }, [visible]);
  useSelectionGestures(grid, marquee, rects, authentication.guest ? undefined : {
    active: ids.size > 0, ids, favoriteIds: manager.favoriteAlbums, disabled: manager.busy || Boolean(dialog),
    toggle: path => toggle(path), change: setIds, selectAll, clear,
  }, true);
  useEffect(() => {
    const element = grid.current;
    if (!element) return;
    const show = (event: Event) => {
      if (authentication.guest || manager.busy) return;
      const card = (event.target as Element).closest<HTMLElement>(".album-card");
      const album = visible.find(album => album.path === card?.dataset.albumPath);
      if (!album || !card) return;
      const request = (event as CustomEvent<CardMenuRequest>).detail;
      const bounds = card.getBoundingClientRect();
      setMenu({ album, point: request.point ?? { x: bounds.left + 16, y: bounds.top + 16 } });
    };
    element.addEventListener(CARD_MENU_EVENT, show, true); return () => element.removeEventListener(CARD_MENU_EVENT, show, true);
  }, [visible, manager.busy]);
  const run = async (action: ManagementAction, selected: string[], options: { favorite?: boolean; destination?: string } = {}) => {
    try {
      const results = await manager.run(action, selected, { ...options, kind: "albums" });
      const failed = results.filter(item => !item.ok);
      manager.notify(failed.length ? failed.map(item => item.error).join("；") : `已处理 ${results.length} 个相册`, failed.length > 0);
      if (failed.length) setIds(new Set(failed.map(item => item.id)));
      else if (action !== "favorite") clear();
      setDialog(null);
    } catch (error) { manager.notify(error instanceof Error ? error.message : "操作失败", true); }
  };
  const favorite = ids.size > 0 && [...ids].every(path => manager.favoriteAlbums.has(path));
  const mutable = [...ids].every(path => !path.startsWith("@openlist/"));
  const download = (selected: string[]) => setDialog({ kind: "download", ids: selected });
  const menuIds = menu ? ids.has(menu.album.path) && ids.size > 1 ? [...ids] : [menu.album.path] : [];
  const choose = (fn: () => void) => { closeMenu(); fn(); };
  return <section className="albums-page" aria-labelledby="albums-title">
    <header className="albums-heading"><h1 id="albums-title">{title}</h1>{albums && <span>{visible.length} 个相册</span>}</header>
    <div ref={grid} className="albums-grid" data-selecting={ids.size > 0} data-selection-enabled={!authentication.guest}>
      {visible.map(album => {
        const covers = [...new Set([album.cover, ...(album.previews ?? [])].filter((id): id is string => Boolean(id)))].slice(0, 3);
        return <article className="album-card" key={album.path} data-album-path={album.path} data-selected={ids.has(album.path)}>
          <a className="album-card-open" href={`/?view=albums&album=${encodeURIComponent(album.path)}`} draggable={false} aria-label={`打开相册 ${album.name}`} onClick={event => {
            if (event.button || event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return;
            event.preventDefault(); if (ids.size) toggle(album.path); else onOpen(album.path);
          }}>
            <div className="album-cover"><BookImage size={42} strokeWidth={1.2} />{covers.map((id, layer) => <div className="album-cover-sheet" data-layer={layer} key={id}><img src={`/api/images/${encodeURIComponent(id)}/thumbnail`} alt="" loading="lazy" decoding="async" draggable={false} /></div>)}</div>
            <div className="album-caption"><h2 className="album-name" title={album.name}>{album.name}</h2><div className="album-markers">{manager.favoriteAlbums.has(album.path) && <span aria-label="已收藏相册"><Heart size={13} fill="currentColor" /></span>}{manager.privateAlbums.has(album.path) && <span title="未分享">私密</span>}</div><span className="album-size">{album.count}</span></div>
          </a>
          <div className="album-path" title={album.path}><span>{album.path.startsWith("@openlist/") ? `外部存储 · /${album.path.split("/").slice(2).join("/")}` : album.path}</span></div>
          {!authentication.guest && <button type="button" className="photo-card-select album-select" role="checkbox" aria-checked={ids.has(album.path)} aria-label={`选择相册 ${album.name}`} disabled={manager.busy} onClick={() => toggle(album.path)}><Check size={15} /></button>}
        </article>;
      })}
      <div ref={marquee} className="gallery-selection-marquee" hidden aria-hidden="true" />
    </div>
    {!visible.length && <div className="empty-state"><BookImage size={32} /><strong>{albums ? search ? "没有找到相册" : "暂无相册" : "正在读取相册…"}</strong></div>}
    <SelectionBar target={toolbarTarget} count={ids.size} unit="个相册" label="所选相册操作" busy={manager.busy} progress={manager.progress} onClear={clear}>
      <button type="button" disabled={manager.busy} onClick={() => download([...ids])}><Download size={18} /><span>下载</span></button>
      <button type="button" disabled={manager.busy || !manager.ready} aria-label={favorite ? "取消收藏所选相册" : "收藏所选相册"} onClick={() => void run("favorite", [...ids], { favorite: !favorite })}><Heart size={18} fill={favorite ? "currentColor" : "none"} /><span>{favorite ? "取消收藏" : "收藏"}</span></button>
      <button type="button" disabled={manager.busy || !mutable} onClick={() => setDialog({ kind: "move", ids: [...ids] })}><FolderInput size={18} /><span>移动</span></button>
      <button type="button" disabled={manager.busy || !mutable} onClick={() => setDialog({ kind: "trash", ids: [...ids] })}><Trash2 size={18} /><span>删除</span></button>
    </SelectionBar>
    {menu && <ContextMenu point={menu.point} onClose={closeMenu} label="相册操作">
      <button type="button" role="menuitem" onClick={() => choose(() => toggle(menu.album.path))}><Check size={17} />{ids.has(menu.album.path) ? "取消选择" : "选择相册"}</button>
      <button type="button" role="menuitem" onClick={() => choose(selectAll)}>全选已加载</button>
      <button type="button" role="menuitem" disabled={manager.busy} onClick={() => choose(() => download(menuIds))}><Download size={17} />下载相册</button>
      <button type="button" role="menuitem" disabled={manager.busy || !manager.ready} onClick={() => choose(() => void run("favorite", menuIds, { favorite: !menuIds.every(path => manager.favoriteAlbums.has(path)) }))}><Heart size={17} />{menuIds.every(path => manager.favoriteAlbums.has(path)) ? "取消收藏" : "收藏相册"}</button>
      {menuIds.length === 1 && <button type="button" role="menuitemcheckbox" aria-checked={!manager.privateAlbums.has(menu.album.path)} disabled={manager.busy} onClick={() => choose(() => {
        void managementRequest("/sharing", { path: menu.album.path, shared: manager.privateAlbums.has(menu.album.path) }).then(() => manager.refresh()).catch(error => manager.notify(error.message, true));
      })}><Share size={17} />访客分享（仅本相册）</button>}
      <button type="button" role="menuitem" disabled={manager.busy || menuIds.some(path => path.startsWith("@openlist/"))} onClick={() => choose(() => setDialog({ kind: "move", ids: menuIds }))}><FolderInput size={17} />移动</button>
      {menuIds.length === 1 && <button type="button" role="menuitem" disabled={manager.busy || menu.album.path.startsWith("@openlist/")} onClick={() => choose(() => setDialog({ kind: "rename", ids: menuIds }))}>重命名</button>}
      <button type="button" role="menuitem" disabled={manager.busy || menuIds.some(path => path.startsWith("@openlist/"))} onClick={() => choose(() => setDialog({ kind: "trash", ids: menuIds }))}><Trash2 size={17} />删除</button>
    </ContextMenu>}
    {dialog && <AlbumDialog {...dialog} busy={manager.busy} onClose={() => setDialog(null)} onConfirm={async value => {
      if (dialog.kind === "download") {
        await manager.download(dialog.ids, "albums");
        setDialog(null);
      } else if (dialog.kind === "rename") {
        await managementRequest("/directories", { action: "rename", path: dialog.ids[0], name: value });
        window.dispatchEvent(new CustomEvent(MANAGEMENT_CHANGED, { detail: "rename" })); setDialog(null); clear();
      } else await run(dialog.kind, dialog.ids, dialog.kind === "move" ? { destination: value } : {});
    }} />}
  </section>;
});
function AlbumDialog({ kind, ids, busy, onClose, onConfirm }: { kind: "move" | "trash" | "rename" | "download"; ids: string[]; busy: boolean; onClose: () => void; onConfirm: (value: string) => Promise<void> }) {
  const [value, setValue] = useState<string | null>(kind === "rename" ? ids[0].split("/").pop() ?? "" : null);
  const [pending, setPending] = useState(false), [error, setError] = useState("");
  const dialog = useModalDialog(onClose, { dismissible: !busy && !pending });
  const [scope, setScope] = useState<{ folders: number; media: number; other: number; bytes: number } | null>(null);
  useEffect(() => {
    const controller = new AbortController();
    managementRequest("/album-scope", { kind: "albums", ids }, controller.signal).then(result => {
      const counts = result as NonNullable<typeof scope>;
      if (![counts.folders, counts.media, counts.other, counts.bytes].every(n => Number.isSafeInteger(n) && n >= 0))
        throw new Error("无法确认相册内容，请刷新后重试");
      if (!controller.signal.aborted) setScope(counts);
    }).catch(reason => { if (!controller.signal.aborted) setError(reason.message); });
    return () => controller.abort();
  }, [ids]);
  const label = kind === "download" ? "下载相册" : kind === "move" ? "移动到目录" : kind === "rename" ? "重命名" : "移入回收站";
  return <dialog {...dialog} className="selection-dialog" aria-labelledby="album-dialog-title"><header><h2 id="album-dialog-title">{label}</h2><button type="button" aria-label="关闭管理对话框" disabled={busy || pending} onClick={onClose}><X size={20} /></button></header>
    <form onSubmit={event => { event.preventDefault(); if (busy || pending || !scope) return; setPending(true); setError(""); void onConfirm(value ?? "").catch(reason => setError(reason.message)).finally(() => setPending(false)); }}>
      <p className="selection-summary" role="status">{scope
        ? `包含 ${scope.folders} 个下级目录、${scope.media} 个媒体文件、${scope.other} 个其他文件，共 ${formatFileSize(scope.bytes)}。`
        : error ? "" : "正在统计相册内容…"}</p>
      {kind === "download" ? <p>将打包所选相册及其下级目录中的所有文件。</p> : kind === "move" ? <DirectoryTree value={value} onChange={setValue} disabled={busy || pending} exclude={ids} label="目标目录" /> : kind === "rename" ? <label className="settings-field">目录名称<input aria-label="目录名称" required value={value ?? ""} onChange={event => setValue(event.currentTarget.value)} maxLength={240} autoFocus /></label> : <p>所选相册、下级目录及其中的所有文件都会移入回收站。</p>}
      {error && <p role="alert">{error}</p>}<footer><button type="button" disabled={busy || pending} onClick={onClose}>取消</button><button type="submit" className="selection-confirm" disabled={!scope || busy || pending || (kind === "move" && value === null)}>{busy || pending ? "处理中…" : label}</button></footer>
    </form>
  </dialog>;
}
