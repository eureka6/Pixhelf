import { useEffect, useRef, useState } from "react";
import { storageApi, type StorageConfig, type StorageConfigInput, type SyncStatus } from "./api/storage";
import { startVisiblePolling } from "./app/visiblePolling";
import { MANAGEMENT_CHANGED } from "./management";
import { Cloud, RefreshCw } from "./icons";
const emptyConfig: StorageConfig = { configured: false, name: "OpenList", url: "", rootPath: "/", authMode: "password", username: "", hasSecret: false, hasDirectoryPassword: false };
const emptyStatus: SyncStatus = { running: false, scanned: 0, ready: 0, failed: 0, cached: 0 };
export function CloudSettings({ onPendingChange }: { onPendingChange: (pending: boolean) => void }) {
  const [config, setConfig] = useState(emptyConfig);
  const [input, setInput] = useState<StorageConfigInput>({ ...emptyConfig, secret: "" });
  const [status, setStatus] = useState(emptyStatus);
  const [loaded, setLoaded] = useState(false);
  const [dirty, setDirty] = useState(false);
  const [pending, setPending] = useState(false);
  const [clearDirectory, setClearDirectory] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const lifecycle = useRef(new AbortController());
  const running = useRef(false), busy = useRef(false);
  const reload = () => window.dispatchEvent(new CustomEvent(MANAGEMENT_CHANGED, { detail: "storage" }));
  const apply = (next: StorageConfig) => {
    setConfig(next); setInput({ name: next.name, url: next.url, rootPath: next.rootPath,
      authMode: next.authMode, username: next.username, secret: "" });
    setDirty(false); setClearDirectory(false); setLoaded(true);
  };
  useEffect(() => {
    const controller = lifecycle.current;
    void storageApi.config(controller.signal).then(apply).catch(reason => {
      if (!controller.signal.aborted) setError(reason.message);
    });
    const polling = startVisiblePolling(async signal => {
      const next = await storageApi.status(signal);
      if (signal.aborted) return 3000;
      if (running.current && !next.running) reload();
      running.current = next.running; setStatus(next);
      return next.running ? 1000 : 5000;
    }, 0);
    return () => { controller.abort(); polling(); };
  }, []);
  const update = (patch: Partial<StorageConfigInput>) => {
    setInput(current => ({ ...current, ...patch })); setDirty(true); setError(""); setNotice("");
  };
  const run = async (action: "save" | "test" | "sync" | "cancel" | "disconnect") => {
    if (busy.current) return;
    busy.current = true; setPending(true); onPendingChange(true); setError(""); setNotice("");
    const signal = lifecycle.current.signal;
    const body = { ...input, directoryPassword: clearDirectory ? "" : input.directoryPassword || undefined };
    try {
      if (action === "test") { await storageApi.test(body, signal); setNotice("连接正常，可以同步预览。"); }
      if (action === "save") { apply(await storageApi.save(body, signal)); setStatus(await storageApi.sync(signal)); running.current = true; reload(); }
      if (action === "sync") { setStatus(await storageApi.sync(signal)); running.current = true; }
      if (action === "cancel") { await storageApi.cancel(signal); setStatus(await storageApi.status(signal)); }
      if (action === "disconnect") { await storageApi.disconnect(signal); apply(await storageApi.config(signal));
        setStatus(emptyStatus); setNotice("已断开连接，服务器上的预览缓存已保留。"); reload(); }
    } catch (reason) { if (!signal.aborted) setError(reason instanceof Error ? reason.message : "操作失败，请重试"); }
    finally { busy.current = false; if (!signal.aborted) { setPending(false); onPendingChange(false); } }
  };
  return <>
    <h3 id="cloud-settings-title">OpenList 云存储</h3>
    <p className="settings-description">预览图保存在本服务器。打开照片后自动加载云端原图，与本地图片一样浏览和下载。</p>
    <form className="cloud-settings-form" onSubmit={event => { event.preventDefault(); void run("save"); }}>
      <fieldset disabled={!loaded || pending || status.running}>
        {([['name', '连接名称', 'OpenList'], ['url', '服务地址', 'https://files.example.com'], ['rootPath', '图片根目录', '/照片']] as const).map(([key, label, placeholder]) =>
          <div className="settings-field" key={key}><label htmlFor={`cloud-${key === 'rootPath' ? 'root' : key}`}>{label}</label>
            <input id={`cloud-${key === 'rootPath' ? 'root' : key}`} type={key === "url" ? "url" : "text"} value={input[key]} placeholder={placeholder} required autoComplete="off" onChange={event => update({ [key]: event.currentTarget.value })} /></div>)}
        <div className="settings-field"><label htmlFor="cloud-auth">认证方式</label><select id="cloud-auth" value={input.authMode} onChange={event => update({ authMode: event.currentTarget.value as StorageConfigInput["authMode"], secret: "" })}>
          <option value="password">用户名与密码</option><option value="token">认证令牌</option></select></div>
        {input.authMode === "password" && <div className="settings-field"><label htmlFor="cloud-username">用户名</label><input id="cloud-username" required value={input.username} autoComplete="off" onChange={event => update({ username: event.currentTarget.value })} /></div>}
        <div className="settings-field"><label htmlFor="cloud-secret">{input.authMode === "token" ? "认证令牌" : "密码"}</label><input id="cloud-secret" type="password" autoComplete="new-password" value={input.secret} placeholder={config.hasSecret ? "已保存，留空保留" : "填写密码或令牌"} onChange={event => update({ secret: event.currentTarget.value })} /></div>
        <div className="settings-field"><label htmlFor="cloud-directory-password">目录密码（可选）</label><input id="cloud-directory-password" type="password" autoComplete="new-password" value={input.directoryPassword ?? ""} disabled={clearDirectory} placeholder={config.hasDirectoryPassword ? "已保存，留空保留" : "无目录密码时留空"} onChange={event => update({ directoryPassword: event.currentTarget.value })} />
          {config.hasDirectoryPassword && <label className="cloud-clear-password"><input type="checkbox" checked={clearDirectory} onChange={event => { setClearDirectory(event.currentTarget.checked); setDirty(true); }} />清除已保存的目录密码</label>}</div>
        <div className="cloud-settings-actions"><button type="button" className="cloud-secondary-button" onClick={() => void run("test")}>测试连接</button><button type="submit" className="login-submit">{pending ? "处理中…" : "保存并同步"}</button></div>
      </fieldset>
    </form>
    {config.configured && <section className="cloud-sync-status" aria-label="预览同步" aria-live="polite" aria-busy={status.running}>
      <strong><Cloud size={17} />已缓存 {status.cached} 张云端图片</strong>
      <p className="settings-description">{status.running ? `正在准备预览：已发现 ${status.scanned} 张，完成 ${status.ready} 张，失败 ${status.failed} 张。可关闭设置，后台会继续。` : status.scanned ? `本次处理 ${status.scanned} 张，完成 ${status.ready} 张，失败 ${status.failed} 张。` : "同步根目录及子目录中的照片；没有缩略图时会临时读取原图生成预览，原图随后删除。"}</p>
      {status.error && <p className="cloud-settings-error" role="status">{status.error}</p>}
      <div className="cloud-settings-actions">{status.running
        ? <button type="button" className="cloud-secondary-button" disabled={pending} onClick={() => void run("cancel")}>停止同步</button>
        : <><button type="button" className="cloud-secondary-button" disabled={pending || dirty} onClick={() => void run("sync")}><RefreshCw size={14} />同步预览</button><button type="button" className="cloud-disconnect" disabled={pending} onClick={() => void run("disconnect")}>断开连接</button></>}</div>
    </section>}
    {error && <p className="cloud-settings-error" role="alert">{error}</p>}{notice && <p className="cloud-settings-notice" role="status">{notice}</p>}
  </>;
}
