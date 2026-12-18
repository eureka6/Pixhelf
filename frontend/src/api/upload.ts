import { authentication, requireLogin } from "../auth";

export function uploadMedia(file: File, destination: string, progress: (percent: number) => void, subdirectory = "", signal?: AbortSignal): Promise<string> {
  return new Promise((resolve, reject) => {
    const request = new XMLHttpRequest();
    const params = new URLSearchParams({ name: file.name, destination });
    if (subdirectory) params.set("subdirectory", subdirectory);
    request.open("POST", `/api/management/upload?${params}`);
    if (signal?.aborted) { reject(new Error("已取消上传")); return; }
    let stalled = false, saving = false, timer = 0;
    const cancel = () => request.abort();
    const arm = () => {
      window.clearTimeout(timer);
      timer = window.setTimeout(() => { stalled = true; cancel(); }, saving ? 300_000 : 90_000);
    };
    request.onabort = () => reject(new Error((stalled ? "上传长时间无进展" : "已取消上传")
      + (saving ? "，文件可能已经保存，请核对图库" : "")));
    request.onloadend = () => { window.clearTimeout(timer); signal?.removeEventListener("abort", cancel); };
    request.upload.onload = () => { saving = true; arm(); };
    signal?.addEventListener("abort", cancel, { once: true });
    request.setRequestHeader("Content-Type", "application/octet-stream");
    request.setRequestHeader("X-Pixhelf-Origin", location.origin);
    if (authentication.csrfToken) request.setRequestHeader("X-CSRF-Token", authentication.csrfToken);
    request.upload.onprogress = event => { arm(); if (event.lengthComputable) progress(Math.round(event.loaded / event.total * 100)); };
    request.onload = () => {
      if (request.status === 401) requireLogin();
      let payload;
      try { payload = JSON.parse(request.responseText); } catch { /* Report an unconfirmed response below. */ }
      if (request.status >= 200 && request.status < 300 && typeof payload?.path === "string") resolve(payload.path);
      else reject(new Error(payload?.error ?? (request.status === 413 ? "文件超过服务器上传大小限制" : "未能确认上传结果，请刷新图库后重试")));
    };
    request.onerror = () => reject(new Error("连接中断，请检查网络后重试"));
    request.ontimeout = () => reject(new Error("上传超时，请检查图库后重试"));
    request.send(file);
    arm();
  });
}

