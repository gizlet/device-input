//! The C ABI (feature `capi`), for C programs and the Flutter runner on
//! Gizlet OS. The header is `rust/include/gizlet_device_input.h`; build the
//! static library with
//! `cargo rustc --release --features capi,evdev --crate-type staticlib`.

use crate::{bits, key_index, position_index, Capabilities, Frame, Input, InputConfig, Pad, Raw, GUIDE};
use std::ffi::{c_char, c_int, CStr};

/// One frame of controls, as `gizlet_input_state` in the header.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GizletInputState {
    /// Bit `n` for each Gizlet button held, in [`crate::Button::ALL`] order.
    pub buttons: u32,
    /// Bit `n` for each Gizlet button pressed since the previous read,
    /// including ones released again before it.
    pub presses: u32,
    /// Left x, left y, right x, right y past their dead zones; right and down
    /// positive.
    pub sticks: [f32; 4],
    /// The same before the dead zones.
    pub raw: [f32; 4],
    /// L2 and R2, 0..1.
    pub triggers: [f32; 2],
    /// Bits for volume up (0), volume down (1) and power (2), as
    /// [`crate::Extras`].
    pub extras_held: u8,
    pub extras_presses: u8,
    pub extras_system: u8,
    /// A controller's guide button is down; never a Gizlet button.
    pub guide: u8,
    /// Non-zero when no controller is connected and the keyboard acts as a
    /// virtual gamepad.
    pub keyboard_is_gamepad: u8,
}

/// One controller, as `gizlet_input_pad` in the header: buttons by
/// [`crate::POSITIONS`] (non-zero is down), then the axes as [`Pad::axes`].
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct GizletInputPad {
    pub buttons: [u8; 17],
    pub axes: [f32; 6],
}

/// One gamepad LED zone, as `gizlet_led_zone` in the header.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GizletLedZone {
    pub position: u8,
    pub rgb: u8,
    pub max_levels: u16,
    pub writable: u8,
}

/// Device feedback capabilities, as `gizlet_input_caps` in the header.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GizletInputCaps {
    pub rumble: u8,
    pub rumble_devices: u8,
    pub led_count: u8,
    pub leds: [GizletLedZone; 8],
}

impl From<&Capabilities> for GizletInputCaps {
    fn from(caps: &Capabilities) -> Self {
        let mut out = GizletInputCaps {
            rumble: caps.rumble as u8,
            rumble_devices: caps.rumble_devices.min(u8::MAX as usize) as u8,
            led_count: caps.leds.len().min(8) as u8,
            leds: [GizletLedZone::default(); 8],
        };
        for (dst, src) in out.leds.iter_mut().zip(caps.leds.iter().take(8)) {
            *dst = GizletLedZone {
                position: src.position as u8,
                rgb: src.rgb as u8,
                max_levels: src.max_levels,
                writable: src.writable as u8,
            };
        }
        out
    }
}

impl From<&GizletInputPad> for Pad {
    fn from(pad: &GizletInputPad) -> Pad {
        Pad { buttons: pad.buttons.map(|b| b != 0), axes: pad.axes }
    }
}

fn flags(keys: [bool; 3]) -> u8 {
    keys.iter().enumerate().fold(0, |acc, (i, &down)| acc | (down as u8) << i)
}

fn pairs(sticks: [(f32, f32); 2]) -> [f32; 4] {
    [sticks[0].0, sticks[0].1, sticks[1].0, sticks[1].1]
}

impl From<&Frame> for GizletInputState {
    fn from(frame: &Frame) -> GizletInputState {
        let mapped = &frame.mapped;
        GizletInputState {
            buttons: mapped.bits(),
            presses: bits(&frame.presses),
            sticks: pairs(mapped.sticks),
            raw: pairs(mapped.raw),
            triggers: mapped.triggers,
            extras_held: flags(frame.extras.held),
            extras_presses: flags(frame.extras.presses),
            extras_system: flags(frame.extras.system),
            guide: frame.guide as u8,
            keyboard_is_gamepad: frame.keyboard_is_gamepad as u8,
        }
    }
}

fn boxed(input: Input) -> *mut Input {
    Box::into_raw(Box::new(input))
}

/// The mapping the Launcher passed in `GIZLET_INPUT_CONFIG`, or the defaults,
/// with `GIZLET_SWAP_AB` applied.
#[unsafe(no_mangle)]
pub extern "C" fn gizlet_input_new() -> *mut Input {
    boxed(Input::new(InputConfig::load()))
}

/// The mapping in `json` (an input.json text), or the defaults when `json` is
/// null. A text that is not a version 1 configuration gives the defaults. As
/// for a file, `swap_ab` applies only to the defaults.
///
/// # Safety
///
/// `json` is null or a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gizlet_input_new_mapping(json: *const c_char, swap_ab: c_int) -> *mut Input {
    let mut config = if json.is_null() {
        InputConfig::default()
    } else {
        // SAFETY: the caller passes a NUL-terminated string.
        let text = unsafe { CStr::from_ptr(json) }.to_str().ok();
        text.and_then(InputConfig::parse).unwrap_or(InputConfig { from_file: true, ..InputConfig::default() })
    };
    config.swap_ab(swap_ab != 0);
    boxed(Input::new(config))
}

/// # Safety
///
/// `input` is null or came from `gizlet_input_new*` and is not used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gizlet_input_free(input: *mut Input) {
    if !input.is_null() {
        // SAFETY: the caller gives back a pointer from `boxed`.
        drop(unsafe { Box::from_raw(input) });
    }
}

/// Reads this frame's controls with the readers built in: the handheld's own
/// devices with `evdev`, the keyboard and gamepads with `raylib`. `time` is in
/// seconds, for rescanning devices.
///
/// # Safety
///
/// `input` came from `gizlet_input_new*`; `out` points to a
/// `gizlet_input_state`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gizlet_input_read(input: *mut Input, time: f64, out: *mut GizletInputState) {
    // SAFETY: the caller passes valid pointers, checked for null here.
    let (Some(input), Some(out)) = (unsafe { input.as_mut() }, unsafe { out.as_mut() }) else {
        return;
    };
    *out = GizletInputState::from(&input.read(time));
}

/// Maps state the program read itself: the keys held (bit `n` for each name
/// in the header's key list, split into two 64-bit halves), `count`
/// controllers, and optionally `presses`, the controller buttons pressed since
/// the previous call. `presses` may be null.
///
/// # Safety
///
/// `input` came from `gizlet_input_new*`; `pads` points to `count` pads (or
/// is null when `count` is 0); `out` points to a `gizlet_input_state`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gizlet_input_resolve(
    input: *const Input,
    keys_low: u64,
    keys_high: u64,
    pads: *const GizletInputPad,
    count: usize,
    presses: *const GizletInputPad,
    out: *mut GizletInputState,
) {
    // SAFETY: the caller passes valid pointers, checked for null here.
    let (Some(input), Some(out)) = (unsafe { input.as_ref() }, unsafe { out.as_mut() }) else {
        return;
    };
    #[cfg(not(target_os = "emscripten"))]
    if let Some(frame) = input.read_virtual() {
        *out = GizletInputState::from(&frame);
        return;
    }
    let pads: Vec<Pad> = if pads.is_null() || count == 0 {
        Vec::new()
    } else {
        // SAFETY: the caller passes `count` pads.
        unsafe { std::slice::from_raw_parts(pads, count) }.iter().map(Pad::from).collect()
    };
    // SAFETY: null or one pad.
    let presses = unsafe { presses.as_ref() }.map(Pad::from).unwrap_or_default();
    let raw = Raw { keys: (keys_high as u128) << 64 | keys_low as u128, pads };
    let mut frame = input.resolve(&raw, &presses);
    frame.guide = raw.pads.iter().any(|p| p.buttons[GUIDE]);
    *out = GizletInputState::from(&frame);
}

fn index_of(name: *const c_char, index: fn(&str) -> Option<usize>) -> c_int {
    if name.is_null() {
        return -1;
    }
    // SAFETY: the callers' contract: a NUL-terminated string.
    let name = unsafe { CStr::from_ptr(name) }.to_str().ok();
    name.and_then(index).map_or(-1, |i| i as c_int)
}

/// A key's bit, by its `KeyboardEvent.code` name, or -1.
///
/// # Safety
///
/// `name` is null or a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gizlet_input_key_index(name: *const c_char) -> c_int {
    index_of(name, key_index)
}

/// A controller button's index in `gizlet_input_pad.buttons`, by its SDL
/// position name, or -1.
///
/// # Safety
///
/// `name` is null or a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gizlet_input_position_index(name: *const c_char) -> c_int {
    index_of(name, position_index)
}

/// Queries the currently available rumble and gamepad LED capabilities.
///
/// # Safety
///
/// `input` is null or came from `gizlet_input_new*`; `out` is null or points
/// to a `gizlet_input_caps`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gizlet_input_caps_get(input: *const Input, out: *mut GizletInputCaps) {
    let Some(out) = (unsafe { out.as_mut() }) else {
        return;
    };
    let Some(input) = (unsafe { input.as_ref() }) else {
        *out = GizletInputCaps::default();
        return;
    };
    *out = GizletInputCaps::from(&input.capabilities());
}

/// Plays a dual-motor rumble effect (`strong` and `weak` in `0..=1`) for
/// `duration_ms` milliseconds.
///
/// # Safety
///
/// `input` is null or came from `gizlet_input_new*`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gizlet_input_rumble(input: *mut Input, strong: f32, weak: f32, duration_ms: u32) {
    if let Some(input) = unsafe { input.as_mut() } {
        input.rumble(strong, weak, duration_ms);
    }
}

/// Stops any active rumble effect.
///
/// # Safety
///
/// `input` is null or came from `gizlet_input_new*`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gizlet_input_stop_rumble(input: *mut Input) {
    if let Some(input) = unsafe { input.as_mut() } {
        input.stop_rumble();
    }
}

/// Sets every writable gamepad LED zone to `(r, g, b)`.
///
/// # Safety
///
/// `input` is null or came from `gizlet_input_new*`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gizlet_input_set_led(input: *mut Input, r: u8, g: u8, b: u8) {
    if let Some(input) = unsafe { input.as_mut() } {
        input.set_led(r, g, b);
    }
}

/// Sets one gamepad LED `zone` to `(r, g, b)`.
///
/// # Safety
///
/// `input` is null or came from `gizlet_input_new*`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gizlet_input_set_led_zone(input: *mut Input, zone: u8, r: u8, g: u8, b: u8) {
    if let Some(input) = unsafe { input.as_mut() } {
        input.set_led_zone(zone as usize, r, g, b);
    }
}

/// Turns off all writable gamepad LED zones.
///
/// # Safety
///
/// `input` is null or came from `gizlet_input_new*`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gizlet_input_clear_leds(input: *mut Input) {
    if let Some(input) = unsafe { input.as_mut() } {
        input.clear_leds();
    }
}

/// Non-zero when the out-of-process virtual gamepad channel (`GIZLET_VIRTUAL_INPUT`)
/// is active on `input`.
///
/// # Safety
///
/// `input` is null or came from `gizlet_input_new*`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gizlet_input_is_virtual(input: *const Input) -> c_int {
    unsafe { input.as_ref() }.is_some_and(Input::is_virtual) as c_int
}

/// This library's version, such as "2.4.0".
#[unsafe(no_mangle)]
pub extern "C" fn gizlet_input_version() -> *const c_char {
    concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr().cast()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Button;

    fn resolve(input: *const Input, keys: &[&str], pads: &[GizletInputPad]) -> GizletInputState {
        let keys = keys.iter().fold(0u128, |bits, k| bits | 1 << key_index(k).unwrap());
        let mut out = GizletInputState::default();
        unsafe {
            gizlet_input_resolve(
                input,
                keys as u64,
                (keys >> 64) as u64,
                pads.as_ptr(),
                pads.len(),
                std::ptr::null(),
                &mut out,
            )
        };
        out
    }

    #[test]
    fn the_defaults_and_a_mapping() {
        let defaults = unsafe { gizlet_input_new_mapping(std::ptr::null(), 0) };
        let state = resolve(defaults, &["KeyK", "KeyP"], &[]);
        assert_eq!(state.buttons, Button::A.bit() | Button::Start.bit());
        assert_eq!(state.keyboard_is_gamepad, 1);
        // F1 is past the first 64 keys and reserved: it presses nothing.
        assert_eq!(resolve(defaults, &["F1"], &[]).buttons, 0);
        let mapping = c"{\"version\":1,\"keyboard\":{\"a\":[\"Enter\"],\"b\":[\"KeyK\"]}}";
        let mapped = unsafe { gizlet_input_new_mapping(mapping.as_ptr(), 1) };
        assert_eq!(resolve(mapped, &["KeyK"], &[]).buttons, Button::B.bit());
        unsafe {
            gizlet_input_free(defaults);
            gizlet_input_free(mapped);
            gizlet_input_free(std::ptr::null_mut());
        }
    }

    #[test]
    fn controllers_presses_and_swap() {
        let swapped = unsafe { gizlet_input_new_mapping(std::ptr::null(), 1) };
        let east = unsafe { gizlet_input_position_index(c"east".as_ptr()) } as usize;
        let mut pad = GizletInputPad::default();
        pad.buttons[east] = 1;
        pad.buttons[GUIDE] = 1;
        pad.axes = [1.0, 0.0, 0.0, 0.0, 0.75, 0.0];
        let state = resolve(swapped, &[], &[pad]);
        assert_eq!(state.buttons, Button::B.bit() | Button::L2.bit());
        assert_eq!(state.triggers, [0.75, 0.0]);
        assert_eq!(state.sticks[0], 1.0);
        assert_eq!(state.guide, 1);
        assert_eq!(state.keyboard_is_gamepad, 0);
        let mut out = GizletInputState::default();
        unsafe { gizlet_input_resolve(swapped, 0, 0, std::ptr::null(), 0, &pad, &mut out) };
        assert_eq!(out.buttons, 0);
        assert_eq!(out.presses & Button::B.bit(), Button::B.bit());
        unsafe { gizlet_input_free(swapped) };
    }

    #[test]
    fn names_and_version() {
        assert_eq!(unsafe { gizlet_input_key_index(c"KeyA".as_ptr()) }, 0);
        assert_eq!(unsafe { gizlet_input_key_index(c"Nope".as_ptr()) }, -1);
        assert_eq!(unsafe { gizlet_input_position_index(c"guide".as_ptr()) }, GUIDE as c_int);
        let version = unsafe { CStr::from_ptr(gizlet_input_version()) };
        assert_eq!(version.to_str().unwrap(), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn feedback_capi_is_null_safe_and_converts_caps() {
        let caps = Capabilities {
            rumble: true,
            rumble_devices: 2,
            leds: vec![crate::LedZone {
                position: crate::LedPosition::Left,
                rgb: true,
                max_levels: 255,
                writable: true,
            }],
        };
        let c_caps = GizletInputCaps::from(&caps);
        assert_eq!(c_caps.rumble, 1);
        assert_eq!(c_caps.rumble_devices, 2);
        assert_eq!(c_caps.led_count, 1);
        assert_eq!(c_caps.leds[0], GizletLedZone { position: 1, rgb: 1, max_levels: 255, writable: 1 });

        let input = gizlet_input_new();
        let mut queried = GizletInputCaps { rumble: 1, rumble_devices: 9, led_count: 7, ..Default::default() };
        unsafe {
            gizlet_input_caps_get(std::ptr::null(), &mut queried);
            assert_eq!(queried, GizletInputCaps::default());
            gizlet_input_caps_get(input, std::ptr::null_mut());
            gizlet_input_caps_get(input, &mut queried);
            assert!(queried.led_count <= 8);
            gizlet_input_rumble(std::ptr::null_mut(), 1.0, 1.0, 50);
            gizlet_input_rumble(input, 0.5, 0.25, 100);
            gizlet_input_stop_rumble(std::ptr::null_mut());
            gizlet_input_stop_rumble(input);
            gizlet_input_set_led(std::ptr::null_mut(), 255, 0, 0);
            gizlet_input_set_led(input, 255, 0, 0);
            gizlet_input_set_led_zone(std::ptr::null_mut(), 0, 0, 255, 0);
            gizlet_input_set_led_zone(input, 0, 0, 255, 0);
            gizlet_input_clear_leds(std::ptr::null_mut());
            gizlet_input_clear_leds(input);
            gizlet_input_free(input);
        }
    }

    #[cfg(not(target_os = "emscripten"))]
    #[test]
    fn virtual_input_flows_through_capi_read_and_resolve() {
        let path = std::env::temp_dir().join(format!("gizlet-capi-vpad-{}.bin", std::process::id()));
        let mut writer = crate::virtual_input::VirtualPadWriter::create(&path).unwrap();
        let mut config = InputConfig::default();
        config.swap_ab(true);
        let input = boxed(Input::with_virtual_input(config, Some(path.clone())));
        assert_eq!(unsafe { gizlet_input_is_virtual(std::ptr::null()) }, 0);
        assert_eq!(unsafe { gizlet_input_is_virtual(input) }, 1);

        writer.publish(Button::A.bit(), Button::Start.bit(), [(0.5, -0.25), (0.0, 0.0)], [0.0, 0.75], 0).unwrap();

        let mut out = GizletInputState::default();
        unsafe { gizlet_input_read(input, 0.0, &mut out) };
        assert_eq!(out.buttons, Button::A.bit() | Button::R2.bit());
        assert_eq!(out.presses & Button::Start.bit(), Button::Start.bit());
        assert_eq!(out.sticks[0], 0.5);
        assert_eq!(out.sticks[1], -0.25);
        assert_eq!(out.keyboard_is_gamepad, 0);

        writer.publish(Button::B.bit(), 0, [(0.0, 0.0); 2], [0.0; 2], 0).unwrap();
        let mut resolved = GizletInputState::default();
        unsafe { gizlet_input_resolve(input, u64::MAX, 0, std::ptr::null(), 0, std::ptr::null(), &mut resolved) };
        assert_eq!(resolved.buttons, Button::B.bit());
        assert_eq!(resolved.keyboard_is_gamepad, 0);

        unsafe { gizlet_input_free(input) };
        let _ = std::fs::remove_file(&path);
    }
}
