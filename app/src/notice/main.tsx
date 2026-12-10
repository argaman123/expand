import { StrictMode, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { listen } from "@tauri-apps/api/event";
import "../brand.css";
import "./notice.css";

/** The notice over the display: a small pill while the connection to the Mac is slow, in place of
 *  Moonlight's red warning. When it shows and where is the app's (notice.rs, `notice-slow`). */
function Notice() {
  const [slow, setSlow] = useState(false);
  useEffect(() => {
    let alive = true;
    let unlisten: (() => void) | undefined;
    void listen<boolean>("notice-slow", (e) => alive && setSlow(e.payload)).then((u) => {
      if (alive) unlisten = u;
      else u();
    });
    return () => {
      alive = false;
      unlisten?.();
    };
  }, []);
  return (
    <div className={`ex-notice${slow ? " ex-on" : ""}`} role="status">
      <svg className="ex-signal" viewBox="0 0 14 12" aria-hidden="true">
        <rect x="0" y="8" width="3" height="4" rx="1" className="ex-lit" />
        <rect x="5.5" y="4" width="3" height="8" rx="1" />
        <rect x="11" y="0" width="3" height="12" rx="1" />
      </svg>
      Slow connection
    </div>
  );
}

// In a plain browser while developing, a stand-in for the Tauri runtime (never in a build).
const runtime = import.meta.env.DEV && !("__TAURI_INTERNALS__" in window) ? import("../dev/mockTauri") : Promise.resolve();
void runtime.then(() =>
  createRoot(document.getElementById("root")!).render(
    <StrictMode>
      <Notice />
    </StrictMode>,
  ),
);
