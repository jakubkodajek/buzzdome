import { useContext, useEffect, useRef, useState } from "react";
import { useApp } from "./app-context";
import { useMediaLevel } from "./hooks";
import { VideoIcon } from "./icons";
import { isVideo, mediaFileName, MediaRootContext, themeFileUrl, useMediaUrl } from "./media";
import { ShowVideo } from "./slide-video";
import type { BackgroundLayer } from "./theme/background";
import { gradientCss } from "./theme/slide-style";
import type { Background, ClockView, GameView, Slide } from "./types";

/**
 * Where a slide is drawn: on the projector during the show, as a preview
 * the quizmaster works with (videos wait for a click and stay muted), or as
 * a small thumbnail (videos show their first frame).
 */
export type ScreenMode = "show" | "preview" | "thumbnail";

/** The game state a slide's video plays along with in the show. */
export interface LiveShow {
  view: GameView;
  clock: ClockView | null;
}

/** What a slide's media draws: its video or its picture, as a URL and as the quiz names it. */
export interface DrawnMedia {
  kind: "video" | "picture";
  url: string;
  file: string;
}

/**
 * The slide's video, or else its picture, unless its file `failed`: a
 * failed video gives way to the picture, a failed picture to nothing.
 * Null for nothing, so the screen lays out as for a slide without media.
 */
export function drawnMedia(slide: Slide, toUrl: (reference: string | null) => string | null, failed: (url: string) => boolean): DrawnMedia | null {
  const videoUrl = toUrl(slide.video?.file ?? null);
  if (slide.video && videoUrl && !failed(videoUrl)) return { kind: "video", url: videoUrl, file: slide.video.file };
  const pictureUrl = toUrl(slide.picture);
  if (slide.picture && pictureUrl && !failed(pictureUrl)) return { kind: "picture", url: pictureUrl, file: slide.picture };
  return null;
}

/**
 * The slide's media (`drawnMedia`); nothing if it has none. A file that
 * fails leaves no empty frame, and in the show the Director is told once
 * for each file (`firstFailure`). The screen that lays out around it
 * passes its `files`, so the two agree on what failed. In the show
 * (`live`) the video plays along with the show (`ShowVideo`): it starts
 * over for each asking of the slide, so a restarted question plays its
 * video from the start as it plays its sound.
 */
export function SlideMedia(props: { slide: Slide; className: string; mode?: ScreenMode; live?: LiveShow; files?: FailedFiles }) {
  const { slide, className, mode = "show", live } = props;
  const { t, fail } = useApp();
  const toUrl = useMediaUrl();
  const own = useFailedFiles();
  const files = props.files ?? own;
  const drawn = drawnMedia(slide, toUrl, files.failed);
  if (!drawn) return null;
  const onError = () => {
    files.fail(drawn.url);
    if (mode === "show" && firstFailure(files.root, drawn.url)) fail(t("slideMediaFailed", { file: mediaFileName(drawn.file) }));
  };
  const video = slide.video;
  if (drawn.kind === "video" && video) {
    return (
      <div className={className} data-element="video">
        {mode === "show" && live ? (
          <ShowVideo key={`${live.view.slideIndex}:${live.view.askings}:${drawn.url}`} clip={video} url={drawn.url} view={live.view} clock={live.clock} onError={onError} />
        ) : (
          <video key={drawn.url} src={drawn.url} muted controls={mode === "preview"} preload="metadata" playsInline onError={onError} />
        )}
      </div>
    );
  }
  return (
    <div className={className} data-element="picture">
      <img key={drawn.url} src={drawn.url} alt="" onError={onError} />
    </div>
  );
}

/** The files that failed with the media folder `root`. */
interface Failed {
  root: string | null;
  urls: ReadonlySet<string>;
}

/** The media files that failed to load in a part of a window (`useFailedFiles`). */
export interface FailedFiles {
  root: string | null;
  failed: (url: string) => boolean;
  fail: (url: string) => void;
}

/**
 * The media files that failed to load here, with the media folder open
 * (`root`). Another show or draft tries every file again, so a file
 * mended since loads.
 */
export function useFailedFiles(): FailedFiles {
  const root = useContext(MediaRootContext);
  const [failed, setFailed] = useState<Failed>({ root, urls: new Set() });
  const now = failed.root === root ? failed.urls : null;
  return {
    root,
    failed: (url) => now?.has(url) ?? false,
    fail: (url) => setFailed((current) => ({ root, urls: new Set(current.root === root ? current.urls : []).add(url) })),
  };
}

/**
 * Files whose background or slide media failed in this window, with the
 * media folder open then; each is reported once while that folder is open.
 */
const reported = new Set<string>();

/** Whether the file `url` failed for the first time in this window with the media folder `root`; it is reported only then. */
export function firstFailure(root: string | null, url: string): boolean {
  const once = `${root}\n${url}`;
  if (reported.has(once)) return false;
  reported.add(once);
  return true;
}

/** A theme's background video loops silently, as a new slide background does (BG-4). */
const THEME_VIDEO: Pick<Background, "repeat" | "muted" | "sync"> = { repeat: true, muted: true, sync: false };

/** A level's file, ready to draw. */
interface Drawn {
  level: "slide" | "theme";
  /** The file as the quizmaster knows it, for the warning when it fails. */
  name: string;
  url: string;
  video: boolean;
  options: Pick<Background, "repeat" | "muted" | "sync">;
}

/**
 * The background of a stage from its levels (`resolveBackground`): the theme's
 * picture or video, over it the slide style's gradient, and over that the
 * most specific file that has not failed to load. A failed one gives way to the next level and is reported once
 * (BG-9). In the show a video plays as its background options say: looped or
 * once, silent or not, and held while the show holds (`onHold`) when synced
 * (BG-4). Elsewhere it is silent and stands on its first frame, with a mark
 * on the slide's own that it is a video, unless the editor plays it
 * (`playing`).
 */
export function StageBackground(props: { layers: BackgroundLayer[]; mode?: ScreenMode; onHold?: boolean; playing?: boolean }) {
  const { layers, mode = "show", onHold = false, playing = false } = props;
  const { t, fail } = useApp();
  const toUrl = useMediaUrl();
  const files = useFailedFiles();
  const drawn = layers.flatMap((layer): Drawn[] => {
    if (layer.level === "fill") return [];
    if (layer.level === "theme") {
      const { path } = layer.file;
      return [{ level: "theme", name: path, url: themeFileUrl(layer.file), video: isVideo(path), options: THEME_VIDEO }];
    }
    const { background } = layer;
    const url = toUrl(background.file);
    return url ? [{ level: "slide", name: mediaFileName(background.file), url, video: isVideo(background.file), options: background }] : [];
  });
  const loading = drawn.filter((item) => !files.failed(item.url));
  const theme = loading.find((item) => item.level === "theme");
  const own = loading.find((item) => item.level === "slide");
  const fill = layers.find((layer) => layer.level === "fill");
  const show = mode === "show";
  const draw = (item: Drawn, playsHere: boolean) => {
    const onFailed = () => {
      files.fail(item.url);
      if (firstFailure(files.root, item.url)) fail(t(item.level === "theme" ? "themeBackgroundFailed" : "backgroundFailed", { file: item.name }));
    };
    if (!item.video) return <img key={item.url} src={item.url} alt="" onError={onFailed} />;
    return (
      <BackgroundVideo
        key={item.url}
        src={item.url}
        playing={show ? !(item.options.sync && onHold) : playsHere}
        loop={!show || item.options.repeat}
        muted={!show || item.options.muted}
        preload={show ? "auto" : "metadata"}
        onError={onFailed}
      />
    );
  };
  return (
    <>
      {theme && <div className="backdrop">{draw(theme, false)}</div>}
      {fill && <div className="slide-fill" style={{ background: gradientCss(fill.gradient) }} />}
      {own && (
        <div className="slide-background">
          {draw(own, playing)}
          {!show && own.video && <VideoIcon className="background-video-mark" />}
        </div>
      )}
    </>
  );
}

interface BackgroundVideoProps {
  src: string;
  playing: boolean;
  loop: boolean;
  muted: boolean;
  preload: "auto" | "metadata";
  onError: () => void;
}

/**
 * A background video; heard (not `muted`) it sounds at the Volume and Music
 * levels, as every video of the show does. A silent one, as every one in the
 * editor and its thumbnails, asks for no level (a slide's Silent option is
 * set in the editor, so no shown video turns heard or silent).
 */
function BackgroundVideo(props: BackgroundVideoProps) {
  return props.muted ? <VideoElement {...props} /> : <HeardVideo {...props} />;
}

function HeardVideo(props: BackgroundVideoProps) {
  return <VideoElement {...props} level={useMediaLevel()} />;
}

/** The video element; at `level` when one is given. */
function VideoElement(props: BackgroundVideoProps & { level?: number }) {
  const { src, playing, loop, muted, preload, onError, level } = props;
  const video = useRef<HTMLVideoElement>(null);
  useEffect(() => {
    if (video.current && level !== undefined) video.current.volume = level;
  }, [src, level]);
  useEffect(() => {
    const element = video.current;
    if (!element) return;
    if (playing) element.play().catch((e: unknown) => console.error("background video:", e));
    else element.pause();
  }, [playing]);
  return <video ref={video} src={src} loop={loop} muted={muted} playsInline preload={preload} onError={onError} />;
}

/** A picture that shows nothing when its file fails. */
export function Picture({ src }: { src: string }) {
  // A missing file shows nothing rather than a broken-image icon on the projector.
  const [failed, setFailed] = useState(false);
  return failed ? null : <img src={src} alt="" onError={() => setFailed(true)} />;
}
