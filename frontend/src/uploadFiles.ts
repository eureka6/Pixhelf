export type UploadFile = { file: File; folder: string };
export type UploadSelection = { files: UploadFile[]; error?: string };

const imageExtensions = "jpg,jpeg,png,webp,gif,heic,heif";
// Keep these in sync with video::mime_type on the server.
const videoExtensions = "mp4,m4v,f4v,mov,webm,mkv,avi,ogv,ogg,3gp,3g2,flv,wmv,asf,ts,mts,m2ts,mpg,mpeg,mpe,m1v,m2v,vob,mjpeg,mjpg,mxf,rm,rmvb,swf,wtv,hevc,h265,h264,264";
const images = new Set(imageExtensions.split(","));
const videos = new Set(videoExtensions.split(","));
const megabyte = 1024 * 1024;
export const UPLOAD_ACCEPT = [...images, ...videos].map(extension => `.${extension}`).join(",");

export function uploadLimit(name: string) {
  const extension = name.slice(name.lastIndexOf(".") + 1).toLowerCase();
  if (!name.includes(".")) return null;
  if (images.has(extension)) return { kind: "image", bytes: 50 * megabyte, label: "50 MB" };
  if (videos.has(extension)) return { kind: "video", bytes: 1024 * megabyte, label: "1 GB" };
  return null;
}

export type UploadItem = UploadFile & {
  status: "waiting" | "uploading" | "done" | "error";
  progress: number;
  savedName?: string;
  error?: string;
};

function fileKey({ file, folder }: UploadFile): string {
  return JSON.stringify([folder, file.name, file.size, file.lastModified]);
}

export function addFiles(items: UploadItem[], { files, error }: UploadSelection) {
  const warnings = error ? [error] : [];
  const known = new Set(items.map(fileKey));
  const next = items.slice();
  for (const source of files) {
    const { file } = source;
    const limit = uploadLimit(file.name);
    if (!limit) { warnings.push(`「${file.name}」的文件格式不受支持`); continue; }
    if (!file.size) { warnings.push(`「${file.name}」是空文件`); continue; }
    if (file.size > limit.bytes) { warnings.push(`「${file.name}」超过 ${limit.label} 限制`); continue; }
    const key = fileKey(source);
    if (known.has(key)) continue;
    known.add(key);
    next.push({ ...source, status: "waiting", progress: 0 });
  }
  return { items: next, error: warnings.slice(0, 3).join("；") + (warnings.length > 3 ? `，另有 ${warnings.length - 3} 项已跳过` : "") };
}

function readFile(entry: FileSystemFileEntry): Promise<File> {
  return new Promise((resolve, reject) => entry.file(resolve, reject));
}

async function readFolder(entry: FileSystemDirectoryEntry, folder: string, files: UploadFile[], skipped: string[]): Promise<void> {
  const reader = entry.createReader();
  // Chromium returns directory entries in batches. Only an empty batch marks the end.
  for (;;) {
    const entries = await new Promise<FileSystemEntry[]>((resolve, reject) => reader.readEntries(resolve, reject));
    if (!entries.length) return;
    for (const child of entries) {
      if (child.isDirectory) await readFolder(child as FileSystemDirectoryEntry, `${folder}/${child.name}`, files, skipped);
      else if (child.isFile && uploadLimit(child.name)) files.push({ file: await readFile(child as FileSystemFileEntry), folder });
      else if (child.isFile) skipped.push(child.name);
    }
  }
}

export async function readUploadDrop(transfer: DataTransfer): Promise<UploadSelection> {
  try {
    // Capture the files and directory entries during the drop event.
    const dropped = Array.from(transfer.items).filter(item => item.kind === "file").map(item => {
      const entry = item.webkitGetAsEntry?.();
      return entry?.isDirectory ? entry : item.getAsFile() ?? entry;
    }).filter(item => item != null);
    const sources = dropped.length ? dropped : Array.from(transfer.files);
    const files: UploadFile[] = [];
    const skipped: string[] = [];
    for (const source of sources) {
      if (source instanceof File) files.push({ file: source, folder: "" });
      else if (source.isDirectory) await readFolder(source as FileSystemDirectoryEntry, source.name, files, skipped);
      else if (source.isFile) files.push({ file: await readFile(source as FileSystemFileEntry), folder: "" });
    }
    return files.length ? { files, error: skipped.length ? `已跳过 ${skipped.length} 个不支持的文件` : undefined } : { files, error: "拖入的内容中没有可上传的图片或视频。" };
  } catch {
    return { files: [], error: "无法读取拖入的文件或文件夹，请重新拖入。" };
  }
}
