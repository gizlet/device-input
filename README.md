# Gizlet device input

The one place that decides which key or controller button is which Gizlet button. Every Gizlet app, on a Gizlet OS handheld, on macOS and Windows through the Launchers, and in a browser through the gizlet.io player, reads its controls through this repository, so a player who changes the mapping once changes it for every app.

| Part | What it is | Used by |
| --- | --- | --- |
| [`spec/`](spec/) | The rules as data: names, defaults, reserved keys, and the cases every implementation must pass | Both implementations' tests |
| [`rust/`](rust/) | The crate `gizlet-device-input`: the rules, plus readers for raylib, the handheld's evdev devices and the browser, and a C ABI ([`rust/include/gizlet_device_input.h`](rust/include/gizlet_device_input.h)) | rayui, Rust apps, C programs and the Flutter runner on Gizlet OS |
| [`web/`](web/) | The ES module `gizlet-input`: the rules, the player's host side and the game's side | gizlet.io, web packages |
| [`dart/`](dart/) | The Flutter package `gizlet_device_input`: the Gizlet buttons from flutter_gizlet's runner or the gizlet.io player, as a stream and as intents. It implements no rules | Flutter apps |

The rules have two implementations, Rust and JavaScript, and both run [`spec/cases.json`](spec/cases.json) in CI. Change a rule by changing `spec/` and both implementations in one pull request.

## Gizlet controls

| Control | Names | Values |
| --- | --- | --- |
| D-pad | `up`, `down`, `left`, `right` | Pressed or not |
| Face buttons, by position: A right, B bottom, X top, Y left | `a`, `b`, `x`, `y` | Pressed or not |
| Shoulders | `l1`, `r1` | Pressed or not |
| Triggers | `l2`, `r2` | 0 to 1; pressed from 0.5 |
| Select, Start | `select`, `start` | Pressed or not |
| Stick clicks | `l3`, `r3` | Pressed or not |
| Sticks | `left_stick_up` … `right_stick_right` (keyboard only) | x and y from -1 to 1, right and down positive |

Buttons are numbered in this order, `up` = 0 to `r3` = 15, wherever they are passed as bits.

## Defaults

| Gizlet control | Keys | Controller position |
| --- | --- | --- |
| D-pad | Arrows, W A S D | D-pad |
| A | Space, Enter, K | `east` |
| B | Backspace, J | `south` |
| X / Y | I / U | `north` / `west` |
| L1 / R1 | Q / E | `left_shoulder` / `right_shoulder` |
| L2 / R2 | Z / C | `left_trigger` / `right_trigger` |
| Select | O | `back` |
| Start | P | `start` |
| L3 / R3 | — | `left_stick` / `right_stick` |
| Right stick up / down | R / F | Right stick |
| Left stick | — | Left stick |

Dead zones: 0.2 for the left stick, 0.18 for the right. The `guide` button is never mapped by default; systems use it to leave an app.

**Reserved keys** ([`spec/reserved.json`](spec/reserved.json)): Escape, Tab, F1–F12, Shift, Control, Alt and Meta. They belong to the browser and the system: Escape leaves full screen, Tab moves focus. No Gizlet button may use them, defaults included. Settings pages and Launchers refuse to bind them; a file that lists them has them dropped, and a target whose listed keys were all reserved keeps its defaults. Readers leave keys pressed with Control, Alt or Meta to the browser and the system.

## The configuration file

A Launcher passes the player's mapping in `GIZLET_INPUT_CONFIG`, the absolute path of a UTF-8 JSON file; gizlet.io keeps the same document in the player's account. An empty or missing value means the defaults.

```json
{
  "version": 1,
  "keyboard": { "a": ["Space", "Enter"], "b": ["Backspace", "KeyJ", "KeyK"] },
  "gamepad": { "a": ["east"], "b": ["south"] },
  "sticks": { "left": { "deadzone": 0.35 }, "right": { "deadzone": 0.18 } }
}
```

- A file whose top level is not an object with `"version": 1`, or that cannot be read or parsed, is ignored: the defaults apply.
- `keyboard` maps each control to a list of keys; `gamepad` maps each Gizlet button to a list of positions. A listed target replaces its defaults; a target left out, or not a list, keeps them; an empty list leaves it unbound. Unknown names, targets and fields are ignored.
- A key or position listed under two targets presses both.
- Dead zones below 0 count as 0, above 0.9 as 0.9.

Keys are named by their W3C `KeyboardEvent.code` ([`spec/names.json`](spec/names.json)), so a key is found by its place on a US keyboard whatever the layout. Controller buttons are named by position after SDL 3: `south`, `east`, `west`, `north`, `back`, `guide`, `start`, `left_stick`, `right_stick`, `left_shoulder`, `right_shoulder`, `dpad_up`, `dpad_down`, `dpad_left`, `dpad_right`, `left_trigger`, `right_trigger`. The W3C standard gamepad's buttons 0–3 are `south`, `east`, `west`, `north`.

## The rules

Each frame:

1. **Controllers.** Read every connected controller as a standard gamepad by position. Combine them: a button is down when it is down on any, and each axis takes the value furthest from zero.
2. **Buttons.** A Gizlet button's value is the largest of 1 for each of its keys held, 1 for each of its controller buttons down, and the trigger's value for each trigger listed. It is pressed at 0.5 or more. L2 and R2 report that value.
3. **Sticks.** When a stick's direction keys are held, the stick is x = right − left and y = down − up, without a dead zone. Otherwise it is the combined controller stick past the dead zone `d`: zero when its length `m ≤ d`, else scaled by min((m − d) / (1 − d), 1) / m.
4. **A/B.** `GIZLET_SWAP_AB=1`, Gizlet OS's setting, trades the controllers' `east` and `south` in the mapping. The keyboard keeps its keys, and a mapping from a file is left alone, since it already decides A and B.
5. **Keyboard role.** A keyboard acts as a virtual gamepad (`keyboard_is_gamepad` / `keyboardIsGamepad`) only when no controller is connected. On Gizlet OS (whose handheld gamepad is always present) and whenever a controller is connected on desktop or web, the keyboard stays pure text input and triggers no gamepad buttons.

## Rust

```toml
[dependencies]
gizlet-device-input = { git = "https://github.com/gizlet/device-input", tag = "v2.4.0", features = ["raylib"] }
```

Features: `raylib` reads the keyboard and raylib's gamepads; `evdev` reads the handheld's own devices on Linux (Gizlet OS), which then replace raylib's view of the same gamepad, and reports the volume and power keys apart.

```rust
use gizlet_device_input::{Button, Input};

let mut input = Input::default(); // GIZLET_INPUT_CONFIG, the defaults, GIZLET_SWAP_AB
loop {
    let frame = input.read(time);
    if frame.active(Button::A) { /* held, or tapped since the last frame */ }
    let (x, y) = frame.mapped.sticks[0];
}
```

On `wasm32-unknown-emscripten` the same `Input::read` takes the state the gizlet.io player computed: link [`web/src/emscripten.js`](web/src/emscripten.js) with `--js-library` and load the web module on the page (below).

**Feedback (rumble & gamepad LEDs).** `input.capabilities()` reports `rumble`, `rumble_devices`, and `leds` (`LedZone`s on Linux `evdev` from `/sys/class/leds/`). Call `input.rumble(strong, weak, duration_ms)`, `input.stop_rumble()`, `input.set_led(r, g, b)`, `input.set_led_zone(zone, r, g, b)`, and `input.clear_leds()`; dropping `Input` stops rumble and zeros any touched gamepad LEDs.

**Virtual gamepad (`GIZLET_VIRTUAL_INPUT`).** On native targets, setting `GIZLET_VIRTUAL_INPUT` to a 136-byte `GZVI` v1 seqlock state file switches `Input::read`, `Input::read_filtered`, `gizlet_input_read`, and `gizlet_input_resolve` to logical buttons, sticks, triggers, and per-button sub-frame press counters directly — bypassing `GIZLET_INPUT_CONFIG`, `GIZLET_SWAP_AB`, and user stick dead zones, suppressing physical keyboard/controller crosstalk (`keyboard_is_gamepad = false`, `controllers = ["Gizlet Virtual Gamepad"]`), and auto-zeroing held state after `ttl_ms`. When unset, there is zero overhead.

## C

```sh
cargo rustc --release --features capi,evdev --crate-type staticlib
cc app.c -Irust/include target/release/libgizlet_device_input.a -lpthread -ldl -lm
```

```c
#include "gizlet_device_input.h"

gizlet_input *input = gizlet_input_new(); /* GIZLET_INPUT_CONFIG, the defaults, GIZLET_SWAP_AB */
gizlet_input_state state;
gizlet_input_read(input, seconds, &state); /* with evdev: the handheld's devices */
if (state.buttons & 1u << GIZLET_INPUT_A || state.presses & 1u << GIZLET_INPUT_A) { /* ... */ }
gizlet_input_free(input);
```

A program that reads its own devices passes their state to `gizlet_input_resolve` instead: the keys held as bits (`gizlet_input_key_index`) and its controllers as `gizlet_input_pad`s, by SDL position (`gizlet_input_position_index`). [`rust/tests/capi.c`](rust/tests/capi.c) uses each call. Feedback capabilities and controls use `gizlet_input_caps_get`, `gizlet_input_rumble`, `gizlet_input_stop_rumble`, `gizlet_input_set_led`, `gizlet_input_set_led_zone`, and `gizlet_input_clear_leds`.

## Web

The module is served from `https://gizlet.io/sdk/input/1.js` (the latest 1.x) and `https://gizlet.io/sdk/input/<version>/index.js`.

**The game side**, in the page of a web package:

```html
<script type="module">
  import { guest } from "https://gizlet.io/sdk/input/1.js";
  guest(); // also globalThis.gizletInput, for the emscripten library
</script>
```

`guest().poll()` returns the buttons held, the buttons pressed since the previous poll, the sticks and the triggers. Inside the gizlet.io player the game gets them from the player page; opened on its own, as in a local build, the page reads the controls itself with the defaults.

**The host side**, in the gizlet.io player: `connectFrame(iframe, { config })` reads the keyboard, the Gamepad API and on-screen buttons (`press(source, button)`, `release(source)`), and posts each frame's state to the game frame. The game frame is `sandbox="allow-scripts"` without `allow-same-origin`, so it has an opaque origin: it cannot reach the player's cookies or storage, and the files it loads need `Access-Control-Allow-Origin: *`. Focus stays on the player page.

**Pausing.** The game frame never has the focus inside the player, so a game that pauses in the background asks `guest().active()`: true while the player page is focused and visible. On a page of its own it is the page's own focus.

**Feedback.** `guest().capabilities()` returns `{ rumble, ledCount }`; `guest().rumble(strong, weak, durationMs)` and `guest().stopRumble()` drive the host's Gamepad `vibrationActuator` (automatically stopped on blur, hide, or disconnect), while `setLed`, `setLedZone`, and `clearLeds` are safe no-ops.

**Saves.** A sandboxed game frame has no `localStorage`, so the player keeps each game's saves: `guest().storage` has `getItem`, `setItem` and `removeItem`, filled from the player once `guest().ready` resolves. A page running on its own reads and writes its own `localStorage` through the same calls. `connectFrame(iframe, { storage: { load, save } })` decides where the player keeps them; one game gets at most two million characters.

## Flutter

```yaml
dependencies:
  gizlet_device_input:
    git: { url: https://github.com/gizlet/device-input, ref: v2.4.0, path: dart }
```

Wrap the app in `GizletInputScope`: each Gizlet button press becomes a `GizletButtonIntent` at the focused widget, and unhandled, the D-pad moves the focus and A activates, so a Flutter UI built for focus works with Gizlet's controls. `onState` and `GizletInput.instance.states` give the sticks and triggers. On Gizlet OS the states come from flutter_gizlet's runner on the event channel `gizlet/input` (maps with `buttons`, `presses`, `sticks`, `raw`, `triggers`, `active`, as the web module's messages); in a browser, from gizlet-input's `guest()`, which the page must load before the app starts. `GizletFeedback` provides `capabilities()`, `rumble(...)`, `stopRumble()`, `setLed(...)`, `setLedZone(...)`, and `clearLeds()` over `gizlet/feedback` on native runners or `guest()` in a browser.

## Development

```sh
cargo test --features capi      # the rules, the readers and the C ABI
cd web && npm ci
node scripts/spec.mjs           # regenerate src/spec.js after changing spec/
npm test                        # the rules in Node
npx playwright install chromium firefox webkit
npm run test:browser            # host and sandboxed game in three browsers
cd dart && flutter test && flutter test --platform chrome
```

Releases are tags, `v1.0.0` and on; the tag versions the crate and the web module together.
