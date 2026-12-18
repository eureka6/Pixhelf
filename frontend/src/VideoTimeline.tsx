import { useLayoutEffect, useRef, useState } from "react";
import { formatDuration } from "./format";

type VideoTimelineProps = {
  duration: number;
  position: number;
  scrub: number | null;
  disabled: boolean;
  onScrub: (seconds: number | null) => void;
  onSeek: (seconds: number) => void;
};

export function VideoTimeline({ duration, position, scrub, disabled, onScrub, onSeek }: VideoTimelineProps) {
  const inputRef = useRef<HTMLInputElement>(null);
  const actions = useRef({ onScrub, onSeek });
  actions.current = { onScrub, onSeek };
  const [hover, setHover] = useState<number | null>(null);
  useLayoutEffect(() => {
    const input = inputRef.current!;
    // compat maps JSX onChange to input. Native change is the actual release,
    // so the player only seeks once when the gesture ends.
    const commit = () => {
      actions.current.onSeek(Number(input.value));
      actions.current.onScrub(null);
      setHover(null);
    };
    input.addEventListener("change", commit);
    return () => input.removeEventListener("change", commit);
  }, []);
  const value = scrub ?? Math.min(position, duration);
  const preview = scrub ?? hover;
  const progress = duration > 0 ? Math.max(0, Math.min(100, value / duration * 100)) : 0;
  const previewProgress = duration > 0 && preview !== null ? preview / duration * 100 : 0;
  return <div className="video-timeline" data-scrubbing={scrub !== null}
    onPointerLeave={() => setHover(null)}>
    {preview !== null && !disabled && <div className="video-seek-preview" aria-hidden="true"
      style={{ "--preview-position": `${previewProgress}%` }}>
      <span className="video-seek-time">{formatDuration(preview)}</span>
    </div>}
    <input ref={inputRef} className="video-viewer-seek" type="range" min={0} max={duration || 1} step={0.1} value={value}
      style={{ "--video-progress": `${progress}%` }}
      aria-label="播放进度" aria-valuetext={`${formatDuration(value)} / ${formatDuration(duration)}`}
      disabled={disabled}
      onPointerMove={event => {
        if (event.pointerType !== "mouse") return;
        const bounds = event.currentTarget.getBoundingClientRect();
        setHover(Math.max(0, Math.min(1, (event.clientX - bounds.left) / bounds.width)) * duration);
      }}
      onInput={event => onScrub(Number(event.currentTarget.value))}
      onPointerCancel={() => { onScrub(null); setHover(null); }}
      onBlur={() => { onScrub(null); setHover(null); }} />
  </div>;
}
