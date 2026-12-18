import type { ReactNode } from "react";
import { useEffect, useLayoutEffect, useReducer, useRef, useState } from "react";
import { checkAuthentication } from "./auth";
import { CARD_MENU_EVENT, useCardInteraction } from "./cardInteraction";
import { Check, Download, Expand, LoaderCircle, Pause, Play, RefreshCw, Shrink, Sun, Volume2, VolumeX } from "./icons";
import { stopMediaPreview } from "./MediaPreview";
import { MediaPlayer, type VideoPlayer } from "./mediaPlayer";
import { ToolbarPopover } from "./ToolbarPopover";
import { useVideoGestures } from "./useVideoGestures";
import { VideoTimeline } from "./VideoTimeline";
import { VideoTimeJump } from "./VideoTimeJump";
import type { VideoPanel } from "./viewerHistory";

export type PlaybackState = "loading" | "ready" | "failed";
type VideoPlaybackProps = {
  source: string; name: string; poster?: string; durationHint?: number;
  downloadSource?: string; autoPlay?: boolean;
  playerRef?: { current: VideoPlayer | null };
  onState?: (state: PlaybackState) => void;
  header?: ReactNode;
  previousControl?: ReactNode;
  nextControl?: ReactNode;
  options?: ReactNode;
  contextMenu?: ReactNode;
  keepControlsVisible?: boolean;
  panel: VideoPanel | null;
  onPanelChange: (name: VideoPanel, open: boolean) => void;
  panelNavigation: string;
};

const initialPlayback = {
  state: "loading" as PlaybackState,
  failure: "", playing: false, started: false, ended: false,
  position: 0, scrub: null as number | null, duration: 0,
  volume: 1, rate: 1, audioUnsupported: false,
};
const CONTROLS_IDLE_MS = 2600;

export function VideoPlayback({ source, name, poster, durationHint = 0,
  downloadSource = source, autoPlay = false, playerRef, onState, header, previousControl, nextControl, options, contextMenu, keepControlsVisible = false,
  panel, onPanelChange, panelNavigation,
}: VideoPlaybackProps) {
  const ownRef = useRef<VideoPlayer | null>(null);
  const videoRef = playerRef ?? ownRef;
  const playbackIntent = useRef(false);
  const preferences = useRef({ volume: 1, rate: 1 });
  const containerRef = useRef<HTMLDivElement>(null);
  const stageRef = useRef<HTMLDivElement>(null);
  const pictureRef = useRef<HTMLDivElement>(null);
  useCardInteraction(stageRef, Boolean(contextMenu), false);
  const idleTimer = useRef(0);
  const feedbackTimer = useRef(0);
  const pointerFocus = useRef(false);
  const hoveringControls = useRef(false);
  const [controlsVisible, setControlsVisible] = useState(true);
  const [keyboardControls, setKeyboardControls] = useState(false);
  const [fullscreen, setFullscreen] = useState(false);
  const rateMenu = panel === "rate";
  const timeMenu = panel === "time";
  const [feedback, setFeedback] = useState<string | null>(null);
  const [retry, setRetry] = useState({ source, attempt: 0 });
  const attempt = retry.source === source ? retry.attempt : 0;
  const [playback, update] = useReducer(
    (current: typeof initialPlayback, patch: Partial<typeof initialPlayback>) => ({ ...current, ...patch }),
    initialPlayback,
  );
  const { state, failure, playing, started, ended, position, scrub, volume, rate, audioUnsupported } = playback;
  const duration = playback.duration || durationHint;
  const canHide = useRef(false);
  canHide.current = playing && state === "ready" && scrub === null && !keepControlsVisible && !keyboardControls && !rateMenu && !timeMenu;

  const revealControls = () => {
    setControlsVisible(true);
    window.clearTimeout(idleTimer.current);
    if (canHide.current && !hoveringControls.current) idleTimer.current = window.setTimeout(() => {
      if (canHide.current && !hoveringControls.current) setControlsVisible(false);
    }, CONTROLS_IDLE_MS);
  };

  useLayoutEffect(() => { onState?.(state); }, [state, onState]);
  useLayoutEffect(() => {
    playbackIntent.current = false;
    update({ ...initialPlayback, ...preferences.current });
    setControlsVisible(true);
    setFeedback(null);
    hoveringControls.current = false;
    const video = new MediaPlayer(containerRef.current!, source, name, false, {
      state(next) {
        update({ state: next === "loading" || next === "failed" ? next : "ready" });
        if (next === "playing") { stopMediaPreview(); update({ playing: true, ended: false }); }
        else if (next === "paused" || next === "ended" || next === "failed") {
          if (next !== "paused") playbackIntent.current = false;
          update({ playing: false, ended: next === "ended" });
        }
      },
      loaded(duration) { update({ duration }); },
      audioUnsupported(audioUnsupported) { update({ audioUnsupported }); },
      frame() { update({ started: true }); },
      time(position) { update({ position }); },
      error(error) {
        update({ failure: error.message || "暂时无法解码此视频，可下载原视频后播放。" });
        void checkAuthentication();
      },
    });
    video.volume(preferences.current.volume);
    video.rate(preferences.current.rate);
    videoRef.current = video;
    return () => {
      video.destroy();
      window.clearTimeout(idleTimer.current);
      window.clearTimeout(feedbackTimer.current);
      if (videoRef.current === video) videoRef.current = null;
    };
  }, [source, name, attempt, videoRef]);

  useLayoutEffect(() => {
    if (autoPlay && !document.hidden) { playbackIntent.current = true; videoRef.current?.play(); }
  }, [source, name, attempt, autoPlay, videoRef]);

  useEffect(() => {
    revealControls();
    return () => window.clearTimeout(idleTimer.current);
  }, [playing, state, scrub, keepControlsVisible, keyboardControls, rateMenu, timeMenu]);

  useEffect(() => {
    const pauseHidden = () => { if (document.hidden) videoRef.current?.pause(); };
    const onFullscreen = () => setFullscreen(document.fullscreenElement === stageRef.current);
    onFullscreen();
    document.addEventListener("visibilitychange", pauseHidden);
    document.addEventListener("fullscreenchange", onFullscreen);
    return () => {
      document.removeEventListener("visibilitychange", pauseHidden);
      document.removeEventListener("fullscreenchange", onFullscreen);
    };
  }, [videoRef]);

  useLayoutEffect(() => {
    if (rateMenu) stageRef.current?.querySelector<HTMLElement>('.video-rate-menu [aria-checked="true"]')?.focus({ preventScroll: true });
  }, [rateMenu]);

  const showFeedback = (message: string) => {
    window.clearTimeout(feedbackTimer.current);
    setFeedback(message);
    feedbackTimer.current = window.setTimeout(() => setFeedback(null), 1000);
  };
  const skip = (seconds: number) => {
    videoRef.current?.seek(position + seconds);
    showFeedback(`${seconds > 0 ? "快进" : "后退"} ${Math.abs(seconds)} 秒`);
    revealControls();
  };

  const togglePlayback = () => {
    if (state === "failed") return;
    // A buffering clip can already have a pending play.
    // Space must cancel that intent.
    const play = !(playing || (state === "loading" && playbackIntent.current));
    playbackIntent.current = play;
    if (!play) videoRef.current?.pause();
    else {
      if (ended) videoRef.current?.seek(0);
      update({ ended: false });
      videoRef.current?.play();
    }
    revealControls();
  };
  const changeVolume = (volume: number) => { preferences.current.volume = volume; update({ volume }); videoRef.current?.volume(volume); };
  const toggleFullscreen = () => {
    const request = document.fullscreenElement ? document.exitFullscreen() : stageRef.current?.requestFullscreen?.();
    void request?.catch(() => {});
    revealControls();
  };
  const closeRateMenu = () => {
    onPanelChange("rate", false);
  };
  const seekDisabled = !started || playback.duration <= 0 || state === "failed";
  const gestures = useVideoGestures({ pictureRef, playerRef: videoRef, source, attempt,
    disabled: state === "failed" || keepControlsVisible || rateMenu || timeMenu,
    seekDisabled, playing, position, volume, rate, onVolume: changeVolume, onDoubleClick: toggleFullscreen,
    onTap(touch) {
      if (touch && playing) {
        if (controlsVisible) setControlsVisible(false);
        else revealControls();
      } else togglePlayback();
    },
    onLongPress: contextMenu ? point => stageRef.current?.dispatchEvent(new CustomEvent(CARD_MENU_EVENT, {
      detail: { touch: true, point },
    })) : undefined,
  });

  return (
    <div ref={stageRef} className="video-viewer-stage" data-video-state={state} data-playing={playing}
      data-controls-visible={controlsVisible || !canHide.current}
      tabIndex={0} role="group" aria-label="视频播放器"
      onPointerMove={event => {
        if (event.pointerType !== "mouse") return;
        hoveringControls.current = Boolean((event.target as Element).closest(".video-controls-region"));
        revealControls();
      }}
      onPointerLeave={event => {
        if (event.pointerType !== "mouse") return;
        hoveringControls.current = false;
        revealControls();
      }}
      onPointerDown={() => { pointerFocus.current = true; setKeyboardControls(false); }}
      onFocus={event => {
        if (!pointerFocus.current && event.target !== event.currentTarget && (event.target as HTMLElement).matches(":focus-visible")) {
          setKeyboardControls(true);
          revealControls();
        }
      }}
      onBlur={event => {
        if (!(event.relatedTarget instanceof Node) || !event.currentTarget.contains(event.relatedTarget)) setKeyboardControls(false);
      }}
      onKeyDown={event => {
        pointerFocus.current = false;
        if (event.key === "Escape" && rateMenu) {
          event.preventDefault(); event.stopPropagation(); closeRateMenu(); return;
        }
        if (event.key === "Escape" && timeMenu) {
          event.preventDefault(); event.stopPropagation(); onPanelChange("time", false);
          return;
        }
        if (event.key === "Tab") { setKeyboardControls(true); revealControls(); }
        if (event.defaultPrevented || event.nativeEvent.isComposing || event.altKey || event.ctrlKey || event.metaKey
          || keepControlsVisible || panel || (event.target as HTMLElement).closest("input, select, textarea, [contenteditable]")
          || state === "failed") return;
        if (event.key === " " && (event.target as HTMLElement).closest("button, a")) return;
        if (event.key === " " || event.key.toLowerCase() === "k") { event.preventDefault(); togglePlayback(); }
        else if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
          event.preventDefault();
          if (scrub === null) skip(event.key === "ArrowRight" ? 5 : -5);
        } else if (event.key.toLowerCase() === "m") { event.preventDefault(); changeVolume(volume ? 0 : 1); revealControls(); }
        else if (event.key.toLowerCase() === "f") { event.preventDefault(); toggleFullscreen(); }
        if (event.defaultPrevented) event.stopPropagation();
      }}>
      <div ref={pictureRef} className="video-viewer-picture">
        <div ref={containerRef} className="video-viewer-player" aria-label={name} />
        {!started && poster && <img className="video-viewer-poster" src={poster} alt="" />}
        <div className="video-viewer-brightness" style={{ opacity: (1 - gestures.brightness) * .85 }} aria-hidden="true" />
        <div className="video-gesture-zone" data-side="left" aria-hidden="true" />
        <div className="video-gesture-zone" data-side="right" aria-hidden="true" />
        {!playing && state === "ready" && <div className="video-viewer-resume">
          <button type="button" className="video-viewer-resume-button" aria-label={ended ? "重新播放" : started ? "继续播放" : "开始播放"}
            onClick={event => { if (event.detail === 0) togglePlayback(); }}>
            {ended ? <RefreshCw size={24} /> : <Play size={26} fill="currentColor" strokeWidth={0} />}
          </button>
        </div>}
      </div>
      {header}
      {contextMenu}
      {feedback && <div className="video-feedback" role="status">{feedback}</div>}
      {gestures.feedback && <div className="video-gesture-feedback" data-side={gestures.feedback.side}
        data-kind={gestures.feedback.kind} role="status" aria-label={gestures.feedback.label}>
        {gestures.feedback.level === undefined ? <span>{gestures.feedback.label}</span> : <>
          <span className="video-gesture-icon">{gestures.feedback.kind === "brightness" ? <Sun size={22} strokeWidth={1.6} />
            : gestures.feedback.level ? <Volume2 size={22} strokeWidth={1.6} /> : <VolumeX size={22} strokeWidth={1.6} />}</span>
          <span className="video-gesture-value">{Math.round(gestures.feedback.level * 100)}<small>%</small></span>
          <span className="video-gesture-meter" role="progressbar" aria-label={gestures.feedback.kind === "brightness" ? "亮度" : "音量"}
            aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(gestures.feedback.level * 100)}>
            <span style={{ height: `${gestures.feedback.level * 100}%` }} />
          </span>
          <span className="video-gesture-caption">{gestures.feedback.kind === "brightness" ? "亮度" : "音量"}</span>
        </>}
      </div>}
      <div className="video-viewer-playback video-controls-region" role="group" aria-label="视频播放控制" tabIndex={0}>
        <div className="video-control-deck">
          <VideoTimeline key={source} duration={duration}
            position={position} scrub={scrub} disabled={seekDisabled}
            onScrub={scrub => update({ scrub })} onSeek={seconds => videoRef.current?.seek(seconds)} />
          <div className="video-viewer-toolbar">
            <div className="video-viewer-transport video-viewer-navigation">
              {previousControl}
              <button type="button" className="video-control video-play-toggle" aria-label={playing ? "暂停视频" : "播放视频"}
                data-tooltip={playing ? "暂停 · 空格" : "播放 · 空格"}
                disabled={state === "failed" || (state === "loading" && !started)} onClick={togglePlayback}>
                {playing ? <Pause size={21} strokeWidth={2.4} /> : <Play size={22} fill="currentColor" strokeWidth={0} />}
              </button>
              {nextControl}
            </div>
            <VideoTimeJump position={scrub ?? position} duration={duration} disabled={seekDisabled}
              open={timeMenu} onOpenChange={open => onPanelChange("time", open)} panelNavigation={panelNavigation}
              onSeek={seconds => videoRef.current?.seek(seconds)} />
            <div className="video-viewer-options">
              {options}
              <ToolbarPopover id="video-rate-menu" open={rateMenu} onOpenChange={open => onPanelChange("rate", open)}
                outsidePointerDownIgnore={panelNavigation}
                icon={<span>倍速</span>} openLabel="倍速" closeLabel="收起倍速" panelLabel="播放速度选项"
                rootClassName="video-rate-menu" triggerClassName="video-control video-rate-toggle" panelClassName="video-rate-panel">
                <p>播放速度<span>{rate === 2 ? "2.0" : rate}×</span></p>
                <div role="menu" aria-label="选择播放速度" onKeyDown={event => {
                  if (!["ArrowUp", "ArrowDown", "Home", "End"].includes(event.key)) return;
                  event.preventDefault(); event.stopPropagation();
                  const buttons = [...event.currentTarget.querySelectorAll<HTMLButtonElement>("button")];
                  const index = buttons.indexOf(document.activeElement as HTMLButtonElement);
                  const next = event.key === "Home" ? 0 : event.key === "End" ? buttons.length - 1 : (index + (event.key === "ArrowUp" ? -1 : 1) + buttons.length) % buttons.length;
                  buttons[next]?.focus();
                }}>
                  {[.5, .75, 1, 1.25, 1.5, 2].map(value => <button key={value} type="button" role="menuitemradio" aria-checked={rate === value}
                    onClick={() => { preferences.current.rate = value; update({ rate: value }); videoRef.current?.rate(value); closeRateMenu(); }}>
                    <span>{value === 2 ? "2.0" : value}×</span>{value === 1 && <small>正常</small>}{rate === value && <Check size={16} />}
                  </button>)}
                </div>
              </ToolbarPopover>
              <div className="video-viewer-sound">
                <button type="button" className="video-control video-volume-toggle" aria-label={volume ? "静音" : "取消静音"} data-tooltip={volume ? "静音 · M" : "取消静音 · M"} onClick={() => changeVolume(volume ? 0 : 1)}>
                  {volume ? <Volume2 size={21} strokeWidth={1.7} /> : <VolumeX size={21} strokeWidth={1.7} />}
                </button>
                <input className="video-viewer-volume" type="range" min={0} max={1} step={0.05} value={volume} aria-label="音量"
                  onInput={event => changeVolume(Number(event.currentTarget.value))} />
              </div>
              <button type="button" className="video-control video-fullscreen-toggle" aria-label="切换全屏" data-tooltip={fullscreen ? "退出全屏 · F" : "全屏 · F"} onClick={toggleFullscreen}>
                {fullscreen ? <Shrink size={22} strokeWidth={1.7} /> : <Expand size={22} strokeWidth={1.7} />}
              </button>
            </div>
          </div>
        </div>
        {audioUnsupported && <p className="video-viewer-audio-note" role="status">此音轨暂不支持，视频将静音播放。</p>}
      </div>
      {state === "loading" && <div className="video-viewer-loading" role="status">
        <LoaderCircle size={23} className="spin" />
        <span className="sr-only">正在缓冲视频</span>
      </div>}
      {state === "failed" && <div className="video-viewer-error" role="alert">
        <span className="video-viewer-error-icon"><Play size={22} /></span>
        <strong>暂时无法播放</strong><p>{failure}</p>
        <div><button type="button" onClick={() => setRetry({ source, attempt: attempt + 1 })}><RefreshCw size={15} />重试</button>
          <a href={downloadSource} download={name}><Download size={15} />下载原视频</a></div>
      </div>}
    </div>
  );
}
