import type { CSSProperties, InputHTMLAttributes } from "react";

/**
 * Every slider of the app: a range input drawn by the app (`styles.css`,
 * `.slider`), not by the system. The system's slider in the macOS web view
 * stops its knob short of the track's end at the maximum while the lit part
 * of the track runs on past it; the app's knob travels the whole track and
 * the lit part (`--level`, 0 to 1) ends at the knob's middle, on every OS.
 */
export function Slider(props: Omit<InputHTMLAttributes<HTMLInputElement>, "type" | "value" | "min" | "max"> & { value: number; min: number; max: number }) {
  const { value, min, max, step, className, style, ...rest } = props;
  return (
    <input
      {...rest}
      type="range"
      min={min}
      max={max}
      step={step}
      value={value}
      className={className ? `slider ${className}` : "slider"}
      style={{ ...style, "--level": sliderLevel(value, min, max, step === "any" ? undefined : Number(step ?? 1)) } as CSSProperties}
    />
  );
}

/**
 * How far along [min, max] the knob stands for `value`, from 0 to 1 (0 for
 * an empty range). With a `step`, at the step the browser draws the knob on:
 * the nearest one, and no further than the last step within `max` (a video
 * of 1,050 ms with 100 ms steps ends its knob at 1,000).
 */
export function sliderLevel(value: number, min: number, max: number, step?: number): number {
  if (!(max > min)) return 0;
  let shown = Math.min(max, Math.max(min, value));
  if (step !== undefined && step > 0) {
    const last = min + Math.floor((max - min) / step) * step;
    shown = Math.min(last, min + Math.round((shown - min) / step) * step);
  }
  return (shown - min) / (max - min);
}
