import { memo } from "react";
import { useEffect, useState } from "react";
import { getPhotoDetails } from "./api";
import { formatDuration, formatFileSize, formatPixelCount } from "./format";
import { ImageIcon, RefreshCw } from "./icons";
import { isAnimatedImage, isLiveImage, viewerThumbnailUrl } from "./mediaUrls";
import { HistogramLegend, PhotoHistogram } from "./PhotoHistogram";
import type {
  GalleryImage,
  PhotoDetails,
  PhotoExifField,
} from "./types";

type PhotoInformationProps = {
  image: GalleryImage;
  showHeading?: boolean;
  active?: boolean;
};

type ShootingParameter = {
  kind: "focal" | "aperture" | "shutter" | "iso";
  label: string;
  value: string;
};

type InformationField = {
  label: string;
  value: string | null;
  kind?: string;
};

type ImageInformationPanelProps = PhotoInformationProps & {
  details: PhotoDetails | null;
  loading: boolean;
  errorMessage: string | null;
  onRetry: () => void;
};

type DetailsState =
  | { imageId: string; status: "loading" }
  | { imageId: string; status: "ready"; details: PhotoDetails }
  | { imageId: string; status: "error"; message: string };

const DEVICE_EXIF_LABELS = ["相机", "镜头"] as const;
const GROUPED_EXIF_LABELS: ReadonlySet<string> = new Set([
  "拍摄时间",
  "色彩空间",
  "相机",
  "镜头",
  "焦距",
  "35mm 等效",
  "光圈",
  "快门",
  "ISO",
]);

function shootingParameter(
  field: PhotoExifField | undefined,
  kind: ShootingParameter["kind"],
  label: string,
  format: (value: string) => string = (value) => value,
): ShootingParameter | null {
  return field ? { kind, label, value: format(field.value) } : null;
}

function InformationList({
  fields,
  className = "",
}: {
  fields: InformationField[];
  className?: string;
}) {
  return (
    <dl className={`viewer-image-information-list ${className}`.trim()}>
      {fields.map((field) => (
        <div
          key={field.kind ?? `${field.label}-${field.value}`}
          data-info-kind={field.kind}
        >
          <dt>{field.label}</dt>
          <dd title={field.value ?? undefined}>
            {field.value ?? <span className="viewer-image-information-value-skeleton" />}
          </dd>
        </div>
      ))}
    </dl>
  );
}

function InformationSection({
  title,
  fields,
  listClassName,
}: {
  title: string;
  fields: InformationField[];
  listClassName?: string;
}) {
  return (
    <section className="viewer-image-information-group">
      <h4>{title}</h4>
      <InformationList fields={fields} className={listClassName} />
    </section>
  );
}

function InformationPreview({ image }: { image: GalleryImage }) {
  const [failed, setFailed] = useState(false);
  return (
    <div className="photo-info-preview">
      {failed ? <><ImageIcon size={28} /><span className="sr-only">缩略图不可用</span></> : (
        <img src={viewerThumbnailUrl(image)} alt="" width={image.width} height={image.height}
          decoding="async" draggable={false} onError={() => setFailed(true)} />
      )}
    </div>
  );
}

function ImageInformationPanel({
  image,
  details,
  loading,
  errorMessage,
  onRetry,
}: ImageInformationPanelProps) {
  const fileExtension = image.name.includes(".")
    ? image.name.split(".").pop()?.toLocaleUpperCase() || "未知格式"
    : "未知格式";
  const orientation = image.width === image.height
    ? "方形"
    : image.width > image.height
      ? "横向"
      : "竖向";
  const megapixels = image.width * image.height / 1_000_000;
  const video = details?.video ?? image.video;
  const mediaType = video ? "视频" : isLiveImage(image) ? "实况照片" : isAnimatedImage(image) ? "动图" : "照片";
  const exif = details?.exif ?? [];
  const fieldByLabel = new Map(exif.map((field) => [field.label, field]));
  const capturedAt = fieldByLabel.get("拍摄时间");
  const colorSpace = fieldByLabel.get("色彩空间");
  const actualFocal = fieldByLabel.get("焦距");
  const equivalentFocal = fieldByLabel.get("35mm 等效");
  const shootingFocal = equivalentFocal ?? actualFocal;
  const shooting = [
    shootingParameter(
      shootingFocal,
      "focal",
      shootingFocal?.label === "35mm 等效" ? "等效焦距" : "焦距",
    ),
    shootingParameter(fieldByLabel.get("光圈"), "aperture", "光圈"),
    shootingParameter(fieldByLabel.get("快门"), "shutter", "快门速度"),
    shootingParameter(
      fieldByLabel.get("ISO"),
      "iso",
      "感光度",
      (value) => `ISO ${value.replace(/^ISO\s*/i, "")}`,
    ),
  ].filter((parameter): parameter is ShootingParameter => parameter !== null);
  const devices = DEVICE_EXIF_LABELS.flatMap((label) => {
    const field = fieldByLabel.get(label);
    return field ? [field] : [];
  });
  if (actualFocal && equivalentFocal) devices.push({ label: "实际焦距", value: actualFocal.value });
  const additional = exif.filter((field) => !GROUPED_EXIF_LABELS.has(field.label));
  const basicInformation: InformationField[] = [
    {
      label: "尺寸",
      value: `${image.width.toLocaleString()} × ${image.height.toLocaleString()}`,
      kind: "dimensions",
    },
    {
      label: "文件大小",
      value: details ? formatFileSize(details.fileSize) : errorMessage ? "读取失败" : null,
      kind: "file-size",
    },
    ...(video ? [{ label: "时长", value: formatDuration(video.duration), kind: "duration" }]
      : [{ label: "像素", value: formatPixelCount(megapixels), kind: "pixels" }]),
    ...(colorSpace
      ? [{ label: "色彩空间", value: colorSpace.value, kind: "color-space" }]
      : []),
    { label: "方向", value: orientation, kind: "orientation" },
  ];

  return (
    <div className="viewer-image-information-panel">
      <header className="viewer-image-information-identity">
        <InformationPreview key={image.id} image={image} />
        <div className="photo-info-identity-copy">
          <h4 data-info-kind="filename">{image.name}</h4>
          <div className="photo-info-file-type">
            <span className="viewer-image-information-format" data-info-kind="format" aria-label={`文件格式：${fileExtension}`}>{fileExtension}</span>
            <span>{mediaType}</span>
            {capturedAt && <span data-info-kind="captured">拍摄于 {capturedAt.value}</span>}
          </div>
        </div>
      </header>
      {shooting.length > 0 && (
        <section className="viewer-image-information-group photo-info-shooting">
          <h4>拍摄参数</h4>
          <dl className="viewer-image-information-exposure">
            {shooting.map((parameter) => (
              <div key={parameter.kind} data-exposure-kind={parameter.kind}>
                <dt>{parameter.label}</dt>
                <dd title={`${parameter.label}：${parameter.value}`}>{parameter.value}</dd>
              </div>
            ))}
          </dl>
        </section>
      )}
      <div className="viewer-image-information-overview">
        <InformationSection
          title="文件信息"
          fields={basicInformation}
          listClassName="viewer-image-information-basic"
        />

        {video ? <InformationSection title="视频编码" fields={[
          { label: "视频编码", value: video.codec.toUpperCase(), kind: "video-codec" },
          { label: "音频编码", value: video.audioCodec?.toUpperCase() ?? "无音轨", kind: "audio-codec" },
          { label: "帧率", value: video.frameRate === null ? "未知" : `${Number(video.frameRate.toFixed(3))} fps`, kind: "frame-rate" },
          { label: "封装格式", value: video.container, kind: "container" },
        ]} /> : <section className="viewer-image-information-group viewer-image-information-histogram">
          <div className="viewer-image-information-group-heading">
            <h4>影调分布</h4>
            <HistogramLegend />
          </div>
          {details?.histogram ? (
            <PhotoHistogram histogram={details.histogram} imageId={image.id} />
          ) : errorMessage ? (
            <PhotoDataError message={errorMessage} onRetry={onRetry} />
          ) : loading ? (
            <div className="viewer-histogram-card is-loading" aria-busy="true">
              <div className="viewer-photo-data-skeleton" />
            </div>
          ) : <div className="viewer-histogram-unavailable">此图片暂无影调数据</div>}
        </section>}
      </div>

      {(devices.length > 0 || additional.length > 0) && (
        <div className="viewer-image-information-metadata">
          {devices.length > 0 && (
            <InformationSection title="设备信息" fields={devices} />
          )}

          {additional.length > 0 && (
            <InformationSection title="其他信息" fields={additional} />
          )}
        </div>
      )}

      {video && errorMessage && <PhotoDataError message={errorMessage} onRetry={onRetry} />}
      {loading && (
        <div className="viewer-image-information-loading" role="status" aria-label={video ? "正在读取视频信息" : "正在读取拍摄信息"}>
          <span /><span /><span />
        </div>
      )}

      {details && !video && exif.length === 0 && (
        <div className="viewer-image-information-empty">此图片未包含拍摄参数</div>
      )}
    </div>
  );
}

function PhotoDataError({ message, onRetry }: { message: string; onRetry: () => void }) {
  return (
    <div className="viewer-photo-data-error" role="alert">
      <span>{message}</span>
      <button type="button" onClick={onRetry}>
        <RefreshCw size={15} />
        重试
      </button>
    </div>
  );
}

function usePhotoDetails(imageId: string, active: boolean) {
  const [attempt, setAttempt] = useState(0);
  const [state, setState] = useState<DetailsState>({
    imageId,
    status: "loading",
  });

  useEffect(() => {
    if (!active || (state.imageId === imageId && state.status === "ready")) return;
    const controller = new AbortController();
    setState({ imageId, status: "loading" });
    void getPhotoDetails(imageId, controller.signal)
      .then((details) => {
        if (!controller.signal.aborted) {
          setState({ imageId, status: "ready", details });
        }
      })
      .catch((error: unknown) => {
        if (controller.signal.aborted) return;
        setState({
          imageId,
          status: "error",
          message: error instanceof Error ? error.message : "无法读取照片信息",
        });
      });
    return () => controller.abort();
  }, [imageId, attempt, active]);

  const currentState = state.imageId === imageId
    ? state
    : { imageId, status: "loading" } as const;
  return {
    details: currentState.status === "ready" ? currentState.details : null,
    loading: currentState.status === "loading",
    errorMessage: currentState.status === "error" ? currentState.message : null,
    retry: () => setAttempt((value) => value + 1),
  };
}

export const PhotoInformation = memo(function PhotoInformation({
  image,
  showHeading = true,
  active = true,
}: PhotoInformationProps) {
  const { details, loading, errorMessage, retry } = usePhotoDetails(image.id, active);

  return (
    <section className="viewer-photo-information" aria-label={image.video ? "视频信息" : "图片信息"} aria-busy={loading}>
      {showHeading && <header className="viewer-photo-heading">
        <h3>{image.video ? "视频详情" : "图片详情"}</h3>
      </header>}
      <ImageInformationPanel
        image={image}
        details={details}
        loading={loading}
        errorMessage={errorMessage}
        onRetry={retry}
      />
    </section>
  );
});
