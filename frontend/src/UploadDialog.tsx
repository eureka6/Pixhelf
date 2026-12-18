import { useRef, useState } from "react";
import type { UploadQueue } from "./app/useUploadQueue";
import { Check, ImageIcon, Play, Upload, X } from "./icons";
import type { Album } from "./types";
import { useModalDialog } from "./useModalDialog";
import { UPLOAD_ACCEPT, uploadLimit } from "./uploadFiles";

const FILES_PER_PAGE = 60;

export function UploadDialog({ albums, queue, onClose, onFinish }: {
  albums: Album[]; queue: UploadQueue; onClose: () => void; onFinish: () => void;
}) {
  const { items, error, destination, pending, reading, done, failed } = queue;
  const [dragging, setDragging] = useState(false);
  const [page, setPage] = useState(0);
  const working = pending || reading;
  const input = useRef<HTMLInputElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const dialog = useModalDialog(onClose, {
    fallbackFocus: () => document.querySelector<HTMLButtonElement>(".gallery-menu-toggle") });
  const waiting = items.length - done;
  const pageCount = Math.ceil(items.length / FILES_PER_PAGE);
  const currentPage = Math.min(page, Math.max(0, pageCount - 1));
  const pageStart = currentPage * FILES_PER_PAGE;
  const showPage = (next: number) => {
    setPage(next);
    content.current?.scrollTo(0, 0);
  };
  return <dialog {...dialog} className="settings-dialog upload-dialog" aria-labelledby="upload-title" aria-busy={working}
    onDragOver={event => {
      if (!event.dataTransfer.types.includes("Files")) return;
      event.preventDefault();
      event.dataTransfer.dropEffect = working ? "none" : "copy";
      setDragging(!working);
    }}
    onDragLeave={event => {
      if (!(event.relatedTarget instanceof Node && event.currentTarget.contains(event.relatedTarget))) setDragging(false);
    }}
    onDrop={event => {
      if (!event.dataTransfer.types.includes("Files")) return;
      event.preventDefault();
      setDragging(false);
      void queue.addDrop(event.dataTransfer);
    }}>
    <header className="settings-header"><h2 id="upload-title"><Upload size={19} />上传图片和视频</h2>
      <button type="button" className="icon-button" aria-label="关闭上传" onClick={onClose} autoFocus><X size={20} /></button></header>
    <div className="upload-content" ref={content}>
      <label className="upload-destination">上传到<select value={destination} disabled={working || done > 0} onChange={event => queue.setDestination(event.currentTarget.value)}>
        <option value="">图库根目录</option>
        {destination && !albums.some(album => album.path === destination) && <option value={destination}>{destination}</option>}
        {albums.map(album => <option key={album.path} value={album.path}>{album.path}</option>)}
      </select></label>
      <input ref={input} type="file" accept={UPLOAD_ACCEPT} multiple hidden disabled={working} onChange={event => {
        if (event.currentTarget.files) queue.choose(event.currentTarget.files);
        event.currentTarget.value = "";
      }} />
      <button type="button" className="upload-dropzone" data-dragging={dragging} disabled={working} onClick={() => input.current?.click()}>
        <Upload size={28} strokeWidth={1.5} /><strong>选择图片或视频，也可拖入文件夹</strong>
        <small>图片每张最大 50 MB · 视频每个最大 1 GB</small>
      </button>
      {error && <p className="upload-error" role="alert">{error}</p>}
      {items.length > 0 && <ul className="upload-list">{items.slice(pageStart, pageStart + FILES_PER_PAGE).map((item, pageIndex) => {
        const index = pageStart + pageIndex;
        const path = item.folder ? `${item.folder}/${item.file.name}` : item.file.name;
        return <li key={`${path}-${index}`}>
          <span className="upload-file-icon">{uploadLimit(item.file.name)?.kind === "video" ? <Play size={18} /> : <ImageIcon size={18} />}</span>
          <div className="upload-file-copy"><strong title={path}>{path}</strong>
            <small data-error={item.status === "error"}>{item.status === "error" ? item.error : item.status === "done"
              ? item.savedName && item.savedName !== item.file.name ? `已上传 · 已保存为 ${item.savedName}` : "已上传" : item.status === "uploading"
              ? item.progress === 100 ? "正在保存到图库…" : `正在上传 ${item.progress}%` : `${(item.file.size / 1024 / 1024).toFixed(1)} MB · 等待上传`}</small>
            {item.status === "uploading" && <progress max={100} value={item.progress} aria-label={`${path} 上传进度`} />}
          </div>
          {item.status === "done" ? <Check className="upload-complete" size={18} /> : item.status === "uploading" ? <button type="button" className="icon-button" title="取消当前文件，继续后续上传" aria-label={`取消上传 ${path}`} onClick={queue.skipCurrent}><X size={16} /></button> : <button type="button" className="icon-button" disabled={working} aria-label={`移除 ${path}`} onClick={() => queue.remove(index)}><X size={16} /></button>}
        </li>;
      })}</ul>}
    </div>
    {pageCount > 1 && <nav className="upload-pages" aria-label="上传列表分页">
      <button type="button" className="settings-secondary" disabled={currentPage === 0} onClick={() => showPage(currentPage - 1)}>上一页</button>
      <span>第 {currentPage + 1} / {pageCount} 页</span>
      <button type="button" className="settings-secondary" disabled={currentPage + 1 === pageCount} onClick={() => showPage(currentPage + 1)}>下一页</button>
    </nav>}
    <footer className="search-dialog-footer"><p className="upload-status" role="status">{reading ? "正在读取拖入的内容…" : items.length
      ? queue.started ? `已上传 ${done} / ${items.length} 个文件` : `已选择 ${items.length} 个文件` : ""}</p>
      {pending ? <button type="button" className="dialog-primary" onClick={onClose}>转到后台</button>
        : done > 0 && !waiting ? <button type="button" className="dialog-primary" disabled={reading} onClick={onFinish}>完成<Check size={17} /></button>
        : <button type="button" className="dialog-primary" disabled={working || !waiting} onClick={() => void queue.start()}>{failed ? "重试失败项" : "开始上传"}</button>}
    </footer>
  </dialog>;
}
