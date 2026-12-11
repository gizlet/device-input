// The host side: the page that owns the window and its focus (the gizlet.io
// player, or a game page running on its own). It reads the keyboard, the
// Gamepad API and the on-screen buttons, maps them, and hands each frame's
// state to the game.
import {
  BUTTONS, bits, defaultConfig, emptyPad, isReserved, KEYS, parseConfig, positionIndex, resolve, swapAB, TARGETS,
} from "./rules.js";

// L2's bit; R2's is the next (the Gizlet buttons' order, spec/names.json).
const L2_BIT = 10;

export const PROTOCOL = "gizlet-input/v1";
/** The most characters of saves the player keeps for one game. */
export const MAX_SAVES = 2_000_000;

/** W3C standard gamepad button indexes, as positions. */
const STANDARD = [
  "south", "east", "west", "north", "left_shoulder", "right_shoulder", "left_trigger", "right_trigger",
  "back", "start", "left_stick", "right_stick", "dpad_up", "dpad_down", "dpad_left", "dpad_right", "guide",
];
const LEFT_TRIGGER_AXIS = 4;
const known = new Set(KEYS);

const clampUnit = (v) => (Number.isFinite(v) ? Math.min(1, Math.max(0, v)) : 0);

function hasRumbleActuator(pad) {
  const act = pad?.vibrationActuator;
  if (!act || typeof act.playEffect !== "function") return false;
  return !Array.isArray(act.effects) || act.effects.includes("dual-rumble");
}

function invokeActuator(fn) {
  try {
    Promise.resolve(fn()).catch(() => {});
  } catch { /* ignore unsupported or disconnected actuators */ }
}

/** A Gamepad API gamepad as a pad, by position. Only the standard mapping names buttons by position. */
export function readGamepad(gamepad) {
  const pad = emptyPad();
  if (!gamepad || gamepad.mapping !== "standard") return pad;
  gamepad.buttons.forEach((button, i) => {
    const name = STANDARD[i];
    if (!name) return;
    if (name === "left_trigger" || name === "right_trigger") {
      pad.axes[LEFT_TRIGGER_AXIS + (name === "right_trigger" ? 1 : 0)] = Math.min(1, Math.max(0, button.value));
    } else if (button.pressed) {
      pad.buttons[positionIndex(name)] = true;
    }
  });
  for (let a = 0; a < 4; a++) pad.axes[a] = Math.min(1, Math.max(-1, gamepad.axes[a] ?? 0));
  return pad;
}

const editable = (target) => target?.closest?.("input, textarea, select, [contenteditable=''], [contenteditable=true]");

/**
 * Starts reading the controls.
 *
 * - `config`: an input.json (text or object), or nothing for the defaults.
 * - `swapAB`: Gizlet OS's A/B setting; ignored when `config` is given.
 * - `allowKeyboardWithPad`: map the keyboard even when a gamepad is connected
 *   (used on the controller mapping test page).
 * - `target`: where keys are read, `window` by default.
 * - `onState(state)`: called whenever the state changes, and with each press.
 *
 * Returns the host: `press(source, button)` and `release(source)` for
 * on-screen buttons, `setConfig`, `setTextMode` (no-op for older callers),
 * `keysFor(button)`, `state()` and `stop()`.
 */
export function createHost(options = {}) {
  const {
    config, swapAB: swap = false, allowKeyboardWithPad = false, target = globalThis, onState,
  } = options;
  let mapping = swapAB(config == null ? defaultConfig() : parseConfig(config), swap);
  const keys = new Set();
  const tappedKeys = new Set();
  const touch = new Map();
  let touchTaps = 0;
  let padTaps = emptyPad();
  let lastPads = [];
  let last = "";
  let lastRumbleCap = null;
  let lastActive = true;
  let frame = 0;
  let current = {
    buttons: 0, presses: 0, sticks: [0, 0, 0, 0], raw: [0, 0, 0, 0], triggers: [0, 0],
    keyboardIsGamepad: true, active: true,
  };
  // The page is in front: focused and visible. A game pauses when it is not, whatever its own frame's focus.
  const isActive = () => (globalThis.document ? globalThis.document.hasFocus() && !globalThis.document.hidden : true);

  function rawGamepads() {
    const list = globalThis.navigator?.getGamepads?.() ?? [];
    return [...list].filter((g) => g && g.connected !== false);
  }

  function pads() {
    return rawGamepads().filter((g) => g.mapping === "standard").map(readGamepad);
  }

  function rumbleActuators() {
    return rawGamepads().filter(hasRumbleActuator).map((g) => g.vibrationActuator);
  }

  function capabilities() {
    return { rumble: rumbleActuators().length > 0, ledCount: 0 };
  }

  function stopRumble() {
    for (const pad of rawGamepads()) {
      if (typeof pad.vibrationActuator?.reset === "function") {
        invokeActuator(() => pad.vibrationActuator.reset());
      }
    }
  }

  function rumble(strong = 1, weak = 1, durationMs = 200) {
    const s = clampUnit(strong);
    const w = clampUnit(weak);
    const duration = Number.isFinite(durationMs) ? Math.max(0, Math.round(durationMs)) : 0;
    if (duration === 0 || (s <= 0 && w <= 0)) {
      stopRumble();
      return;
    }
    for (const act of rumbleActuators()) {
      invokeActuator(() => act.playEffect("dual-rumble", {
        startDelay: 0, duration, strongMagnitude: s, weakMagnitude: w,
      }));
    }
  }

  function tick() {
    const now = pads();
    const caps = capabilities();
    if (caps.rumble !== lastRumbleCap) {
      lastRumbleCap = caps.rumble;
      options.onCapabilities?.(caps);
    }
    const active = isActive();
    if (!active && lastActive) stopRumble();
    lastActive = active;
    options.onTick?.();
    const hasPad = now.length > 0;
    const useKeys = allowKeyboardWithPad || !hasPad;
    if (!useKeys && (keys.size || tappedKeys.size)) {
      keys.clear();
      tappedKeys.clear();
    }
    // A controller button down now and not on the previous frame is a press.
    for (const pad of now) {
      pad.buttons.forEach((down, i) => { if (down && !lastPads.some((p) => p.buttons[i])) padTaps.buttons[i] = true; });
      // A trigger pulled past half-way since the previous frame is a press too.
      for (const t of [4, 5]) {
        if (pad.axes[t] >= 0.5 && !lastPads.some((p) => p.axes[t] >= 0.5)) padTaps.axes[t] = 1;
      }
    }
    lastPads = now;
    let touchBits = 0;
    for (const b of touch.values()) touchBits |= 1 << b;
    const activeKeys = useKeys ? keys : new Set();
    const activeTapped = useKeys ? tappedKeys : new Set();
    const mapped = resolve(mapping, { keys: activeKeys, pads: now });
    const presses = bits(resolve(mapping, { keys: activeTapped, pads: [padTaps] }).buttons) | touchTaps;
    tappedKeys.clear();
    padTaps = emptyPad();
    touchTaps = 0;
    current = {
      buttons: bits(mapped.buttons) | touchBits,
      presses,
      sticks: mapped.sticks.flat(),
      raw: mapped.raw.flat(),
      // An on-screen L2 or R2 held is a trigger pulled all the way.
      triggers: mapped.triggers.map((v, i) => (touchBits >> (L2_BIT + i)) & 1 ? 1 : v),
      keyboardIsGamepad: !hasPad,
      active,
    };
    const key = JSON.stringify({ ...current, presses: 0 });
    if (key !== last || presses) {
      last = key;
      onState?.(current);
    }
    frame = globalThis.requestAnimationFrame?.(tick) ?? setTimeout(tick, 16);
  }

  function clear() {
    keys.clear();
    touch.clear();
  }

  const onDeactivate = () => { clear(); stopRumble(); };

  function onKey(event) {
    // A release always releases, even with a modifier now held (K, then Ctrl, then K up).
    if (event.type === "keyup") keys.delete(event.code);
    if (event.defaultPrevented && event.type === "keydown") return;
    if (editable(event.target)) return;
    if (!allowKeyboardWithPad && (lastPads.length > 0 || pads().length > 0)) return;
    if (event.key === "Meta") clear(); // macOS drops the keyups of keys held with ⌘.
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    const code = event.code;
    if (isReserved(code) || !known.has(code)) return;
    const bound = mapping.keyboard.some((list) => list.some((k) => KEYS[k] === code));
    if (!bound) return;
    event.preventDefault();
    if (event.type === "keydown") {
      if (!keys.has(code)) tappedKeys.add(code);
      keys.add(code);
    } else {
      keys.delete(code);
    }
  }

  const onVisibility = () => {
    if (globalThis.document?.hidden) {
      lastActive = false;
      onDeactivate();
    }
  };
  target.addEventListener("keydown", onKey, true);
  target.addEventListener("keyup", onKey, true);
  globalThis.addEventListener?.("blur", onDeactivate);
  globalThis.document?.addEventListener("visibilitychange", onVisibility);
  tick();

  return {
    press(source, button) {
      const b = typeof button === "number" ? button : TARGETS.indexOf(button);
      if (b < 0 || b >= BUTTONS) return;
      if (![...touch.values()].includes(b)) touchTaps |= 1 << b;
      touch.set(source, b);
    },
    release(source) { touch.delete(source); },
    setConfig(next, swapNext = false) { mapping = swapAB(next == null ? defaultConfig() : parseConfig(next), swapNext); clear(); },
    /** Kept as a no-op so existing callers do not break. */
    setTextMode() {},
    /** The key names bound to a Gizlet button or stick direction, in order. */
    keysFor(button) {
      const t = typeof button === "number" ? button : TARGETS.indexOf(button);
      return (mapping.keyboard[t] ?? []).map((k) => KEYS[k]);
    },
    config() { return mapping; },
    state() { return current; },
    capabilities,
    rumble,
    stopRumble,
    stop() {
      stopRumble();
      globalThis.cancelAnimationFrame?.(frame);
      clearTimeout(frame);
      target.removeEventListener("keydown", onKey, true);
      target.removeEventListener("keyup", onKey, true);
      globalThis.removeEventListener?.("blur", onDeactivate);
      globalThis.document?.removeEventListener("visibilitychange", onVisibility);
    },
  };
}

/**
 * Connects a host to a game iframe: each state goes to the frame, and the
 * frame's requests (saves, rumble) come back. The frame is sandboxed
 * without allow-same-origin, so its origin is opaque and messages use "*";
 * only messages from the frame's own window are accepted.
 *
 * `storage`: the game's saves, `{ load() -> { key: value }, save(key, value
 * or null) }`. The frame gets them when it starts. At most `MAX_SAVES`
 * characters are kept.
 */
export function connectFrame(iframe, options = {}) {
  const post = (message) => iframe.contentWindow?.postMessage({ protocol: PROTOCOL, ...message }, "*");
  let frameSeen = false;
  let host;
  host = createHost({
    ...options,
    onState(state) { post({ state }); options.onState?.(state); },
    onCapabilities(capabilities) { post({ capabilities }); options.onCapabilities?.(capabilities); },
    onTick() {
      if (frameSeen && (!iframe.isConnected || !iframe.contentWindow)) {
        frameSeen = false;
        host.stopRumble();
      }
      options.onTick?.();
    },
  });
  const storage = options.storage;
  let saves = {};
  function onMessage(event) {
    if (event.source !== iframe.contentWindow || event.data?.protocol !== PROTOCOL) return;
    if (event.data.hello) {
      frameSeen = Boolean(iframe.isConnected);
      saves = { ...(storage?.load() ?? {}) };
      post({ state: host.state(), capabilities: host.capabilities(), saves });
    }
    if (event.data.rumble && typeof event.data.rumble === "object") {
      const { strong, weak, durationMs } = event.data.rumble;
      host.rumble(strong, weak, durationMs);
    }
    if (event.data.stopRumble) {
      host.stopRumble();
    }
    const change = event.data.save;
    if (change && typeof change.key === "string" && (typeof change.value === "string" || change.value === null)) {
      const next = { ...saves };
      if (change.value === null) delete next[change.key];
      else next[change.key] = change.value;
      const size = Object.entries(next).reduce((n, [k, v]) => n + k.length + v.length, 0);
      if (size > MAX_SAVES) return;
      saves = next;
      storage?.save(change.key, change.value);
    }
  }
  globalThis.addEventListener("message", onMessage);
  const stop = host.stop;
  host.stop = () => { stop(); globalThis.removeEventListener("message", onMessage); };
  return host;
}
