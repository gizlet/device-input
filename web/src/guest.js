// The game side. Inside the gizlet.io player it receives each frame's state
// from the player page; opened on its own (a local build, a Pages site) it
// reads the controls itself with the defaults.
import { createHost, PROTOCOL } from "./host.js";
import { fromBits } from "./rules.js";

/**
 * Starts receiving the controls and returns the game's handle:
 *
 * - `poll()`: `{ buttons, presses, bits, pressBits, left, right, leftRaw,
 *   rightRaw, l2, r2, hosted }`; `presses` holds the buttons pressed since
 *   the previous poll, including ones released again.
 * - `setTextMode(on)`, `nextChar()`: typing for name fields and the like.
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
  let state = { buttons: 0, presses: 0, sticks: [0, 0, 0, 0], raw: [0, 0, 0, 0], triggers: [0, 0] };
  let presses = 0;
  let textMode = false;
  const text = [];
  const hosted = globalThis.parent && globalThis.parent !== globalThis;
  let local = null;

  function receive(next) {
    state = next;
    presses |= next.presses;
  }

  if (hosted) {
    globalThis.addEventListener("message", (event) => {
      if (event.source !== globalThis.parent || event.data?.protocol !== PROTOCOL) return;
      if (event.data.state) receive(event.data.state);
      if (event.data.text) text.push(...event.data.text);
    });
    globalThis.parent.postMessage({ protocol: PROTOCOL, hello: true }, "*");
  } else {
    local = createHost({ target: target ?? globalThis, onState: receive, onText: (chars) => text.push(...chars) });
  }

  const handle = {
    hosted: !!hosted,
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
        hosted: !!hosted,
      };
    },
    setTextMode(on) {
      on = !!on;
      if (on === textMode) return;
      textMode = on;
      if (!on) text.length = 0;
      if (local) local.setTextMode(on);
      else globalThis.parent.postMessage({ protocol: PROTOCOL, textMode: on }, "*");
    },
    nextChar() { return text.shift() ?? ""; },
    /** On-screen buttons on a page running on its own; inside the player its shell has them. */
    press(source, button) { local?.press(source, button); },
    release(source) { local?.release(source); },
    /** The keys bound to a button or stick direction, for key labels on a page running on its own. */
    keysFor(button) { return local?.keysFor(button) ?? []; },
  };
  globalThis.gizletInput = handle;
  return handle;
}
