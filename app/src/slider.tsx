import type { CSSProperties, InputHTMLAttributes } from "react";

/**
 * Every slider of the app: a range input drawn by the app (`styles.css`,
 * `.slider`), not by the system. The system's slider in the macOS web view
 * stops its knob short of the track's end at the maximum while the lit part
 * of the track runs on past it; the app's knob travels the whole track and
 * the lit part (`--level`, 0 to 1) ends at the knob's middle, on every OS.
 */
export function Slider(props: Omit<InputHTMLAttributes<HTMLInputElement>, "type" | "value" | "min" | "max"> & { value: number; min: number; max: number }) {
  const { value, min, max, className, style, ...rest } = props;
  return (
    <input
      {...rest}
      type="range"
      min={min}
      max={max}
      value={value}
      className={className ? `slider ${className}` : "slider"}
      style={{ ...style, "--level": sliderLevel(value, min, max) } as CSSProperties}
    />
  );
}

/** How far along [min, max] `value` stands, from 0 to 1 (0 for an empty range). */
export function sliderLevel(value: number, min: number, max: number): number {
  if (!(max > min)) return 0;
  return Math.min(1, Math.max(0, (value - min) / (max - min)));
}
