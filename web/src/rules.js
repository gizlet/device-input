// The mapping rules, the same as the Rust crate's: spec/ defines them and
// spec/cases.json tests both.
import { BUTTONS, DEFAULT, KEYS, POSITIONS, RESERVED, TARGETS } from "./spec.js";

export { BUTTONS, KEYS, POSITIONS, RESERVED, TARGETS };
export const DEFAULT_DEADZONE = [DEFAULT.sticks.left.deadzone, DEFAULT.sticks.right.deadzone];
const LEFT_TRIGGER = POSITIONS.indexOf("left_trigger");
const SOUTH = POSITIONS.indexOf("south");
const EAST = POSITIONS.indexOf("east");
const reserved = new Set(RESERVED);

export const keyIndex = (name) => { const i = KEYS.indexOf(name); return i < 0 ? undefined : i; };
export const positionIndex = (name) => { const i = POSITIONS.indexOf(name); return i < 0 ? undefined : i; };
export const isReserved = (code) => reserved.has(code);

function indexes(names, index) {
  const out = [];
  for (const name of names) {
    const i = typeof name === "string" ? index(name) : undefined;
    if (i !== undefined && !out.includes(i)) out.push(i);
  }
  return out;
}

function listed(section, target) {
  const value = section?.[target];
  return Array.isArray(value) ? value : undefined;
}

/** The mapping with nothing changed. */
export function defaultConfig() {
  return {
    keyboard: TARGETS.map((t) => indexes(DEFAULT.keyboard[t] ?? [], keyIndex)),
    gamepad: TARGETS.slice(0, BUTTONS).map((t) => indexes(DEFAULT.gamepad[t] ?? [], positionIndex)),
    deadzone: [...DEFAULT_DEADZONE],
    fromFile: false,
  };
}

/**
 * A configuration's mapping: the defaults with each target it lists replaced.
 * Takes a file's text or its parsed JSON. Reserved keys are dropped; a target
 * whose listed keys were all reserved keeps its defaults. Anything that is
 * not a version 1 configuration gives the defaults; the result counts as
 * coming from a file either way, so the A/B swap does not apply.
 */
export function parseConfig(source) {
  const config = { ...defaultConfig(), fromFile: true };
  let root = source;
  if (typeof source === "string") {
    try { root = JSON.parse(source); } catch { return config; }
  }
  if (!root || typeof root !== "object" || Array.isArray(root) || root.version !== 1) return config;
  if (root.keyboard && typeof root.keyboard === "object") {
    TARGETS.forEach((target, t) => {
      const names = listed(root.keyboard, target);
      if (!names) return;
      const known = indexes(names, keyIndex);
      const allowed = known.filter((k) => !reserved.has(KEYS[k]));
      if (allowed.length === 0 && known.length > 0) return;
      config.keyboard[t] = allowed;
    });
  }
  if (root.gamepad && typeof root.gamepad === "object") {
    TARGETS.slice(0, BUTTONS).forEach((target, t) => {
      const names = listed(root.gamepad, target);
      if (names) config.gamepad[t] = indexes(names, positionIndex);
    });
  }
  ["left", "right"].forEach((side, s) => {
    const dead = root.sticks?.[side]?.deadzone;
    if (typeof dead === "number" && Number.isFinite(dead)) config.deadzone[s] = Math.min(0.9, Math.max(0, dead));
  });
  return config;
}

/** Gizlet OS's A/B setting: the controllers' right and bottom face buttons trade places, unless a file decides them. */
export function swapAB(config, swap) {
  if (!swap || config.fromFile) return config;
  return {
    ...config,
    gamepad: config.gamepad.map((list) => list.map((p) => (p === EAST ? SOUTH : p === SOUTH ? EAST : p))),
  };
}

/** The configuration as an input.json, listing every target and both dead zones. */
export function toFile(config) {
  const keyboard = {};
  const gamepad = {};
  TARGETS.forEach((t, i) => { keyboard[t] = config.keyboard[i].map((k) => KEYS[k]); });
  TARGETS.slice(0, BUTTONS).forEach((t, i) => { gamepad[t] = config.gamepad[i].map((p) => POSITIONS[p]); });
  return {
    version: 1, keyboard, gamepad,
    sticks: { left: { deadzone: config.deadzone[0] }, right: { deadzone: config.deadzone[1] } },
  };
}

/** A pad with nothing pressed: buttons by POSITIONS, axes left x, y, right x, y, left and right trigger. */
export const emptyPad = () => ({ buttons: new Array(POSITIONS.length).fill(false), axes: [0, 0, 0, 0, 0, 0] });

export function mergePads(pads) {
  const pad = emptyPad();
  for (const each of pads) {
    each.buttons.forEach((down, i) => { if (down) pad.buttons[i] = true; });
    each.axes.forEach((v, i) => { if (Math.abs(v) > Math.abs(pad.axes[i])) pad.axes[i] = v; });
  }
  return pad;
}

/** A stick past a round dead zone. */
export function deadzone([x, y], dead) {
  const magnitude = Math.hypot(x, y);
  if (magnitude <= dead || magnitude === 0) return [0, 0];
  const scale = Math.min((magnitude - dead) / (1 - dead), 1) / magnitude;
  return [x * scale, y * scale];
}

/**
 * The Gizlet buttons, sticks and triggers for a frame. `raw.keys` is a Set
 * of KeyboardEvent.code names held, `raw.pads` a list of pads.
 */
export function resolve(config, raw) {
  const keys = raw.keys ?? new Set();
  const held = (t) => config.keyboard[t].some((k) => keys.has(KEYS[k]));
  const pad = mergePads(raw.pads ?? []);
  const value = (p) => (p >= LEFT_TRIGGER ? pad.axes[4 + p - LEFT_TRIGGER] : pad.buttons[p] ? 1 : 0);
  const buttons = new Array(BUTTONS).fill(false);
  const triggers = [0, 0];
  const L2 = TARGETS.indexOf("l2");
  for (let b = 0; b < BUTTONS; b++) {
    const pressed = config.gamepad[b].reduce((m, p) => Math.max(m, value(p)), held(b) ? 1 : 0);
    buttons[b] = pressed >= 0.5;
    if (b === L2 || b === L2 + 1) triggers[b - L2] = pressed;
  }
  const rawSticks = [];
  const sticks = [];
  for (let s = 0; s < 2; s++) {
    const d = (i) => (held(BUTTONS + 4 * s + i) ? 1 : 0);
    const k = [d(3) - d(2), d(1) - d(0)];
    if (k[0] !== 0 || k[1] !== 0) {
      rawSticks.push(k); sticks.push(k);
    } else {
      const r = [pad.axes[2 * s], pad.axes[2 * s + 1]];
      rawSticks.push(r); sticks.push(deadzone(r, config.deadzone[s]));
    }
  }
  return { buttons, raw: rawSticks, sticks, triggers };
}

/** Buttons as bits, bit n for TARGETS[n]. */
export const bits = (buttons) => buttons.reduce((acc, down, i) => (down ? acc | (1 << i) : acc), 0);
export const fromBits = (value) => Array.from({ length: BUTTONS }, (_, i) => (value >>> i & 1) === 1);
