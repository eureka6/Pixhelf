import { useEffect, useRef, useState } from "react";
import { storageApi, type StorageConfig, type StorageConfigInput, type StorageProvider, type SyncStatus } from "./api/storage";
import { startVisiblePolling } from "./app/visiblePolling";
import { MANAGEMENT_CHANGED } from "./management";
import { Cloud, RefreshCw } from "./icons";
const defaults = { provider: "openlist", name: "OpenList", url: "", rootPath: "/", authMode: "password", username: "" } as const;
const emptyConfig: StorageConfig = { ...defaults, configured: false, hasSecret: false, hasDirectoryPassword: false };
const emptyStatus: SyncStatus = { running: false, scanned: 0, ready: 0, failed: 0, cached: 0 };
const providerNames: Record<StorageProvider, string> = { openlist: "OpenList", webdav: "WebDAV" };
export function CloudSettings({ onPendingChange }: { onPendingChange: (pending: boolean) => void }) {
  const [config, setConfig] = useState(emptyConfig);
  const [input, setInput] = useState<StorageConfigInput>({ ...defaults, secret: "" });
  const [status, setStatus] = useState(emptyStatus);
  const [loaded, setLoaded] = useState(false);
  const [dirty, setDirty] = useState(false);
  const [pending, setPending] = useState(false);
  const [clearDirectory, setClearDirectory] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [connectionResult, setConnectionResult] = useState<{ message: string; failed: boolean } | null>(null);
  const lifecycle = useRef(new AbortController());
  const running = useRef(false), busy = useRef(false);
  const reload = () => window.dispatchEvent(new CustomEvent(MANAGEMENT_CHANGED, { detail: "storage" }));
  const apply = (next: StorageConfig) => {
    setConfig(next); setInput({ provider: next.provider ?? "openlist", name: next.name, url: next.url, rootPath: next.rootPath,
      authMode: next.authMode, username: next.username, secret: "" });
    setDirty(false); setClearDirectory(false); setLoaded(true);
  };
  useEffect(() => {
    const controller = new AbortController();
    lifecycle.current = controller;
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
    setConnectionResult(null);
  };
  const changeProvider = (provider: StorageProvider) => {
    const name = input.name === providerNames[input.provider] ? providerNames[provider] : input.name;
    setClearDirectory(false);
    update({ provider, name, authMode: "password", username: "", secret: "", directoryPassword: undefined });
  };
  const isOpenList = (input.provider ?? "openlist") === "openlist";
  const sameConnection = (config.provider ?? "openlist") === input.provider
    && config.authMode === input.authMode && config.username === input.username.trim()
    && config.url.replace(/\/+$/, "") === input.url.trim().replace(/\/+$/, "");
  const clearSavedDirectory = sameConnection && clearDirectory;
  const run = async (action: "save" | "test" | "sync" | "cancel" | "disconnect") => {
    if (busy.current) return;
    busy.current = true; setPending(true); onPendingChange(true); setError(""); setNotice("");
    setConnectionResult(null);
    const signal = lifecycle.current.signal;
    const body = { ...input, directoryPassword: isOpenList ? (clearSavedDirectory ? "" : input.directoryPassword || undefined) : undefined };
    try {
      if (action === "test") {
        await storageApi.test(body, signal);
        setConnectionResult({ message: "连接正常，可以同步预览。", failed: false });
      }
      if (action === "save") { apply(await storageApi.save(body, signal)); setStatus(await storageApi.sync(signal)); running.current = true; reload(); }
      if (action === "sync") { setStatus(await storageApi.sync(signal)); running.current = true; }
      if (action === "cancel") { await storageApi.cancel(signal); setStatus(await storageApi.status(signal)); }
      if (action === "disconnect") { await storageApi.disconnect(signal); apply(await storageApi.config(signal));
        setStatus(emptyStatus); setNotice("已断开连接，服务器上的预览缓存已保留。"); reload(); }
    } catch (reason) {
      if (signal.aborted) return;
      const message = reason instanceof Error ? reason.message : "操作失败，请重试";
      if (action === "test") setConnectionResult({ message, failed: true });
      else setError(message);
    }
    finally { busy.current = false; if (!signal.aborted) { setPending(false); onPendingChange(false); } }
  };
  return <>
    <h3 id="cloud-settings-title">外部存储</h3>
    <p className="settings-description">预览图保存在本服务器。打开照片后自动加载云端原图，与本地图片一样浏览和下载。</p>
    <form className="cloud-settings-form" onSubmit={event => { event.preventDefault(); void run("save"); }}>
      <fieldset disabled={!loaded || pending || status.running}>
        <div className="settings-field">
          <label htmlFor="cloud-provider">存储类型</label>
          <select id="cloud-provider" value={input.provider} onChange={event => changeProvider(event.currentTarget.value as StorageProvider)}>
            <option value="openlist">OpenList</option>
            <option value="webdav">通用 WebDAV</option>
          </select>
        </div>
        <div className="settings-field"><label htmlFor="cloud-name">连接名称</label>
          <input id="cloud-name" value={input.name} placeholder={providerNames[input.provider]} required autoComplete="off" onChange={event => update({ name: event.currentTarget.value })} />
        </div>
        <div className="settings-field"><label htmlFor="cloud-url">服务地址</label>
          <input id="cloud-url" type="url" value={input.url} placeholder={isOpenList ? "https://files.example.com" : "https://files.example.com/dav/"} aria-describedby="cloud-url-help" required autoComplete="off" onChange={event => update({ url: event.currentTarget.value })} />
          <p className="auth-hint" id="cloud-url-help">{isOpenList ? "默认使用 OpenList 网页地址，末尾不带 /dav。" : "填写完整的 WebDAV 服务地址，例如 https://files.example.com/dav/。"}</p>
        </div>
        <div className="settings-field"><label htmlFor="cloud-root">图片根目录</label>
          <input id="cloud-root" value={input.rootPath} placeholder="/照片" required autoComplete="off" onChange={event => update({ rootPath: event.currentTarget.value })} />
        </div>
        <div className="settings-field"><label htmlFor="cloud-auth">认证方式</label><select id="cloud-auth" value={input.authMode} onChange={event => update({ authMode: event.currentTarget.value as StorageConfigInput["authMode"], secret: "" })}>
          <option value="password">用户名与密码</option>
          {isOpenList ? <option value="token">认证令牌</option> : <option value="anonymous">匿名访问</option>}
        </select></div>
        {input.authMode === "password" && <div className="settings-field"><label htmlFor="cloud-username">用户名</label><input id="cloud-username" required value={input.username} autoComplete="off" onChange={event => update({ username: event.currentTarget.value })} /></div>}
        {input.authMode !== "anonymous" && <div className="settings-field"><label htmlFor="cloud-secret">{input.authMode === "token" ? "认证令牌" : "密码"}</label><input id="cloud-secret" type="password" autoComplete="new-password" value={input.secret} placeholder={sameConnection && config.hasSecret ? "已保存，留空保留" : input.authMode === "token" ? "填写认证令牌" : "填写密码"} onChange={event => update({ secret: event.currentTarget.value })} /></div>}
        {isOpenList && <div className="settings-field"><label htmlFor="cloud-directory-password">目录密码（可选）</label><input id="cloud-directory-password" type="password" autoComplete="new-password" value={input.directoryPassword ?? ""} disabled={clearSavedDirectory} placeholder={sameConnection && config.hasDirectoryPassword ? "已保存，留空保留" : "无目录密码时留空"} onChange={event => update({ directoryPassword: event.currentTarget.value })} />
          {sameConnection && config.hasDirectoryPassword && <label className="cloud-clear-password"><input type="checkbox" checked={clearDirectory} onChange={event => { setClearDirectory(event.currentTarget.checked); setDirty(true); setConnectionResult(null); }} />清除已保存的目录密码</label>}</div>}
        <div className="cloud-settings-actions">
          <div className="cloud-connection-test">
            <button type="button" className="cloud-secondary-button" onClick={() => void run("test")}>测试连接</button>
            <p className={connectionResult?.failed ? "cloud-settings-error" : "cloud-settings-notice"} role="status">{connectionResult?.message}</p>
          </div>
          <button type="submit" className="login-submit">{pending ? "处理中…" : "保存并同步"}</button>
        </div>
      </fieldset>
    </form>
    {config.configured && <section className="cloud-sync-status" aria-label="预览同步" aria-live="polite" aria-busy={status.running}>
      <strong><Cloud size={17} />已缓存 {status.cached} 张外部图片</strong>
      <p className="settings-description">{status.running ? `正在准备预览：已发现 ${status.scanned} 张，完成 ${status.ready} 张，失败 ${status.failed} 张。可关闭设置，后台会继续。` : status.scanned ? `本次处理 ${status.scanned} 张，完成 ${status.ready} 张，失败 ${status.failed} 张。` : "同步根目录及子目录中的照片；没有缩略图时会临时读取原图生成预览，原图随后删除。"}</p>
      {status.error && <p className="cloud-settings-error" role="status">{status.error}</p>}
      <div className="cloud-settings-actions">{status.running
        ? <button type="button" className="cloud-secondary-button" disabled={pending} onClick={() => void run("cancel")}>停止同步</button>
        : <><button type="button" className="cloud-secondary-button" disabled={pending || dirty} onClick={() => void run("sync")}><RefreshCw size={14} />同步预览</button><button type="button" className="cloud-disconnect" disabled={pending} onClick={() => void run("disconnect")}>断开连接</button></>}</div>
    </section>}
    {error && <p className="cloud-settings-error" role="alert">{error}</p>}{notice && <p className="cloud-settings-notice" role="status">{notice}</p>}
  </>;
}
