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
});
