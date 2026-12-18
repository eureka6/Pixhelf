import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { formatFileSize } from "./format";
import { Folder, LoaderCircle, RefreshCw, RotateCcw, Trash2 } from "./icons";
import { MANAGEMENT_CHANGED, MAX_SELECTION, useManagement } from "./management";
import { getTrashItems, type TrashItem } from "./api/management";
import { SelectionBar } from "./SelectionBar";
import { useSelectionKeyboard } from "./selection";
import { useModalDialog } from "./useModalDialog";

export function TrashView({ search, toolbarTarget }: { search: string; toolbarTarget: HTMLDivElement | null }) {
  const manager = useManagement();
  const [items, setItems] = useState<TrashItem[]>([]);
  const [skipped, setSkipped] = useState(0);
  const [canPurge, setCanPurge] = useState(false);
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [purge, setPurge] = useState<{ ids: string[]; name?: string } | null>(null);
  const requestRef = useRef<AbortController | null>(null);
  const load = useCallback(async () => {
    requestRef.current?.abort();
    const controller = new AbortController();
    requestRef.current = controller;
    setLoading(true); setError("");
    try {
      const { items, canPurge, skipped } = await getTrashItems(controller.signal);
      if (controller.signal.aborted) return;
      setItems(items);
      setSkipped(skipped ?? 0);
      setCanPurge(canPurge === true);
      const ids = new Set(items.map(item => item.id));
      setSelected(current => new Set([...current].filter(id => ids.has(id))));
    } catch (reason) { if (!controller.signal.aborted) setError(reason instanceof Error ? reason.message : "无法读取回收站"); }
    finally { if (!controller.signal.aborted) setLoading(false); }
  }, []);
  useEffect(() => {
    void load();
    const changed = () => void load();
    window.addEventListener(MANAGEMENT_CHANGED, changed);
    return () => { requestRef.current?.abort(); window.removeEventListener(MANAGEMENT_CHANGED, changed); };
  }, [load]);
  useEffect(() => setSelected(new Set()), [search]);
  const visible = useMemo(() => items.filter(item => `${item.name} ${item.originalPath}`.toLocaleLowerCase().includes(search.trim().toLocaleLowerCase())), [items, search]);
  const selectedBytes = items.filter(item => selected.has(item.id)).reduce((total, item) => total + item.size, 0);
  const clear = useCallback(() => setSelected(new Set()), []);
  const selectAll = useCallback(() => setSelected(new Set(visible.slice(0, MAX_SELECTION).map(item => item.id))), [visible]);
  useSelectionKeyboard(selected.size > 0, manager.busy, clear, selectAll);
  const apply = async (action: "restore" | "purge", ids: string[]) => {
    const verb = action === "restore" ? "恢复" : "彻底删除";
    try {
      const results = await manager.run(action, ids);
      const failed = results.filter(result => !result.ok);
      manager.notify(failed.length ? `已${verb} ${results.length - failed.length} 项，${failed.length} 项失败。${failed[0]?.error ?? ""}`
        : `已${verb} ${results.length} 项`, failed.length > 0);
      setSelected(current => {
        const next = new Set(current);
        for (const result of results) { if (result.ok) next.delete(result.id); else next.add(result.id); }
        return next;
      });
    } catch (reason) { manager.notify(reason instanceof Error ? reason.message : `${verb}失败`, true); }
    finally { if (action === "purge") setPurge(null); }
  };
  return <section className="trash-page" aria-labelledby="trash-title" aria-busy={loading}>
    <header className="management-page-heading"><h1 id="trash-title"><Trash2 size={23} />回收站</h1><span>恢复后回到原相册</span></header>
    {!loading && skipped > 0 && <p role="status">已跳过 {skipped} 条异常记录，文件仍保留在回收站目录，请检查存储。</p>}
    {error && <div className="error-banner" role="alert"><span>{error}</span><button type="button" aria-label="重新加载回收站" onClick={() => void load()}><RefreshCw size={17} /></button></div>}
    {loading ? <p className="trash-loading" role="status"><LoaderCircle className="spin" size={20} />正在读取回收站…</p> : visible.length ? <>
      <div className="trash-tools"><label><input type="checkbox" aria-label={visible.length > MAX_SELECTION ? `选择前 ${MAX_SELECTION} 项` : "选择回收站已显示项目"} disabled={manager.busy} checked={visible.slice(0, MAX_SELECTION).every(item => selected.has(item.id))} onChange={event => setSelected(new Set(event.currentTarget.checked ? visible.slice(0, MAX_SELECTION).map(item => item.id) : []))} />{visible.length > MAX_SELECTION ? `选择前 ${MAX_SELECTION} 项（共 ${visible.length} 项）` : "全选已显示项目"}</label></div>
      <ul className="trash-list">{visible.map(item => <li key={item.id} data-selected={selected.has(item.id)}>
        <input type="checkbox" aria-label={`选择 ${item.name}`} checked={selected.has(item.id)} disabled={manager.busy} onChange={() => setSelected(current => { const next = new Set(current); if (!next.delete(item.id) && next.size < MAX_SELECTION) next.add(item.id); return next; })} />
        {item.album ? <Folder size={23} /> : <Trash2 size={23} />}<div className="trash-item-copy"><strong>{item.name}</strong><span title={item.originalPath}>{item.originalPath}</span><small>{formatFileSize(item.size)} · {new Date(item.deletedAt).toLocaleString()}{item.album ? ` · 相册，${item.fileCount} 个文件` : item.fileCount > 1 ? ` · ${item.fileCount} 个配套文件` : ""}</small></div>
        <div className="trash-item-actions">
          <button type="button" disabled={manager.busy} aria-label={`恢复 ${item.name}`} onClick={() => void apply("restore", [item.id])}>
            <RotateCcw size={18} /><span>恢复</span>
          </button>
          {canPurge && <button type="button" disabled={manager.busy} data-destructive="true" aria-label={`彻底删除 ${item.name}`}
            onClick={() => setPurge({ ids: [item.id], name: item.name })}><Trash2 size={18} /><span>彻底删除</span></button>}
        </div>
      </li>)}</ul>
    </> : !error && !skipped && <div className="empty-state"><Trash2 size={30} /><strong>{search ? "没有匹配的回收站项目" : "回收站为空"}</strong><span>移入回收站的图片、视频和相册会显示在这里</span></div>}
    <SelectionBar target={toolbarTarget} count={selected.size} bytes={selectedBytes} label="所选回收站项目操作" busy={manager.busy} progress={manager.progress} onClear={clear}>
      <button type="button" disabled={manager.busy} onClick={() => void apply("restore", [...selected])}><RotateCcw size={18} /><span>恢复所选</span></button>
      {canPurge && <button type="button" className="selection-trash" title="彻底删除所选" aria-label="彻底删除所选" disabled={manager.busy}
        onClick={() => setPurge({ ids: [...selected] })}><Trash2 size={18} /><span>彻底删除</span></button>}
    </SelectionBar>
    {purge && <PurgeDialog count={purge.ids.length} name={purge.name} busy={manager.busy}
      onClose={() => setPurge(null)} onConfirm={() => void apply("purge", purge.ids)} />}
  </section>;
}

function PurgeDialog({ count, name, busy, onClose, onConfirm }: {
  count: number; name?: string; busy: boolean; onClose: () => void; onConfirm: () => void;
}) {
  const dialog = useModalDialog(onClose, { dismissible: !busy });
  return <dialog {...dialog} className="selection-dialog" aria-labelledby="trash-purge-title" aria-describedby="trash-purge-description" aria-busy={busy}>
    <header><h2 id="trash-purge-title">彻底删除</h2></header>
    <p id="trash-purge-description">即将彻底删除{name ? `「${name}」` : `所选 ${count} 项`}。删除后无法恢复。</p>
    <footer>
      <button type="button" disabled={busy} autoFocus onClick={onClose}>取消</button>
      <button type="button" className="selection-confirm" data-destructive="true" disabled={busy} onClick={onConfirm}>
        {busy ? "正在彻底删除…" : "彻底删除"}
      </button>
    </footer>
  </dialog>;
}
