import type { Quality } from "../api";

export type Res = { w: number; h: number };

const RESOLUTIONS: Res[] = [
  { w: 1920, h: 1080 },
  { w: 2560, h: 1440 },
  { w: 3440, h: 1440 },
  { w: 3840, h: 2160 },
];
const FPS = [30, 60, 120];

export const resKey = (r: Res) => `${r.w}x${r.h}`;
export const resLabel = (r: Res) => `${r.w} × ${r.h}`;
export const fpsLabel = (n: number) => `${n} fps`;

/** The quality levels, from the lightest to the best: the slider's positions, in order. */
export const QUALITIES: Quality[] = ["light", "balanced", "high", "best"];
export const qualityLabel = (q: Quality) => q.charAt(0).toUpperCase() + q.slice(1);
/** The level's place on the slider. One the page does not know shows as High, the default. */
export const qualityIndex = (q: Quality) => {
  const i = QUALITIES.indexOf(q);
  return i < 0 ? QUALITIES.indexOf("high") : i;
};

export function resolutionOptions(cur: Res): Res[] {
  return RESOLUTIONS.some((r) => r.w === cur.w && r.h === cur.h)
    ? RESOLUTIONS
    : [...RESOLUTIONS, cur].sort((a, b) => a.w * a.h - b.w * b.h);
}
export const fpsOptions = (cur: number): number[] => (FPS.includes(cur) ? FPS : [...FPS, cur].sort((a, b) => a - b));
