import { useEffect, useRef, useState } from "react";
import { Slider } from "@fluentui/react-components";
import type { Quality } from "../api";
import { QUALITIES, qualityIndex, qualityLabel } from "./displayOptions";
import "./quality.css";

/** The Quality control (the display panel's and the full-screen bar's): a slider the user pulls
 *  through the four levels, from Smoother to Sharper (round 6, the owner's pick B); the level's
 *  name is said to screen readers only. Every save restarts a running
 *  stream, so the level is saved once, when the slider is let go (or its key comes up), not at
 *  each step it passes. */
export function QualitySlider({ id, quality, onPick }: { id: string; quality: Quality; onPick: (q: Quality) => void }) {
  const [shown, setShown] = useState(() => qualityIndex(quality));
  const shownRef = useRef(shown);
  // The level last saved or asked for: letting go again (or a key coming up) before the status
  // catches up must not save it a second time.
  const sent = useRef(quality);
  useEffect(() => {
    sent.current = quality;
    shownRef.current = qualityIndex(quality);
    setShown(shownRef.current);
  }, [quality]);
  const commit = () => {
    const q = QUALITIES[shownRef.current];
    if (q && q !== sent.current) {
      sent.current = q;
      onPick(q);
    }
  };
  const name = qualityLabel(QUALITIES[shown]);
  return (
    <span className="ex-quality">
      <Slider
        id={id} size="small" min={0} max={QUALITIES.length - 1} step={1} value={shown}
        aria-valuetext={name}
        onChange={(_, d) => {
          shownRef.current = d.value;
          setShown(d.value);
        }}
        onPointerUp={commit}
        onKeyUp={commit}
        onBlur={commit}
      />
      <span className="ex-quality-ends" aria-hidden><span>Smoother</span><span>Sharper</span></span>
    </span>
  );
}
