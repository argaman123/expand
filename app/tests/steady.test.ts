// A connection that drops and comes back within a few seconds never flashes "Connecting".
// Run with `npm test`.
import { test } from "node:test";
import assert from "node:assert/strict";
import { GRACE_MS, lidClosed, steadyConnection } from "../src/pc/steady.ts";

test("a drop from connected still shows connected, with a look again when the grace ends", () => {
  assert.deepEqual(steadyConnection("connected", null, "lost", 1000), { shown: "connected", heldSince: 1000, recheckIn: GRACE_MS });
  assert.deepEqual(steadyConnection("connected", null, "connecting", 1000).shown, "connected");
});

test("back within the grace: it never showed anything but connected", () => {
  let s = steadyConnection("connected", null, "lost", 0);
  s = steadyConnection(s.shown, s.heldSince, "connecting", 1500);
  assert.deepEqual(s, { shown: "connected", heldSince: 0, recheckIn: GRACE_MS - 1500 });
  s = steadyConnection(s.shown, s.heldSince, "connected", 2500);
  assert.deepEqual(s, { shown: "connected", heldSince: null, recheckIn: null });
});

test("still down when the grace ends: it shows as it is", () => {
  const held = steadyConnection("connected", null, "lost", 0);
  assert.deepEqual(steadyConnection(held.shown, held.heldSince, "lost", GRACE_MS), { shown: "lost", heldSince: null, recheckIn: null });
});

test("a second drop after coming back gets a grace of its own", () => {
  let s = steadyConnection("connected", null, "lost", 0);
  s = steadyConnection(s.shown, s.heldSince, "connected", 1000);
  s = steadyConnection(s.shown, s.heldSince, "lost", 60_000);
  assert.deepEqual(s, { shown: "connected", heldSince: 60_000, recheckIn: GRACE_MS });
});

test("only a drop from connected is held: trying from the start, or an end for good, shows at once", () => {
  assert.equal(steadyConnection("off", null, "connecting", 0).shown, "connecting");
  assert.equal(steadyConnection("lost", null, "connecting", 0).shown, "connecting", "already showing the drop");
  for (const end of ["off", "ended_by_mac", "busy", "blocked", "unknown", "version"] as const) {
    assert.equal(steadyConnection("connected", null, end, 0).shown, end, end);
  }
  // Disconnected by hand during the grace: at once.
  const held = steadyConnection("connected", null, "lost", 0);
  assert.equal(steadyConnection(held.shown, held.heldSince, "off", 500).shown, "off");
});

test("the lid is closed until the Mac is connected", () => {
  const closed = (connection: string, state = "disconnected") => lidClosed({ connection, state } as never);
  for (const c of ["off", "unknown", "connecting", "lost"]) assert.equal(closed(c), true, c);
  assert.equal(closed("connected"), false);
  assert.equal(closed("off", "connected"), false, "its display is running here");
});
