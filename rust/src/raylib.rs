//! The keyboard and raylib's gamepads.

use crate::{Pad, Raw, KEYS, POSITIONS};
use raylib_sys::{self as ffi, GamepadAxis as Axis, GamepadButton as G, KeyboardKey as K};
use std::sync::atomic::{AtomicU8, Ordering};

/// raylib's key for each of [`KEYS`], in the same order.
const RAYLIB_KEYS: [K; 76] = [
    K::KEY_A,
    K::KEY_B,
    K::KEY_C,
    K::KEY_D,
    K::KEY_E,
    K::KEY_F,
    K::KEY_G,
    K::KEY_H,
    K::KEY_I,
    K::KEY_J,
    K::KEY_K,
    K::KEY_L,
    K::KEY_M,
    K::KEY_N,
    K::KEY_O,
    K::KEY_P,
    K::KEY_Q,
    K::KEY_R,
    K::KEY_S,
    K::KEY_T,
    K::KEY_U,
    K::KEY_V,
    K::KEY_W,
    K::KEY_X,
    K::KEY_Y,
    K::KEY_Z,
    K::KEY_ZERO,
    K::KEY_ONE,
    K::KEY_TWO,
    K::KEY_THREE,
    K::KEY_FOUR,
    K::KEY_FIVE,
    K::KEY_SIX,
    K::KEY_SEVEN,
    K::KEY_EIGHT,
    K::KEY_NINE,
    K::KEY_UP,
    K::KEY_DOWN,
    K::KEY_LEFT,
    K::KEY_RIGHT,
    K::KEY_ENTER,
    K::KEY_SPACE,
    K::KEY_ESCAPE,
    K::KEY_BACKSPACE,
    K::KEY_TAB,
    K::KEY_MINUS,
    K::KEY_EQUAL,
    K::KEY_LEFT_BRACKET,
    K::KEY_RIGHT_BRACKET,
    K::KEY_BACKSLASH,
    K::KEY_SEMICOLON,
    K::KEY_APOSTROPHE,
    K::KEY_GRAVE,
    K::KEY_COMMA,
    K::KEY_PERIOD,
    K::KEY_SLASH,
    K::KEY_LEFT_SHIFT,
    K::KEY_RIGHT_SHIFT,
    K::KEY_LEFT_CONTROL,
    K::KEY_RIGHT_CONTROL,
    K::KEY_LEFT_ALT,
    K::KEY_RIGHT_ALT,
    K::KEY_LEFT_SUPER,
    K::KEY_RIGHT_SUPER,
    K::KEY_F1,
    K::KEY_F2,
    K::KEY_F3,
    K::KEY_F4,
    K::KEY_F5,
    K::KEY_F6,
    K::KEY_F7,
    K::KEY_F8,
    K::KEY_F9,
    K::KEY_F10,
    K::KEY_F11,
    K::KEY_F12,
];

/// raylib's button for each of [`POSITIONS`]; the triggers are read from
/// their axes.
const RAYLIB_BUTTONS: [Option<G>; 17] = [
    Some(G::GAMEPAD_BUTTON_RIGHT_FACE_DOWN),
    Some(G::GAMEPAD_BUTTON_RIGHT_FACE_RIGHT),
    Some(G::GAMEPAD_BUTTON_RIGHT_FACE_LEFT),
    Some(G::GAMEPAD_BUTTON_RIGHT_FACE_UP),
    Some(G::GAMEPAD_BUTTON_MIDDLE_LEFT),
    Some(G::GAMEPAD_BUTTON_MIDDLE),
    Some(G::GAMEPAD_BUTTON_MIDDLE_RIGHT),
    Some(G::GAMEPAD_BUTTON_LEFT_THUMB),
    Some(G::GAMEPAD_BUTTON_RIGHT_THUMB),
    Some(G::GAMEPAD_BUTTON_LEFT_TRIGGER_1),
    Some(G::GAMEPAD_BUTTON_RIGHT_TRIGGER_1),
    Some(G::GAMEPAD_BUTTON_LEFT_FACE_UP),
    Some(G::GAMEPAD_BUTTON_LEFT_FACE_DOWN),
    Some(G::GAMEPAD_BUTTON_LEFT_FACE_LEFT),
    Some(G::GAMEPAD_BUTTON_LEFT_FACE_RIGHT),
    None,
    None,
];

const _: () = assert!(RAYLIB_KEYS.len() == KEYS.len() && RAYLIB_BUTTONS.len() == POSITIONS.len());

/// The raylib key for a key in [`KEYS`].
pub fn raylib_key(index: usize) -> K {
    RAYLIB_KEYS[index]
}

/// The keys held now, one bit for each of [`KEYS`].
pub fn keys() -> u128 {
    let mut keys = 0;
    for (k, key) in RAYLIB_KEYS.iter().enumerate() {
        if unsafe { ffi::IsKeyDown(*key as i32) } {
            keys |= 1 << k;
        }
    }
    keys
}

/// Which of the four gamepads' triggers have reported a value other than 0
/// since the gamepad connected, two bits a gamepad.
static TRIGGERS_SEEN: AtomicU8 = AtomicU8::new(0);

/// A raylib trigger axis as 0..1. raylib reports a trigger from -1, released,
/// to 1, and keeps one the controller does not have at 0. So a trigger reads
/// as released until it has reported anything but 0, which `seen` records;
/// after that 0 is half pulled.
fn trigger(axis: f32, seen: &mut bool) -> f32 {
    *seen |= axis != 0.0;
    if !*seen {
        return 0.0;
    }
    ((axis + 1.0) * 0.5).clamp(0.0, 1.0)
}

/// Up to four of raylib's gamepads, with their names.
pub fn pads() -> Vec<(String, Pad)> {
    let mut out = Vec::new();
    let mut seen = TRIGGERS_SEEN.load(Ordering::Relaxed);
    for g in 0..4 {
        let bits = 0b11 << (2 * g);
        if !unsafe { ffi::IsGamepadAvailable(g) } {
            seen &= !bits;
            continue;
        }
        let mut pad = Pad::default();
        for (p, button) in RAYLIB_BUTTONS.iter().enumerate() {
            if let Some(button) = button {
                pad.buttons[p] = unsafe { ffi::IsGamepadButtonDown(g, *button as i32) };
            }
        }
        let axes = [
            Axis::GAMEPAD_AXIS_LEFT_X,
            Axis::GAMEPAD_AXIS_LEFT_Y,
            Axis::GAMEPAD_AXIS_RIGHT_X,
            Axis::GAMEPAD_AXIS_RIGHT_Y,
            Axis::GAMEPAD_AXIS_LEFT_TRIGGER,
            Axis::GAMEPAD_AXIS_RIGHT_TRIGGER,
        ];
        for (a, axis) in axes.into_iter().enumerate() {
            let v = unsafe { ffi::GetGamepadAxisMovement(g, axis as i32) };
            if a < 4 {
                pad.axes[a] = v.clamp(-1.0, 1.0);
            } else {
                let bit = 1 << (2 * g + a as i32 - 4);
                let mut this = seen & bit != 0;
                pad.axes[a] = trigger(v, &mut this);
                if this {
                    seen |= bit;
                }
            }
        }
        let name = unsafe {
            let p = ffi::GetGamepadName(g);
            if p.is_null() {
                format!("Gamepad {}", g + 1)
            } else {
                std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        };
        out.push((name, pad));
    }
    TRIGGERS_SEEN.store(seen, Ordering::Relaxed);
    out
}

/// This frame's keys and up to four of raylib's gamepads. With `pads` false
/// the gamepads are left out, for example on Gizlet OS, where the handheld's
/// own devices replace raylib's view of them.
pub fn read_raylib(with_pads: bool) -> Raw {
    Raw { keys: keys(), pads: if with_pads { pads().into_iter().map(|(_, p)| p).collect() } else { Vec::new() } }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_trigger_axis_is_released() {
        let mut missing = false;
        assert_eq!(trigger(0.0, &mut missing), 0.0);
        assert_eq!(trigger(0.0, &mut missing), 0.0);
        assert!(!missing);
    }

    #[test]
    fn a_present_trigger_reads_its_midpoint() {
        let mut present = false;
        assert_eq!(trigger(-1.0, &mut present), 0.0);
        assert!(present);
        assert_eq!(trigger(0.0, &mut present), 0.5);
        assert_eq!(trigger(0.5, &mut present), 0.75);
        assert_eq!(trigger(1.0, &mut present), 1.0);
    }
}
