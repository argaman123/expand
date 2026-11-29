// The display's options as the pages offer them. Run with `npm test` (Node's own runner, which strips the types).
import { test } from "node:test";
import assert from "node:assert/strict";
import { QUALITIES, qualityIndex, qualityLabel } from "../src/pc/displayOptions.ts";

test("the quality levels go from the lightest to the best", () => {
  assert.deepEqual(QUALITIES, ["light", "balanced", "high", "best"]);
  assert.deepEqual(QUALITIES.map(qualityLabel), ["Light", "Balanced", "High", "Best"]);
});

// The slider's position is the level's place in the list; a level the page does not know (from a
// newer backend) shows as High, the default, rather than moving the slider off its track.
test("a level's place on the slider", () => {
  assert.deepEqual(QUALITIES.map(qualityIndex), [0, 1, 2, 3]);
  assert.equal(qualityIndex("ultra" as never), 2);
});
