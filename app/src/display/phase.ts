// What the display window shows under the stream. Pure, for the tests.

/** What shows: Starting while a display starts (the stream not in yet), why it failed, or
 *  nothing (the stream is in, or no display runs and the window waits hidden: nothing may
 *  animate there, a spinner in it kept the GPU busy, round 5). */
export function placeholderShows(state: string | undefined, viewer: boolean): "starting" | "failed" | "nothing" {
  if (state === "failed") return "failed";
  if (viewer) return "nothing";
  return state === "connecting" || state === "connected" ? "starting" : "nothing";
}
