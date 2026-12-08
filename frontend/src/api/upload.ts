import { authentication, requireLogin } from "../auth";

export function uploadImage(file: File, destination: string, progress: (percent: number) => void, subdirectory = ""): Promise<string> {
  return new Promise((resolve, reject) => {
    const request = new XMLHttpRequest();
    const params = new URLSearchParams({ name: file.name, destination });
    if (subdirectory) params.set("subdirectory", subdirectory);
    request.open("POST", `/api/management/upload?${params}`);
    request.timeout = 300_000;
    request.setRequestHeader("Content-Type", "application/octet-stream");
    request.setRequestHeader("X-Pixhelf-Origin", location.origin);
    if (authentication.csrfToken) request.setRequestHeader("X-CSRF-Token", authentication.csrfToken);
    request.upload.onprogress = event => { if (event.lengthComputable) progress(Math.round(event.loaded / event.total * 100)); };
    request.onload = () => {
      if (request.status === 401) requireLogin();
      let payload;
      try { payload = JSON.parse(request.responseText); } catch { /* Report an unconfirmed response below. */ }
      if (request.status >= 200 && request.status < 300 && typeof payload?.path === "string") resolve(payload.path);
      else reject(new Error(payload?.error ?? (request.status === 413 ? "图片超过 50 MB 限制" : "未能确认上传结果，请刷新图库后重试")));
    };
    request.onerror = () => reject(new Error("连接中断，请检查网络后重试"));
    request.ontimeout = () => reject(new Error("上传超时，请检查图库后重试"));
    request.send(file);
  });
}

