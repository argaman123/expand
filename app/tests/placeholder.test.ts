import { test } from "node:test";
import assert from "node:assert/strict";
import { placeholderShows } from "../src/display/phase.ts";

test("while the display starts, the window shows Starting", () => {
  assert.equal(placeholderShows("connecting", false), "starting");
  assert.equal(placeholderShows("connected", false), "starting");
});

test("with the stream in, nothing shows over it", () => {
  assert.equal(placeholderShows("connected", true), "nothing");
});

test("a failure shows why", () => {
  assert.equal(placeholderShows("failed", false), "failed");
});

// Round 5: the window is kept, hidden, while no display runs; a spinner in it kept the GPU busy.
test("with no display running, nothing shows (nothing animates in the hidden window)", () => {
  assert.equal(placeholderShows("disconnected", false), "nothing");
  assert.equal(placeholderShows(undefined, false), "nothing");
});
