import type { Connection, Status } from "../api";

/** How long a connection that drops keeps looking connected while it comes back by itself. */
export const GRACE_MS = 4000;

/** Trying to get the connection back. */
const TRYING: ReadonlySet<Connection> = new Set(["connecting", "lost"]);

export type Steady = {
  /** What the window shows. */
  shown: Connection;
  /** Since when a drop has been shown as still connected; null when it is not. */
  heldSince: number | null;
  /** In how many ms to look again (the grace ends then); null when nothing is pending. */
  recheckIn: number | null;
};

/** Whether the MacBook is drawn with its lid closed: whenever the Mac is not there, and only then
 *  (the owner). Connecting it is still closed, so the lid opening says it connected. */
export function lidClosed(s: Pick<Status, "connection" | "state">): boolean {
  return s.connection !== "connected" && s.state !== "connected";
}

/** What the window shows for the connection, at `at` (ms): a connection that drops from connected
 *  to trying again still shows as connected for `grace`, so one that is back within it never
 *  flashes "Connecting". Only the look: whatever the app does goes by the real status. Anything
 *  else (an end for good, a disconnect) shows at once. */
export function steadyConnection(
  shownBefore: Connection,
  heldSince: number | null,
  now: Connection,
  at: number,
  grace: number = GRACE_MS,
): Steady {
  if (TRYING.has(now) && shownBefore === "connected") {
    const since = heldSince ?? at;
    const left = grace - (at - since);
    if (left > 0) return { shown: "connected", heldSince: since, recheckIn: left };
  }
  return { shown: now, heldSince: null, recheckIn: null };
}
