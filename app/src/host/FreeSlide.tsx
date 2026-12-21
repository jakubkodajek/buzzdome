import { useContext, useLayoutEffect, useRef, type CSSProperties, type ReactNode, type RefObject } from "react";
import { useApp } from "../app-context";
import { mediaFileName, useMediaUrl } from "../media";
import { firstFailure, useFailedFiles, type ScreenMode } from "../slide-media";
import { useTheme } from "../theme/context";
import { textStyleCss } from "../theme/slide-style";
import type { Frame, SlidePart } from "../types";
import { breakLongWords, fitApart, FitReport, overflowsBox, tooWide, type FitPart } from "./fit-text";
import { type PlacedObject } from "./layout";

/** What a slide draws for each of its parts in a free layout; a part it does not have now (no picture) draws nothing. */
export type FreeParts = Partial<Record<SlidePart, ReactNode>>;

/**
 * The height of a question's bar (slide.css `.info-panel`): its frame
 * scales the bar to its height, so a lower frame draws a smaller clock.
 */
const TIMER_BAR_HEIGHT = 160;

/**
 * A slide drawn in its free layout (`placedObjects`): each object in its
 * frame, back to front, then `overlays` over them all (the buzz bar). A
 * text that does not fit its frame is drawn smaller (`useFitFrames`); a
 * picture or a video is drawn whole within its frame. `fit` is what the
 * slide shows, so the frames are fitted again when it changes. Each
 * object is marked for the editor: a part as the part it is
 * (`partElement`), an object of the layout's own as `item-<place>`.
 */
export function FreeSlide(props: {
  className: string;
  objects: PlacedObject[];
  parts: FreeParts;
  /** The element the editor selects for a part. */
  partElement: (part: SlidePart) => string;
  mode: ScreenMode;
  fit: unknown[];
  overlays?: ReactNode;
}) {
  const { className, objects, parts, partElement, mode, fit, overlays } = props;
  const { t } = useApp();
  const screen = useRef<HTMLDivElement>(null);
  const themeId = useTheme()?.id ?? null;
  useFitFrames(screen, JSON.stringify([...fit, objects, themeId]));
  return (
    <div ref={screen} className={`free-slide ${className}`}>
      {objects.map((object) => {
        switch (object.kind) {
          case "part": {
            const drawn = parts[object.part];
            if (drawn === undefined || drawn === null || drawn === false) return null;
            const element = partElement(object.part);
            if (object.part === "timer") {
              const scale = object.frame.h / TIMER_BAR_HEIGHT;
              return (
                <div key={`part-${object.part}`} className="free-box free-timer" data-element={element} style={frameStyle(object.frame)}>
                  <div className="free-scaled" style={{ width: object.frame.w / scale, height: TIMER_BAR_HEIGHT, transform: `scale(${scale})` }}>
                    {drawn}
                  </div>
                </div>
              );
            }
            if (object.part === "media") {
              return (
                <div key="part-media" className="free-box free-media" style={frameStyle(object.frame)}>
                  {drawn}
                </div>
              );
            }
            return (
              <FitBox key={`part-${object.part}`} className={`free-box free-${object.part}`} element={element} frame={object.frame}>
                {drawn}
              </FitBox>
            );
          }
          case "picture":
            return <FreePicture key={`item-${object.item}`} file={object.file} frame={object.frame} element={`item-${object.item}`} mode={mode} />;
          case "text":
            return (
              <FitBox key={`item-${object.item}`} className="free-box free-text-box" element={`item-${object.item}`} frame={object.frame}>
                <p className="slide-text free-text" style={textStyleCss(object.style, "text")}>
                  {object.text || (mode !== "preview" ? "" : <span className="placeholder">{t("textBoxPlaceholder")}</span>)}
                </p>
              </FitBox>
            );
        }
      })}
      {overlays}
    </div>
  );
}

/** Where a frame puts its box on the stage. */
function frameStyle({ x, y, w, h }: Frame): CSSProperties {
  return { left: x, top: y, width: w, height: h };
}

/**
 * A box whose content is drawn smaller when it does not fit
 * (`useFitFrames`): the content is laid out in a box larger by the scale
 * and scaled down into the frame, so its text wraps as it would at the
 * smaller size.
 */
function FitBox({ className, element, frame, children }: { className: string; element: string; frame: Frame; children: ReactNode }) {
  return (
    <div className={className} data-element={element} style={frameStyle(frame)}>
      <div className="free-fit" data-width={frame.w} data-height={frame.h}>
        {children}
      </div>
    </div>
  );
}

/**
 * A picture of the layout's own, whole within its frame. A file that does
 * not load shows nothing in the show, where the Director is told once for
 * each file (`firstFailure`, as `SlideMedia`); the editor names it in its
 * frame, so it can be picked again.
 */
function FreePicture({ file, frame, element, mode }: { file: string; frame: Frame; element: string; mode: ScreenMode }) {
  const { t, fail } = useApp();
  const url = useMediaUrl()(file);
  const files = useFailedFiles();
  const failed = url === null || files.failed(url);
  const onError = () => {
    if (url === null) return;
    files.fail(url);
    if (mode === "show" && firstFailure(files.root, url)) fail(t("slideMediaFailed", { file: mediaFileName(file) }));
  };
  return (
    <div className="free-box free-picture" data-element={element} style={frameStyle(frame)}>
      {!failed && <img key={url} src={url} alt="" onError={onError} />}
      {failed && mode !== "show" && (
        <span className="free-picture-missing">
          {mediaFileName(file)}: {t("mediaMissing")}
        </span>
      )}
    </div>
  );
}

/** A fitted box's texts whose words must fit its width: its bare texts, and its answers' tiles (with their texts in them). */
const WORDED = ".slide-title, .slide-text, .question-text, .explanation-text, .explained-question, .answer";

/**
 * How far past its box, as a share of its font size, a free box's word may
 * reach: none (a pixel), as it is drawn unbroken (slide.css) rather than
 * broken at its last letter.
 */
const NO_OVERHANG = 0;

/** The texts of a fitted box whose words must fit their width (`WORDED`). */
function wordedIn(box: HTMLElement): HTMLElement[] {
  return [...box.querySelectorAll<HTMLElement>(WORDED)];
}

/**
 * Whether a fitted box's content does not fit it: taller than the box by
 * more than its letters' overhang (`overflowsBox`), an answer's text
 * taller than its tile, or a text wider than its box (`tooWide`): while the
 * box is fitted its words are kept whole (slide.css, `.fitting`), so a word
 * too long for it counts, as on a slide laid out by its type. Marks drawn
 * past a tile's corner (the tick of a right answer) are no text that does
 * not fit.
 */
function overflows(box: HTMLElement): boolean {
  const text = box.firstElementChild ?? box;
  if (overflowsBox({ scrollHeight: box.scrollHeight, clientHeight: box.clientHeight, fontSizePx: parseFloat(getComputedStyle(text).fontSize) || 0 })) return true;
  const tall = [...box.querySelectorAll<HTMLElement>(".answer")].some((tile) => {
    const text = tile.querySelector<HTMLElement>(".answer-text");
    return text !== null && (text.offsetTop < -1 || text.offsetTop + text.offsetHeight > tile.clientHeight + 1);
  });
  return tall || wordedIn(box).some((text) => tooWide(text, NO_OVERHANG));
}

/** Draws `box` (a `.free-fit`) at `scale`: laid out larger by it and scaled down into its frame. */
function setScale(box: HTMLElement, scale: number) {
  // Read by the editor, which notes a text drawn much smaller than set.
  box.dataset.scale = String(scale);
  box.style.width = `${Number(box.dataset.width) / scale}px`;
  box.style.height = `${Number(box.dataset.height) / scale}px`;
  box.style.transform = scale === 1 ? "" : `scale(${scale})`;
}

/**
 * Fits each box of a free layout on its own (`fitApart`): as large as its
 * content fits with its words whole, down to the floor (`MIN_FIT`), where
 * a word too long for its box may break. Fitted again when `content`
 * changes and once a font has loaded; a box that still does not fit at the
 * floor is told to `FitReport`, so the editor warns.
 */
function useFitFrames(screen: RefObject<HTMLElement | null>, content: string) {
  const report = useContext(FitReport);
  useLayoutEffect(() => {
    const element = screen.current;
    if (!element) return;
    const fit = () => {
      const boxes = [...element.querySelectorAll<HTMLElement>(".free-fit")];
      // Measured with their words whole, not as the last fit let them break.
      for (const box of boxes) for (const text of wordedIn(box)) text.removeAttribute("data-break-words");
      const parts = boxes.map(
        (box): FitPart => ({
          set: (scale) => setScale(box, scale),
          overflows: () => overflows(box),
          breakWords: () => breakLongWords(wordedIn(box), NO_OVERHANG),
        }),
      );
      // Words kept whole: slide.css, `.fitting`.
      fitApart(parts, (keep) => element.classList.toggle("fitting", keep));
      // As drawn, where a word too long for its box at the floor breaks inside it; named by its element, so the editor says which box it is.
      const tooFull = boxes.find(overflows);
      report?.(tooFull ? (tooFull.parentElement?.dataset.element ?? "slide") : null);
    };
    fit();
    document.fonts?.addEventListener("loadingdone", fit);
    return () => {
      document.fonts?.removeEventListener("loadingdone", fit);
      report?.(null);
    };
  }, [screen, content, report]);
}
