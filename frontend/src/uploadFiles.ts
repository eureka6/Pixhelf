export type UploadFile = { file: File; folder: string };
export type UploadSelection = { files: UploadFile[]; error?: string };

export function isUploadImage(name: string): boolean {
  return /\.(jpe?g|png|webp|gif|heic|heif)$/i.test(name);
}

function readFile(entry: FileSystemFileEntry): Promise<File> {
  return new Promise((resolve, reject) => entry.file(resolve, reject));
}

async function readFolder(entry: FileSystemDirectoryEntry, folder: string, files: UploadFile[]): Promise<void> {
  const reader = entry.createReader();
  // Chromium returns directory entries in batches. Only an empty batch marks the end.
  for (;;) {
    const entries = await new Promise<FileSystemEntry[]>((resolve, reject) => reader.readEntries(resolve, reject));
    if (!entries.length) return;
    for (const child of entries) {
      if (child.isDirectory) await readFolder(child as FileSystemDirectoryEntry, `${folder}/${child.name}`, files);
      else if (child.isFile && isUploadImage(child.name)) files.push({ file: await readFile(child as FileSystemFileEntry), folder });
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
    for (const source of sources) {
      if (source instanceof File) files.push({ file: source, folder: "" });
      else if (source.isDirectory) await readFolder(source as FileSystemDirectoryEntry, source.name, files);
      else if (source.isFile) files.push({ file: await readFile(source as FileSystemFileEntry), folder: "" });
    }
    return files.length ? { files } : { files, error: "拖入的内容中没有可上传的图片。" };
  } catch {
    return { files: [], error: "无法读取拖入的文件或文件夹，请重新拖入。" };
  }
}
