//! In a browser: the state the gizlet.io player computed.
//!
//! The functions below come from `web/emscripten.js`, which a game links
//! with `--js-library`. They read the state that the game side of
//! `gizlet-input` received from the player, or, when the page runs outside
//! the player (a local `./scripts/dev.sh web`), from the page's own reader
//! with the defaults.

use crate::input::{Extras, Frame};
use crate::{Mapped, BUTTONS};

/// What `gizlet_input_v1` writes.
#[repr(C)]
#[derive(Default)]
struct State {
    /// Gizlet buttons held, bit `n` for [`crate::Button::ALL`]`[n]`.
    buttons: u32,
    /// Gizlet buttons pressed since the previous call.
    presses: u32,
    /// Left x, y, right x, y, past their dead zones.
    sticks: [f32; 4],
    /// The same as reported.
    raw: [f32; 4],
    /// L2 and R2, 0..1.
    triggers: [f32; 2],
    /// Non-zero when no controller is connected and the keyboard acts as a
    /// virtual gamepad.
    keyboard_is_gamepad: u32,
}

extern "C" {
    fn gizlet_input_v1(state: *mut State) -> i32;
}

pub(crate) fn frame() -> Frame {
    let mut state = State::default();
    unsafe { gizlet_input_v1(&mut state) };
    let bits = |b: u32| std::array::from_fn::<bool, BUTTONS, _>(|i| b >> i & 1 == 1);
    let pair = |v: &[f32; 4], s: usize| (v[2 * s], v[2 * s + 1]);
    let mapped = Mapped {
        buttons: bits(state.buttons),
        raw: [pair(&state.raw, 0), pair(&state.raw, 1)],
        sticks: [pair(&state.sticks, 0), pair(&state.sticks, 1)],
        triggers: state.triggers,
    };
    Frame {
        mapped,
        keys: Mapped::default(),
        pads: mapped,
        presses: bits(state.presses),
        extras: Extras::default(),
        guide: false,
        keyboard_is_gamepad: state.keyboard_is_gamepad != 0,
        controllers: Vec::new(),
    }
}
