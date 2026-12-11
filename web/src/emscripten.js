// An Emscripten JS library: link it with `--js-library` so the Rust crate's
// `wasm32-unknown-emscripten` reader gets the controls. The page loads
// `https://gizlet.io/sdk/input/1.js` and calls `guest()` before the game
// starts; until then these functions report nothing.
addToLibrary({
  // struct State { u32 buttons, presses; f32 sticks[4], raw[4], triggers[2]; u32 keyboard_is_gamepad; }
  gizlet_input_v1(ptr) {
    const input = globalThis.gizletInput;
    const word = ptr >> 2;
    if (!input) {
      HEAPU32.fill(0, word, word + 13);
      return 0;
    }
    const s = input.poll();
    HEAPU32[word] = s.bits;
    HEAPU32[word + 1] = s.pressBits;
    HEAPF32.set([...s.sticks, ...s.raw, ...s.triggers], word + 2);
    HEAPU32[word + 12] = s.keyboardIsGamepad ? 1 : 0;
    return 1;
  },
  gizlet_input_caps_v1() {
    const caps = globalThis.gizletInput?.capabilities?.();
    return caps?.rumble ? 1 : 0;
  },
  gizlet_input_rumble_v1(strong, weak, durationMs) {
    globalThis.gizletInput?.rumble?.(strong, weak, durationMs);
  },
  gizlet_input_stop_rumble_v1() {
    globalThis.gizletInput?.stopRumble?.();
  },
});
