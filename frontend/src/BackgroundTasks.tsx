import { useState } from "react";
import { authentication } from "./auth";
import { managementRequest, useManagement } from "./management";
import type { UploadQueue } from "./app/useUploadQueue";
import { formatCount } from "./format";
import { Check, ChevronRight, Folder, ImageIcon, Search, Upload } from "./icons";
import type { BackgroundJobStatus, ThumbnailStatus } from "./types";

type Task = {
  label: string;
  Icon: typeof Upload;
  ready: number;
  total: number;
  failed: number;
  value: number;
  running: boolean;
};

export function BackgroundTasks({ status, upload, management, onViewUpload }: {
  status: ThumbnailStatus | null;
  upload: UploadQueue["progress"];
  management: { completed: number; total: number } | null;
  onViewUpload: () => void;
}) {
  const { notify } = useManagement();
  const [retrying, setRetrying] = useState(false);
  const retryIndex = async () => {
    setRetrying(true);
    try {
      const result = await managementRequest("/retry-index", {}) as { queued: number };
      notify(`已重新排队 ${result.queued} 项文字索引`);
    } catch (error) { notify(error instanceof Error ? error.message : "重试失败", true); }
    finally { setRetrying(false); }
  };
  const tasks: Task[] = [];
  const add = (label: string, Icon: Task["Icon"], job: BackgroundJobStatus | undefined) => {
    if (job && job.total && (!job.backgroundComplete || job.failed)) {
      tasks.push({ label, Icon, ready: job.ready, total: job.total, failed: job.failed,
        value: job.ready + job.failed, running: !job.backgroundComplete });
    }
  };
  if (upload) tasks.push({ label: "上传文件", Icon: Upload, ready: upload.done, failed: upload.failed, total: upload.total,
    value: upload.done + upload.failed + upload.current / 100, running: upload.pending });
  add("缩略图", ImageIcon, status ?? undefined);
  if (status?.textSearch.enabled) add("文字搜图索引", Search, status.textSearch);
  if (management?.total) tasks.push({ label: "图库操作", Icon: Folder, ready: management.completed, total: management.total,
    failed: 0, value: management.completed, running: true });

  if (!tasks.length) return <p className="background-tasks background-tasks-idle">
    <Check size={14} />暂无后台任务
  </p>;

  return <section className="background-tasks background-tasks-card" aria-labelledby="gallery-background-tasks-heading">
    <div className="background-tasks-header">
      <h2 id="gallery-background-tasks-heading">后台任务</h2>
      {upload && <button type="button" className="background-tasks-upload" aria-haspopup="dialog" onClick={onViewUpload}>
        查看上传列表<ChevronRight size={14} />
      </button>}
    </div>
    <ul className="background-task-list">
      {tasks.map(({ label, Icon, ready, total, failed, value, running }) => {
        const failures = failed ? `${formatCount(failed)} 项失败` : "";
        const detail = running ? `${Math.min(100, Math.floor(value / total * 100))}%` : failures || "已完成";
        return <li key={label} className="background-task" data-failed={Boolean(failed && !running)}>
          <div className="background-task-heading">
            <span className="background-task-label"><Icon size={15} /><span>{label}</span></span>
            <span className="background-task-status">{detail}</span>
          </div>
          <progress aria-label={`${label}进度`} max={total} value={value} />
          <div className="background-task-count">
            <span>{formatCount(ready)} / {formatCount(total)}</span>
            {Icon === Search && failures && !running && !authentication.guest &&
              <button type="button" className="background-tasks-upload" disabled={retrying} onClick={retryIndex}>重试失败项</button>}
            {running && failures && <span className="background-task-failure">{failures}</span>}
          </div>
        </li>;
      })}
    </ul>
  </section>;
}
