// Runs spec/cases.json against the browser rules, in Node.
import { readFileSync } from "node:fs";
import { test } from "node:test";
import assert from "node:assert/strict";
import { defaultConfig, emptyPad, isReserved, parseConfig, positionIndex, resolve, swapAB, TARGETS, toFile } from "../src/rules.js";
import { DEFAULT } from "../src/spec.js";

const cases = JSON.parse(readFileSync(new URL("../../spec/cases.json", import.meta.url), "utf8")).cases;
const AXES = ["left_x", "left_y", "right_x", "right_y", "left_trigger", "right_trigger"];
const close = (a, b) => Math.abs(a - b) < 1e-4;

for (const c of cases) {
  test(c.name, () => {
    const config = swapAB(c.config === null ? defaultConfig() : parseConfig(c.config), c.swap_ab === true);
    const pads = (c.input.pads ?? []).map((p) => {
      const pad = emptyPad();
      for (const b of p.buttons ?? []) pad.buttons[positionIndex(b)] = true;
      AXES.forEach((a, i) => { pad.axes[i] = p.axes?.[a] ?? 0; });
      return pad;
    });
    const mapped = resolve(config, { keys: new Set(c.input.keys ?? []), pads });
    const got = TARGETS.filter((_, i) => mapped.buttons[i]).sort();
    assert.deepEqual(got, [...c.expect.buttons].sort(), "buttons");
    ["left", "right"].forEach((side, s) => {
      const want = c.expect[`${side}_stick`] ?? [0, 0];
      assert.ok(close(mapped.sticks[s][0], want[0]) && close(mapped.sticks[s][1], want[1]), `${side} stick ${mapped.sticks[s]}`);
      const raw = c.expect[`${side}_raw`];
      if (raw) assert.ok(close(mapped.raw[s][0], raw[0]) && close(mapped.raw[s][1], raw[1]), `${side} raw ${mapped.raw[s]}`);
    });
    ["l2", "r2"].forEach((t, i) => assert.ok(close(mapped.triggers[i], c.expect[t] ?? 0), `${t} ${mapped.triggers[i]}`));
  });
}

test("the default file is the default", () => {
  assert.deepEqual({ ...parseConfig(DEFAULT), fromFile: false }, defaultConfig());
  assert.deepEqual(toFile(defaultConfig()), DEFAULT);
});

test("no default uses a reserved key", () => {
  for (const [, keys] of Object.entries(DEFAULT.keyboard)) for (const k of keys) assert.ok(!isReserved(k), k);
});
