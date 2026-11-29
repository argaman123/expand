import type { CSSProperties } from "react";

/** The screens' picture (round 6, the owner's pick J "Bloom"): a few large, soft areas of colour
 *  over a violet base, each swelling and shrinking at its own pace, so the screens feel alive
 *  without a direction to them (the owner: "growing and shrinking shapes… more dynamic", nothing
 *  diagonal). Each area: where its middle is (x, y, as shares of the picture), its width (a share
 *  of the picture's width; it is about round), its colour, how strong, the seconds of one swell,
 *  where in the swell it starts, and the scale it swells between. The light version, for the Mac's
 *  own screen (the MacBook's lid, the Mac's display on a monitor), is the same shapes in pastel. */
type Area = { x: number; y: number; w: number; dark: string; light: string; a: number; s: number; at: number; from: number; to: number };
const AREAS: Area[] = [
  { x: 16, y: 30, w: 74, dark: "70 150 255", light: "150 205 255", a: 0.58, s: 17, at: -3, from: 0.65, to: 1.25 },
  { x: 84, y: 26, w: 72, dark: "160 96 250", light: "200 160 255", a: 0.58, s: 20, at: -11, from: 0.65, to: 1.3 },
  { x: 52, y: 96, w: 70, dark: "220 104 230", light: "245 175 240", a: 0.42, s: 15, at: -7, from: 0.6, to: 1.3 },
  { x: 40, y: 50, w: 40, dark: "90 200 255", light: "180 228 255", a: 0.28, s: 13, at: -2, from: 0.6, to: 1.4 },
];

/** The picture, placed by `style` (on the monitors, one picture spanning them all: Desk.tsx). */
export function Wall({ light = false, style }: { light?: boolean; style?: CSSProperties }) {
  return (
    <div className={`ex-wall-pic${light ? " light" : ""}`} style={style} aria-hidden>
      {AREAS.map((b, i) => (
        <i
          key={i}
          className="ex-bloom"
          style={{
            left: `${b.x}%`, top: `${b.y}%`, width: `${b.w}%`,
            "--c": light ? b.light : b.dark, "--a": light ? Math.min(0.85, b.a + 0.2) : b.a,
            "--s0": b.from, "--s1": b.to, animationDuration: `${b.s}s`, animationDelay: `${b.at}s`,
          } as CSSProperties}
        />
      ))}
    </div>
  );
}
