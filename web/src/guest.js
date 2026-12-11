// The game side. Inside the gizlet.io player it receives each frame's state
// from the player page; opened on its own (a local build, a Pages site) it
// reads the controls itself with the defaults.
import { createHost, PROTOCOL } from "./host.js";
import { fromBits } from "./rules.js";

/**
 * Starts receiving the controls and returns the game's handle:
 *
 * - `poll()`: `{ buttons, presses, bits, pressBits, left, right, leftRaw,
 *   rightRaw, l2, r2, keyboardIsGamepad, hosted }`; `presses` holds the buttons
 *   pressed since the previous poll, including ones released again.
 * - `setTextMode(on)`, `nextChar()`: kept as no-ops for older games; the
 *   keyboard is a virtual gamepad only when no controller is connected.
 * - `capabilities()`: `{ rumble, ledCount }` (`ledCount` is always `0` on the web).
 * - `rumble(strong, weak, durationMs)`, `stopRumble()`: triggers or stops the
 *   host's `vibrationActuator`.
 * - `setLed(r, g, b)`, `setLedZone(zone, r, g, b)`, `clearLeds()`: safe no-ops.
 * - `active()`: whether the player is in front, focused and visible. Inside the player the
 *   game's frame never has the focus, so pause on this rather than on the frame's own focus.
 * - `storage`: `getItem`, `setItem`, `removeItem` and `keys()`, like
 *   `localStorage`. The game frame in the player has no storage of its own;
 *   the player keeps the game's saves and hands them over at the start.
 *   Wait for `ready` before reading them.
 *
 * It is also stored as `globalThis.gizletInput`, where the emscripten
 * library finds it.
 *
 * `target`: on a page running on its own, the element whose keys count
 * (the whole window by default), so a demo inside a longer page leaves the
 * page's scrolling alone.
 */
export function guest({ target } = {}) {
  if (globalThis.gizletInput) return globalThis.gizletInput;
  let state = {
    buttons: 0, presses: 0, sticks: [0, 0, 0, 0], raw: [0, 0, 0, 0], triggers: [0, 0], keyboardIsGamepad: true,
  };
  let caps = { rumble: false, ledCount: 0 };
  let presses = 0;
  const hosted = globalThis.parent && globalThis.parent !== globalThis;
  let local = null;
  let saves = new Map();
  let resolveReady;
  const ready = new Promise((resolve) => { resolveReady = resolve; });

  function receive(next) {
    state = next;
    presses |= next.presses;
  }

  if (hosted) {
    globalThis.addEventListener("message", (event) => {
      if (event.source !== globalThis.parent || event.data?.protocol !== PROTOCOL) return;
      if (event.data.state) receive(event.data.state);
      if (event.data.capabilities && typeof event.data.capabilities === "object") {
        caps = { rumble: Boolean(event.data.capabilities.rumble), ledCount: 0 };
      }
      if (event.data.saves && typeof event.data.saves === "object") {
        saves = new Map(Object.entries(event.data.saves).filter(([, v]) => typeof v === "string"));
        resolveReady();
      }
    });
    globalThis.parent.postMessage({ protocol: PROTOCOL, hello: true }, "*");
  } else {
    local = createHost({ target: target ?? globalThis, onState: receive });
    resolveReady();
  }

  const save = (key, value) => {
    if (hosted) {
      globalThis.parent.postMessage({ protocol: PROTOCOL, save: { key, value } }, "*");
    } else {
      try {
        if (value === null) globalThis.localStorage.removeItem(key);
        else globalThis.localStorage.setItem(key, value);
      } catch { /* no storage: the save lasts until the page closes */ }
    }
  };
  const storage = {
    getItem(key) {
      if (hosted) return saves.get(String(key)) ?? null;
      try { return globalThis.localStorage.getItem(String(key)); } catch { return saves.get(String(key)) ?? null; }
    },
    setItem(key, value) { key = String(key); value = String(value); saves.set(key, value); save(key, value); },
    removeItem(key) { key = String(key); saves.delete(key); save(key, null); },
    keys() { return [...saves.keys()]; },
  };

  const handle = {
    hosted: !!hosted,
    ready,
    storage,
    poll() {
      const pressBits = presses;
      presses = 0;
      const s = state.sticks;
      const r = state.raw;
      return {
        bits: state.buttons, pressBits,
        buttons: fromBits(state.buttons), presses: fromBits(pressBits),
        left: [s[0], s[1]], right: [s[2], s[3]], leftRaw: [r[0], r[1]], rightRaw: [r[2], r[3]],
        sticks: s, raw: r, l2: state.triggers[0], r2: state.triggers[1], triggers: state.triggers,
        keyboardIsGamepad: state.keyboardIsGamepad !== false,
        hosted: !!hosted,
      };
    },
    setTextMode() {},
    nextChar() { return ""; },
    capabilities() { return hosted ? { ...caps } : local.capabilities(); },
    rumble(strong = 1, weak = 1, durationMs = 200) {
      if (hosted) {
        globalThis.parent.postMessage({ protocol: PROTOCOL, rumble: { strong, weak, durationMs } }, "*");
      } else {
        local?.rumble(strong, weak, durationMs);
      }
    },
    stopRumble() {
      if (hosted) {
        globalThis.parent.postMessage({ protocol: PROTOCOL, stopRumble: true }, "*");
      } else {
        local?.stopRumble();
      }
    },
    setLed() {},
    setLedZone() {},
    clearLeds() {},
    active() { return hosted ? state.active !== false : globalThis.document.hasFocus() && !globalThis.document.hidden; },
    /** On-screen buttons on a page running on its own; inside the player its shell has them. */
    press(source, button) { local?.press(source, button); },
    release(source) { local?.release(source); },
    /** The keys bound to a button or stick direction, for key labels on a page running on its own. */
    keysFor(button) { return local?.keysFor(button) ?? []; },
  };
  globalThis.gizletInput = handle;
  return handle;
}
