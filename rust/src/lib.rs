//! Gizlet's keyboard and controller mapping, version 1.
//!
//! Every Gizlet app reads its controls through this crate: it turns the keys
//! and controller buttons held into the sixteen Gizlet buttons, two sticks and
//! two triggers, following the player's mapping. The rules, the defaults and
//! the test cases are in this repository's `spec/`; the JavaScript
//! implementation in `web/` follows the same ones.
//!
//! - [`InputConfig::load`] reads the mapping a Launcher passes in
//!   `GIZLET_INPUT_CONFIG`, or the defaults, and applies `GIZLET_SWAP_AB`.
//! - [`InputConfig::resolve`] turns a frame's [`Raw`] state into [`Mapped`].
//! - The `raylib` feature reads the keyboard and raylib's gamepads, the
//!   `evdev` feature the handheld's own devices on Gizlet OS. [`Input`] puts
//!   the readers together; in a browser it takes the state the gizlet.io
//!   player computed instead.
//! - The `capi` feature exports the same as a C ABI, declared in
//!   `rust/include/gizlet_device_input.h`.

use serde_json::{Map, Value};
use std::sync::OnceLock;

#[cfg(feature = "capi")]
pub mod capi;
#[cfg(all(target_os = "linux", feature = "evdev"))]
pub mod evdev;
mod feedback;
mod input;
#[cfg(feature = "raylib")]
pub mod raylib;
#[cfg(not(target_os = "emscripten"))]
pub mod virtual_input;
#[cfg(target_os = "emscripten")]
pub mod web;

pub use feedback::{Capabilities, LedPosition, LedZone};
pub use input::{Extras, Frame, Input, POWER, VOLUME_DOWN, VOLUME_UP};

/// What keys can drive: the Gizlet buttons, then the stick directions.
pub const TARGETS: [&str; 24] = [
    "up",
    "down",
    "left",
    "right",
    "a",
    "b",
    "x",
    "y",
    "l1",
    "r1",
    "l2",
    "r2",
    "select",
    "start",
    "l3",
    "r3",
    "left_stick_up",
    "left_stick_down",
    "left_stick_left",
    "left_stick_right",
    "right_stick_up",
    "right_stick_down",
    "right_stick_left",
    "right_stick_right",
];

/// The Gizlet buttons are the first targets, in [`Mapped::buttons`] order.
pub const BUTTONS: usize = 16;

/// A Gizlet button's index in [`TARGETS`] and [`Mapped::buttons`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Button {
    Up,
    Down,
    Left,
    Right,
    A,
    B,
    X,
    Y,
    L1,
    R1,
    L2,
    R2,
    Select,
    Start,
    L3,
    R3,
}

impl Button {
    pub const ALL: [Button; BUTTONS] = [
        Button::Up,
        Button::Down,
        Button::Left,
        Button::Right,
        Button::A,
        Button::B,
        Button::X,
        Button::Y,
        Button::L1,
        Button::R1,
        Button::L2,
        Button::R2,
        Button::Select,
        Button::Start,
        Button::L3,
        Button::R3,
    ];

    /// The button's name in the configuration, such as `"a"` or `"select"`.
    pub fn name(self) -> &'static str {
        TARGETS[self as usize]
    }

    /// The button's bit in [`Mapped::bits`].
    pub fn bit(self) -> u32 {
        1 << self as u32
    }
}

/// Physical keys by their W3C `KeyboardEvent.code` name, which names a key by
/// its place on a US keyboard whatever the layout. A key's bit in
/// [`Raw::keys`] is its index here.
pub const KEYS: [&str; 76] = [
    "KeyA",
    "KeyB",
    "KeyC",
    "KeyD",
    "KeyE",
    "KeyF",
    "KeyG",
    "KeyH",
    "KeyI",
    "KeyJ",
    "KeyK",
    "KeyL",
    "KeyM",
    "KeyN",
    "KeyO",
    "KeyP",
    "KeyQ",
    "KeyR",
    "KeyS",
    "KeyT",
    "KeyU",
    "KeyV",
    "KeyW",
    "KeyX",
    "KeyY",
    "KeyZ",
    "Digit0",
    "Digit1",
    "Digit2",
    "Digit3",
    "Digit4",
    "Digit5",
    "Digit6",
    "Digit7",
    "Digit8",
    "Digit9",
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "Enter",
    "Space",
    "Escape",
    "Backspace",
    "Tab",
    "Minus",
    "Equal",
    "BracketLeft",
    "BracketRight",
    "Backslash",
    "Semicolon",
    "Quote",
    "Backquote",
    "Comma",
    "Period",
    "Slash",
    "ShiftLeft",
    "ShiftRight",
    "ControlLeft",
    "ControlRight",
    "AltLeft",
    "AltRight",
    "MetaLeft",
    "MetaRight",
    "F1",
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F7",
    "F8",
    "F9",
    "F10",
    "F11",
    "F12",
];

/// Controller buttons by position, named after SDL's `SDL_GAMEPAD_BUTTON_*`
/// and in its order, then the two triggers. A trigger's value is read from
/// [`Pad::axes`], so it presses past half-way however the controller reports
/// it.
pub const POSITIONS: [&str; 17] = [
    "south",
    "east",
    "west",
    "north",
    "back",
    "guide",
    "start",
    "left_stick",
    "right_stick",
    "left_shoulder",
    "right_shoulder",
    "dpad_up",
    "dpad_down",
    "dpad_left",
    "dpad_right",
    "left_trigger",
    "right_trigger",
];
const LEFT_TRIGGER: usize = 15;
const SOUTH: usize = 0;
const EAST: usize = 1;
/// The guide button's index in [`POSITIONS`]. It is never a Gizlet button;
/// systems use it to leave an app.
pub const GUIDE: usize = 5;

/// The left and right sticks' default dead zones.
pub const DEFAULT_DEADZONE: [f32; 2] = [0.2, 0.18];

const DEFAULT_JSON: &str = include_str!("../../spec/default.json");
const RESERVED_JSON: &str = include_str!("../../spec/reserved.json");

/// A key's index in [`KEYS`].
pub fn key_index(name: &str) -> Option<usize> {
    KEYS.iter().position(|n| *n == name)
}

/// A controller button's index in [`POSITIONS`].
pub fn position_index(name: &str) -> Option<usize> {
    POSITIONS.iter().position(|n| *n == name)
}

/// The keys no Gizlet button may use: the browser's and the system's own,
/// such as Escape, Tab, the function keys and the modifiers.
pub fn reserved() -> &'static [usize] {
    static RESERVED: OnceLock<Vec<usize>> = OnceLock::new();
    RESERVED.get_or_init(|| {
        let spec: Value = serde_json::from_str(RESERVED_JSON).expect("spec/reserved.json");
        spec["keys"]
            .as_array()
            .expect("spec/reserved.json keys")
            .iter()
            .map(|k| key_index(k.as_str().unwrap()).expect("a reserved key in KEYS"))
            .collect()
    })
}

/// Whether `key` (an index in [`KEYS`]) is reserved.
pub fn is_reserved(key: usize) -> bool {
    reserved().contains(&key)
}

/// The known names among `names`, as indexes, without repeats.
fn indexes<'a>(names: impl IntoIterator<Item = &'a str>, index: fn(&str) -> Option<usize>) -> Vec<usize> {
    let mut out = Vec::new();
    for i in names.into_iter().filter_map(index) {
        if !out.contains(&i) {
            out.push(i);
        }
    }
    out
}

/// The names listed for `target` in a section, when it holds an array.
fn listed<'a>(section: &'a Map<String, Value>, target: &str) -> Option<Vec<&'a str>> {
    Some(section.get(target)?.as_array()?.iter().filter_map(Value::as_str).collect())
}

#[derive(Clone, Debug, PartialEq)]
pub struct InputConfig {
    /// Indexes into [`KEYS`] for each of [`TARGETS`]. Never a reserved key.
    pub keyboard: [Vec<usize>; 24],
    /// Indexes into [`POSITIONS`] for each Gizlet button.
    pub gamepad: [Vec<usize>; BUTTONS],
    /// The left and right sticks' dead zones, 0 to 0.9.
    pub deadzone: [f32; 2],
    /// The mapping came from a file, such as `GIZLET_INPUT_CONFIG`. It then
    /// decides which keys and buttons are A and B, so `GIZLET_SWAP_AB` does
    /// not apply.
    pub from_file: bool,
}

impl Default for InputConfig {
    fn default() -> InputConfig {
        static DEFAULT: OnceLock<InputConfig> = OnceLock::new();
        DEFAULT
            .get_or_init(|| {
                let spec: Value = serde_json::from_str(DEFAULT_JSON).expect("spec/default.json");
                let keyboard = spec["keyboard"].as_object().expect("spec/default.json keyboard");
                let gamepad = spec["gamepad"].as_object().expect("spec/default.json gamepad");
                InputConfig {
                    keyboard: std::array::from_fn(|t| {
                        indexes(listed(keyboard, TARGETS[t]).unwrap_or_default(), key_index)
                    }),
                    gamepad: std::array::from_fn(|t| {
                        indexes(listed(gamepad, TARGETS[t]).unwrap_or_default(), position_index)
                    }),
                    deadzone: DEFAULT_DEADZONE,
                    from_file: false,
                }
            })
            .clone()
    }
}

impl InputConfig {
    /// The mapping the Launcher passed in `GIZLET_INPUT_CONFIG`, or the
    /// defaults when it passed none or the file cannot be read, with
    /// `GIZLET_SWAP_AB` applied.
    pub fn load() -> InputConfig {
        let mut config = InputConfig::load_mapping();
        config.swap_ab(std::env::var("GIZLET_SWAP_AB").is_ok_and(|v| v == "1"));
        config
    }

    /// [`InputConfig::load`] without `GIZLET_SWAP_AB`, for apps that take
    /// the A/B setting from elsewhere and apply it with
    /// [`InputConfig::swap_ab`].
    pub fn load_mapping() -> InputConfig {
        let path = std::env::var_os("GIZLET_INPUT_CONFIG").filter(|path| !path.is_empty());
        match path {
            Some(path) => {
                let mut config =
                    std::fs::read_to_string(&path).ok().and_then(|text| InputConfig::parse(&text)).unwrap_or_default();
                config.from_file = true;
                config
            }
            None => InputConfig::default(),
        }
    }

    /// A configuration file's mapping: the defaults with each target it
    /// lists replaced. Reserved keys are dropped; a target whose listed keys
    /// were all reserved keeps its defaults. `None` when the file is not a
    /// version 1 configuration.
    pub fn parse(text: &str) -> Option<InputConfig> {
        let root: Value = serde_json::from_str(text).ok()?;
        let root = root.as_object()?;
        if root.get("version").and_then(Value::as_u64) != Some(1) {
            return None;
        }
        let mut config = InputConfig { from_file: true, ..InputConfig::default() };
        if let Some(keyboard) = root.get("keyboard").and_then(Value::as_object) {
            for (t, target) in TARGETS.iter().enumerate() {
                let Some(names) = listed(keyboard, target) else {
                    continue;
                };
                let known = indexes(names, key_index);
                let allowed: Vec<usize> = known.iter().copied().filter(|&k| !is_reserved(k)).collect();
                if allowed.is_empty() && !known.is_empty() {
                    continue;
                }
                config.keyboard[t] = allowed;
            }
        }
        if let Some(gamepad) = root.get("gamepad").and_then(Value::as_object) {
            for (t, target) in TARGETS[..BUTTONS].iter().enumerate() {
                if let Some(names) = listed(gamepad, target) {
                    config.gamepad[t] = indexes(names, position_index);
                }
            }
        }
        if let Some(sticks) = root.get("sticks").and_then(Value::as_object) {
            for (s, side) in ["left", "right"].into_iter().enumerate() {
                if let Some(dead) = sticks.get(side).and_then(|stick| stick.get("deadzone")).and_then(Value::as_f64) {
                    config.deadzone[s] = (dead as f32).clamp(0.0, 0.9);
                }
            }
        }
        Some(config)
    }

    /// Applies Gizlet OS's A/B setting (`GIZLET_SWAP_AB=1`) when `swap` is
    /// set: the controllers' right and bottom face buttons trade places. The
    /// keyboard keeps its keys, and a mapping from a file is left alone,
    /// since it already decides A and B.
    pub fn swap_ab(&mut self, swap: bool) {
        if !swap || self.from_file {
            return;
        }
        for list in &mut self.gamepad {
            for p in list.iter_mut() {
                *p = match *p {
                    EAST => SOUTH,
                    SOUTH => EAST,
                    other => other,
                };
            }
        }
    }

    /// The keys bound to `target`, by name, in the order they are listed.
    pub fn keys_for(&self, target: usize) -> Vec<&'static str> {
        self.keyboard[target].iter().map(|&k| KEYS[k]).collect()
    }

    /// The Gizlet buttons, sticks and triggers for this frame's raw state.
    pub fn resolve(&self, raw: &Raw) -> Mapped {
        let held = |t: usize| self.keyboard[t].iter().any(|&k| raw.keys >> k & 1 == 1);
        let pad = Pad::merged(&raw.pads);
        let value = |p: usize| {
            if p >= LEFT_TRIGGER {
                pad.axes[4 + p - LEFT_TRIGGER]
            } else {
                pad.buttons[p] as u8 as f32
            }
        };
        let mut mapped = Mapped::default();
        for b in 0..BUTTONS {
            let pressed = self.gamepad[b].iter().map(|&p| value(p)).fold(held(b) as u8 as f32, f32::max);
            mapped.buttons[b] = pressed >= 0.5;
            if b == Button::L2 as usize || b == Button::R2 as usize {
                mapped.triggers[b - Button::L2 as usize] = pressed;
            }
        }
        for s in 0..2 {
            let direction = |d: usize| held(BUTTONS + 4 * s + d) as u8 as f32;
            let keys = (direction(3) - direction(2), direction(1) - direction(0));
            if keys != (0.0, 0.0) {
                mapped.raw[s] = keys;
                mapped.sticks[s] = keys;
            } else {
                mapped.raw[s] = (pad.axes[2 * s], pad.axes[2 * s + 1]);
                mapped.sticks[s] = deadzone(mapped.raw[s], self.deadzone[s]);
            }
        }
        mapped
    }

    /// The Gizlet buttons that controller buttons in `presses` press. Readers
    /// that see a press released again before the frame report it here, so a
    /// quick tap is not lost.
    pub fn resolve_presses(&self, presses: &Pad) -> [bool; BUTTONS] {
        let mapped = self.resolve(&Raw { keys: 0, pads: vec![*presses] });
        mapped.buttons
    }
}

/// One controller's state: buttons by [`POSITIONS`] (the triggers' entries
/// unused), then its axes: left x and y and right x and y, right and down
/// positive in -1..1, then the left and right triggers in 0..1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pad {
    pub buttons: [bool; 17],
    pub axes: [f32; 6],
}

impl Pad {
    /// Every controller as one: a button is down when it is down on any, and
    /// each axis takes the value furthest from zero.
    pub fn merged(pads: &[Pad]) -> Pad {
        let mut pad = Pad::default();
        for each in pads {
            pad.merge(each);
        }
        pad
    }

    pub fn merge(&mut self, other: &Pad) {
        for (merged, down) in self.buttons.iter_mut().zip(other.buttons) {
            *merged |= down;
        }
        for (merged, value) in self.axes.iter_mut().zip(other.axes) {
            if value.abs() > merged.abs() {
                *merged = value;
            }
        }
    }
}

/// The physical state of a frame.
#[derive(Clone, Debug, Default)]
pub struct Raw {
    /// The keys held, one bit for each of [`KEYS`]. Populated only when
    /// `keyboard_is_gamepad` is true (no controller connected).
    pub keys: u128,
    pub pads: Vec<Pad>,
}

impl Raw {
    pub fn set_key(&mut self, name: &str) {
        if let Some(k) = key_index(name) {
            self.keys |= 1 << k;
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mapped {
    /// Which Gizlet buttons are down, in [`TARGETS`] order.
    pub buttons: [bool; BUTTONS],
    /// The left and right sticks as reported, right (+x) and down (+y), or
    /// the directions of the stick keys held, which replace them.
    pub raw: [(f32, f32); 2],
    /// The sticks past their dead zones.
    pub sticks: [(f32, f32); 2],
    /// L2 and R2, 0..1.
    pub triggers: [f32; 2],
}

impl Mapped {
    pub fn down(&self, b: Button) -> bool {
        self.buttons[b as usize]
    }

    /// The buttons as bits, bit `n` for [`Button::ALL`]`[n]`.
    pub fn bits(&self) -> u32 {
        bits(&self.buttons)
    }
}

/// `buttons` as bits, bit `n` for [`Button::ALL`]`[n]`.
pub fn bits(buttons: &[bool; BUTTONS]) -> u32 {
    buttons.iter().enumerate().fold(0, |acc, (i, &down)| acc | (down as u32) << i)
}

/// A stick past a round dead zone: zero inside it, then rising evenly to 1
/// at full deflection, in the same direction.
pub fn deadzone((x, y): (f32, f32), dead: f32) -> (f32, f32) {
    let magnitude = x.hypot(y);
    if magnitude <= dead || magnitude == 0.0 {
        return (0.0, 0.0);
    }
    let scale = ((magnitude - dead) / (1.0 - dead)).min(1.0) / magnitude;
    (x * scale, y * scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AXES: [&str; 6] = ["left_x", "left_y", "right_x", "right_y", "left_trigger", "right_trigger"];
    const CASES: &str = include_str!("../../spec/cases.json");

    fn pair(value: &Value) -> (f32, f32) {
        let at = |i: usize| value.get(i).and_then(Value::as_f64).unwrap_or(0.0) as f32;
        (at(0), at(1))
    }

    #[test]
    fn follows_the_shared_cases() {
        let cases: Value = serde_json::from_str(CASES).unwrap();
        for case in cases["cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            // A file that is not a version 1 configuration still came from a
            // file: the defaults apply and the swap does not.
            let file = |text: &str| {
                InputConfig::parse(text).unwrap_or(InputConfig { from_file: true, ..InputConfig::default() })
            };
            let mut config = match &case["config"] {
                Value::Null => InputConfig::default(),
                Value::String(text) => file(text),
                other => file(&other.to_string()),
            };
            config.swap_ab(case["swap_ab"].as_bool().unwrap_or(false));
            let input = &case["input"];
            let mut raw = Raw::default();
            for key in input["keys"].as_array().into_iter().flatten() {
                raw.keys |= 1 << key_index(key.as_str().unwrap()).unwrap_or_else(|| panic!("{name}: {key}"));
            }
            for each in input["pads"].as_array().into_iter().flatten() {
                let mut pad = Pad::default();
                for button in each["buttons"].as_array().into_iter().flatten() {
                    pad.buttons[position_index(button.as_str().unwrap()).unwrap()] = true;
                }
                for (a, axis) in AXES.iter().enumerate() {
                    pad.axes[a] = each["axes"][axis].as_f64().unwrap_or(0.0) as f32;
                }
                raw.pads.push(pad);
            }
            let mapped = config.resolve(&raw);
            let expect = &case["expect"];
            let mut want: Vec<&str> =
                expect["buttons"].as_array().unwrap().iter().map(|b| b.as_str().unwrap()).collect();
            let mut got: Vec<&str> = (0..BUTTONS).filter(|&b| mapped.buttons[b]).map(|b| TARGETS[b]).collect();
            want.sort_unstable();
            got.sort_unstable();
            assert_eq!(got, want, "{name}: buttons");
            let close = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 1e-4 && (a.1 - b.1).abs() < 1e-4;
            for (s, side) in ["left", "right"].into_iter().enumerate() {
                let stick = pair(&expect[format!("{side}_stick")]);
                assert!(
                    close(mapped.sticks[s], stick),
                    "{name}: {side} stick {:?}, expected {stick:?}",
                    mapped.sticks[s]
                );
                if !expect[format!("{side}_raw")].is_null() {
                    let raw = pair(&expect[format!("{side}_raw")]);
                    assert!(close(mapped.raw[s], raw), "{name}: {side} raw {:?}, expected {raw:?}", mapped.raw[s]);
                }
            }
            for (t, trigger) in ["l2", "r2"].into_iter().enumerate() {
                let want = expect[trigger].as_f64().unwrap_or(0.0) as f32;
                assert!(
                    (mapped.triggers[t] - want).abs() < 1e-4,
                    "{name}: {trigger} {}, expected {want}",
                    mapped.triggers[t]
                );
            }
        }
    }

    #[test]
    fn the_default_file_is_the_default() {
        assert_eq!(
            InputConfig::parse(DEFAULT_JSON).map(|c| InputConfig { from_file: false, ..c }),
            Some(InputConfig::default())
        );
    }

    #[test]
    fn no_default_uses_a_reserved_key() {
        let config = InputConfig::default();
        assert!(config.keyboard.iter().flatten().all(|&k| !is_reserved(k)));
        assert_eq!(config.keys_for(Button::Select as usize), ["KeyO"]);
        assert_eq!(config.keys_for(Button::Start as usize), ["KeyP"]);
    }

    #[test]
    fn the_names_match_the_spec() {
        let names: Value = serde_json::from_str(include_str!("../../spec/names.json")).unwrap();
        let list = |k: &str| -> Vec<String> {
            names[k].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect()
        };
        assert_eq!(list("targets"), TARGETS);
        assert_eq!(list("keys"), KEYS);
        assert_eq!(list("positions"), POSITIONS);
        assert_eq!(names["buttons"], BUTTONS);
    }

    #[test]
    fn every_key_fits_in_the_bits() {
        assert!(KEYS.len() <= 128);
        assert_eq!(Button::ALL.len(), BUTTONS);
        for (i, b) in Button::ALL.iter().enumerate() {
            assert_eq!(*b as usize, i);
        }
    }

    #[test]
    fn a_tap_resolves_through_the_mapping() {
        let mut presses = Pad::default();
        presses.buttons[EAST] = true;
        let mut config = InputConfig::default();
        assert!(config.resolve_presses(&presses)[Button::A as usize]);
        config.swap_ab(true);
        assert!(config.resolve_presses(&presses)[Button::B as usize]);
    }
}
