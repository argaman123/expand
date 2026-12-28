import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from "react";
import { setPlacement, type Status } from "../api";
import { useMonitors } from "./useMonitors";
import { useHeat } from "./useHeat";
import { showDisplayOn } from "./startGuard";
import { Desktop16Regular } from "@fluentui/react-icons";
import { dragView, edgeFor, layoutDesk, nearestSlot, overlayMonitor, placementSlotId, slotFor, type DeskLayout, type DeskShape, type Rect, type Slot } from "./geometry";
import { ErrorLine, failureText, type Failure } from "./ErrorLine";
import { Wall } from "./Wall";
import { lidClosed } from "./steady";

/** Placed by transform only: a move can glide without laying the page out again. */
const at = (x: number, y: number): CSSProperties => ({ transform: `translate(${x}px, ${y}px)` });
const box = (r: Rect): CSSProperties => ({ ...at(r.x, r.y), width: r.w, height: r.h });
/** The floor line is a 100px hairline stretched to its width, so a change of width glides too. */
const FLOOR_PX = 100;
/** pc.css knobs for trying other proportions (geometry.ts DeskShape); unset, the defaults hold. */
const KNOBS: [keyof DeskShape, string][] = [
  ["neck", "--ex-stand-neck"], ["macW", "--ex-mac-w"], ["macAspect", "--ex-mac-aspect"],
  ["neckW", "--ex-neck-w"], ["baseW", "--ex-base-w"], ["footH", "--ex-foot-h"],
];
function readKnobs(el: Element): Partial<DeskShape> {
  const style = getComputedStyle(el);
  const shape: Partial<DeskShape> = {};
  for (const [key, name] of KNOBS) {
    const v = parseFloat(style.getPropertyValue(name));
    if (Number.isFinite(v) && v >= 0) shape[key] = v;
  }
  return shape;
}

/** The Mac's picture, on its own screen and on the monitor it is shown on; what is on it, and where,
 *  goes by the stage's mode (pc.css .ex-win-b). */
function MacPicture() {
  return (
    <>
      <Wall light />
      <div className="ex-win-w" />
      <div className="ex-win-b" />
      <div className="ex-menubar" />
    </>
  );
}

export function Desk({ status }: { status: Status }) {
  const monitors = useMonitors();
  const ref = useRef<HTMLDivElement>(null);
  const world = useRef<HTMLDivElement>(null);
  const macEl = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ w: 0, h: 0, resizing: true });
  const [shape, setShape] = useState<Partial<DeskShape>>({}); // the drawing's proportions: geometry.ts's, or pc.css's knobs when set
  const pointer = useRef({ x: 0, y: 0 });
  const dragging = useRef(false);
  const [drag, setDrag] = useState<{ x: number; y: number } | null>(null);
  const grab = useRef({ dx: 0, dy: 0 });
  const frozen = useRef<DeskLayout | null>(null); // the layout as the drag began: the places hold still
  const [pending, setPending] = useState<string | null>(null); // the place just dropped on, until the status confirms it
  const [error, setError] = useState<Failure | null>(null);
  const heatEl = useRef<HTMLDivElement>(null);
  // Mirror (round 6): the Mac's screen on a monitor and nothing crossing an edge. The MacBook stays
  // open with the same windows on its screen: a closed lid only means not connected (the owner).
  const mirror = !!status.mirror && (status.state === "connected" || status.state === "connecting");
  // How near the window is to the edge the cursor crosses to the Mac (useHeat sets --ex-heat).
  useHeat([heatEl], monitors, status.placement, status.connection === "connected" && !mirror);

  // While the window is being resized everything follows at once; after that, moves glide.
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    let settle: number | undefined;
    const measure = () => {
      setSize({ w: el.clientWidth, h: el.clientHeight, resizing: true });
      const knobs = readKnobs(el);
      setShape((old) => (JSON.stringify(old) === JSON.stringify(knobs) ? old : knobs));
      window.clearTimeout(settle);
      settle = window.setTimeout(() => setSize((s) => ({ ...s, resizing: false })), 200);
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => {
      ro.disconnect();
      window.clearTimeout(settle);
    };
  }, []);

  // The arrangement is centred round the MacBook where it is going: the place just dropped on, or
  // the one the status has.
  const live = layoutDesk(monitors, size, pending ?? placementSlotId(status.placement, monitors), shape);
  const layout = drag && frozen.current ? frozen.current : live;
  // While dragging, the arrangement zooms out to show every place; the pointer maps back through it.
  const view = drag ? dragView(layout, size) : { s: 1, x: 0, y: 0 };
  const slot = slotFor(status.placement, layout);
  const target = pending ? layout.slots.find((s) => s.id === pending) ?? null : null;
  const here = target ?? slot;
  const pos = drag ?? (here ? { x: here.x, y: here.y } : null);
  const shown = status.state === "connected" ? overlayMonitor(monitors, status.viewer_monitor) : null;
  const windowed = status.settings.window_mode === "windowed";
  const edge = slot && !pending && !drag && !mirror && status.mouse_sharing && status.connection === "connected" ? edgeFor(slot, layout) : null;
  const floorW = layout.floor.w;
  // One wallpaper across every monitor's screen, as one desktop picture spanning the displays:
  // each screen shows its own part of it.
  const span = layout.monitors.length
    ? {
        x: Math.min(...layout.monitors.map((m) => m.x)),
        y: Math.min(...layout.monitors.map((m) => m.y)),
        w: Math.max(...layout.monitors.map((m) => m.x + m.w)) - Math.min(...layout.monitors.map((m) => m.x)),
        h: Math.max(...layout.monitors.map((m) => m.y + m.h)) - Math.min(...layout.monitors.map((m) => m.y)),
      }
    : { x: 0, y: 0, w: 1, h: 1 };
  // The Mac's light: only in through the window's side toward the Mac (round 4, the owner: no
  // spot of light at the edge on the desk too), while connected (dimmer while connecting).
  // None while mirroring: nothing crosses.
  const light = mirror ? "off" : status.connection === "connected" ? "on" : status.connection === "connecting" ? "dim" : "off";
  const heatSide = status.placement.side === "left" ? "left" : status.placement.side === "bottom" ? "bottom" : "right";

  useEffect(() => () => void (dragging.current = false), []); // no frames after unmount

  // The status caught up with the drop (or a dead call never will: let go after a while).
  useEffect(() => {
    if (pending && slot?.id === pending) setPending(null);
  }, [pending, slot?.id]);
  useEffect(() => {
    if (!pending) return;
    const t = window.setTimeout(() => setPending(null), 4000);
    return () => window.clearTimeout(t);
  }, [pending]);

  // The MacBook stays under the pointer while the arrangement zooms out: the pointer is mapped
  // through the zoom as it is drawn this frame (mid-glide too), every frame of the drag.
  const follow = () => {
    const el = world.current;
    const stage = ref.current;
    if (!el || !stage) return;
    const r = stage.getBoundingClientRect();
    const t = getComputedStyle(el).transform;
    const m = t && t !== "none" ? new DOMMatrixReadOnly(t) : new DOMMatrixReadOnly();
    const s = m.a || 1;
    const p = { x: (pointer.current.x - r.left - m.e) / s - grab.current.dx, y: (pointer.current.y - r.top - m.f) / s - grab.current.dy };
    // Drawn this frame (React's render of it can land a frame later, behind the glide).
    if (macEl.current) macEl.current.style.transform = at(p.x, p.y).transform as string;
    setDrag(p);
  };
  const down = (e: React.PointerEvent) => {
    if (!here || e.button !== 0 || drag || mirror) return; // where it sits means nothing while mirroring
    const r = ref.current!.getBoundingClientRect();
    grab.current = { dx: e.clientX - r.left - here.x, dy: e.clientY - r.top - here.y }; // not zoomed yet
    pointer.current = { x: e.clientX, y: e.clientY };
    e.currentTarget.setPointerCapture(e.pointerId);
    frozen.current = live;
    setPending(null);
    setDrag({ x: here.x, y: here.y });
    dragging.current = true;
    const frame = () => {
      if (!dragging.current) return;
      follow();
      requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);
  };
  const move = (e: React.PointerEvent) => {
    if (!drag) return;
    pointer.current = { x: e.clientX, y: e.clientY };
  };
  const up = (e: React.PointerEvent) => {
    dragging.current = false;
    if (!drag) return;
    const best = e.type === "pointerup" ? nearestSlot(layout, drag.x, drag.y) : null;
    frozen.current = null;
    setDrag(null);
    if (!best || best.id === slot?.id) return;
    place(best);
  };
  // A monitor's Show here: the Mac's display there (started, or moved if it is running).
  const canShow = status.connection === "connected" && !drag;
  const showOn = (n: number) => {
    setError(null);
    showDisplayOn(status, n).catch((err) => setError({ text: failureText(err), retry: () => showOn(n) }));
  };
  const place = (to: Slot) => {
    setPending(to.id);
    setPlacement(to.side, to.monitor).then(
      () => setError(null),
      (err) => {
        setPending(null); // snap back
        setError({ text: failureText(err), retry: () => place(to) });
      },
    );
  };

  return (
    <>
    {/* Outside the stage, whose clip would cut it to a box: the light reaches across the window.
        The light in through the window's own side covers the window. */}
    <div ref={heatEl} className={`ex-heat ${light} ${heatSide}`} aria-hidden><div className="ex-heat-light" /></div>
    <div className={`ex-stage mac-${heatSide}${shown == null ? "" : mirror ? " mirrored" : " extended"}${size.resizing ? " ex-still" : ""}`} ref={ref}>
      <div className="ex-world" ref={world} style={{ transform: `translate(${view.x}px, ${view.y}px) scale(${view.s})` }}>
      {layout.monitors.length > 0 && (
        <div className="ex-floor" style={{ transform: `translate(${layout.floor.x}px, ${layout.deskY}px) scaleX(${floorW / FLOOR_PX})` }} />
      )}
      {layout.slots.map((s) => (
        <div key={s.id} className={`ex-slot${drag ? " visible" : ""}`} style={{ ...at(s.x, s.y), width: layout.mac.w, height: layout.mac.h }} />
      ))}
      {layout.monitors.map((m) => (
        <div key={m.number} className={`ex-desk-mon${canShow && shown !== m.number ? " can-show" : ""}`}>
          <div className="ex-neck" style={box(m.neck)} />
          <div className="ex-foot" style={box(m.base)} />
          <div className="ex-bezel" style={box(m)}>
            <div className="ex-scr">
              <div className="ex-wall">
                <Wall style={{ left: span.x - m.x, top: span.y - m.y, width: span.w, height: span.h }} />
              </div>
              <div className={`ex-macscreen${shown === m.number ? " on" : ""}${windowed ? " windowed" : ""}`}>
                <MacPicture />
              </div>
              {/* Inside the screen, so the layer is cut to it exactly. */}
              {canShow && shown !== m.number && (
                <button type="button" className="ex-showhere" aria-label={`Show here, monitor ${m.number}`} onClick={() => showOn(m.number)}>
                  <Desktop16Regular />Show here
                </button>
              )}
            </div>
            <span className={`ex-num${shown === m.number ? " sel" : ""}`}>{m.number}</span>
          </div>
        </div>
      ))}
      <div className={`ex-edge${edge ? ` on ${slot?.side ?? ""}` : ""}${edge && edge.w > edge.h ? " across" : ""}`} style={edge ? box(edge) : undefined}><i /></div>
      {pos && (
        <div
          ref={macEl}
          className={`ex-mac${drag ? " dragging" : ""}${lidClosed(status) ? " closed" : ""}${mirror ? " fixed" : ""}`}
          style={{ ...at(pos.x, pos.y), width: layout.mac.w, height: layout.mac.h, "--mw": `${layout.mac.w}px`, "--mh": `${layout.mac.h}px` } as CSSProperties}
          onPointerDown={down}
          onPointerMove={move}
          onPointerUp={up}
          onPointerCancel={up}
          onLostPointerCapture={up}
        >
          <div className="ex-mac-body">
            <div className="ex-rig">
              <div className="ex-lip"><i /></div>
              <div className="ex-deck" />
              <div className="ex-lid">
                <div className="ex-lid-back" />
                <div className="ex-lid-face"><div className="ex-lid-scr"><MacPicture /><i /></div></div>
                <div className="ex-lid-edge" />
              </div>
            </div>
          </div>
        </div>
      )}
      </div>
      {error && <ErrorLine className="ex-desk-err" failure={error} />}
    </div>
    </>
  );
}
