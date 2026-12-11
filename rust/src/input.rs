//! The readers put together: one call a frame gives the Gizlet buttons,
//! whatever reported them.
//!
//! - In a browser (`wasm32-unknown-emscripten`) the gizlet.io player has
//!   already read and mapped the controls; the frame is its state.
//! - On Gizlet OS with the `evdev` feature, the handheld's own devices are the
//!   controllers, and raylib's view of the same gamepad is left out.
//! - With the `raylib` feature, the keyboard and, without evdev gamepads,
//!   raylib's gamepads.

use crate::{Capabilities, InputConfig, Mapped, Pad, Raw, BUTTONS};

/// The volume and power keys, which are not Gizlet buttons. Only Gizlet OS's
/// evdev devices report them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Extras {
    /// Held now, by [`VOLUME_UP`], [`VOLUME_DOWN`] and [`POWER`], when the app
    /// may act on them.
    pub held: [bool; 3],
    /// Pressed since the previous read, including keys released again.
    pub presses: [bool; 3],
    /// Held now and already handled by the system, such as Gizlet OS's volume
    /// keys: to show, not to act on.
    pub system: [bool; 3],
}

/// Index of each extra key in [`Extras`]' arrays.
pub const VOLUME_UP: usize = 0;
pub const VOLUME_DOWN: usize = 1;
pub const POWER: usize = 2;

/// One frame of controls.
#[derive(Clone, Debug, Default)]
pub struct Frame {
    /// The Gizlet buttons held, the sticks and the triggers.
    pub mapped: Mapped,
    /// The same from the keyboard alone.
    pub keys: Mapped,
    /// The same from the controllers alone. In a browser the player sends
    /// only the combination, which is reported here.
    pub pads: Mapped,
    /// Gizlet buttons pressed since the previous read, including ones
    /// released again before it, so a quick tap between two frames is not
    /// lost. Only readers that see such taps report them.
    pub presses: [bool; BUTTONS],
    pub extras: Extras,
    /// A controller's guide (home) button is down. It is never a Gizlet
    /// button; systems use it to leave an app.
    pub guide: bool,
    /// Whether the keyboard is acting as a virtual gamepad on this frame
    /// (desktop or browser with no controller connected). On Gizlet OS or when
    /// a controller is present, the keyboard stays pure text input.
    pub keyboard_is_gamepad: bool,
    /// The connected controllers' names.
    pub controllers: Vec<String>,
}

impl Frame {
    /// Held now or pressed since the previous frame.
    pub fn active(&self, b: crate::Button) -> bool {
        self.mapped.down(b) || self.presses[b as usize]
    }
}

#[cfg(any(test, feature = "raylib"))]
fn apply_keyboard(has_pad: bool, read_keys: impl FnOnce() -> u128, raw: &mut Raw, frame: &mut Frame) {
    // Only when no gamepad is connected does the keyboard act as a virtual gamepad.
    frame.keyboard_is_gamepad = !has_pad;
    if frame.keyboard_is_gamepad {
        raw.keys = read_keys();
    }
}

/// Reads the controls each frame.
pub struct Input {
    pub config: InputConfig,
    #[cfg(all(target_os = "linux", feature = "evdev"))]
    evdev: crate::evdev::Evdev,
    #[cfg(all(target_os = "linux", feature = "evdev"))]
    feedback: crate::feedback::Feedback,
}

impl Default for Input {
    fn default() -> Input {
        Input::new(InputConfig::load())
    }
}

impl Input {
    pub fn new(config: InputConfig) -> Input {
        Input {
            config,
            #[cfg(all(target_os = "linux", feature = "evdev"))]
            evdev: Default::default(),
            #[cfg(all(target_os = "linux", feature = "evdev"))]
            feedback: crate::feedback::Feedback::new(),
        }
    }

    /// The rumble and gamepad LED capabilities currently available.
    pub fn capabilities(&self) -> Capabilities {
        #[cfg(target_os = "emscripten")]
        {
            crate::web::capabilities()
        }
        #[cfg(all(target_os = "linux", feature = "evdev"))]
        {
            self.feedback.capabilities()
        }
        #[cfg(not(any(target_os = "emscripten", all(target_os = "linux", feature = "evdev"))))]
        {
            Capabilities::default()
        }
    }

    /// Plays a dual-motor rumble effect (`strong` and `weak` clamped to `0..=1`)
    /// for `duration_ms` milliseconds. Stops rumble if `duration_ms == 0` or
    /// both magnitudes are `<= 0`.
    pub fn rumble(&mut self, strong: f32, weak: f32, duration_ms: u32) {
        #[cfg(target_os = "emscripten")]
        {
            crate::web::rumble(strong, weak, duration_ms);
        }
        #[cfg(all(target_os = "linux", feature = "evdev"))]
        {
            self.feedback.rumble(strong, weak, duration_ms);
        }
        #[cfg(not(any(target_os = "emscripten", all(target_os = "linux", feature = "evdev"))))]
        {
            let _ = (strong, weak, duration_ms);
        }
    }

    /// Stops any active rumble effect.
    pub fn stop_rumble(&mut self) {
        #[cfg(target_os = "emscripten")]
        {
            crate::web::stop_rumble();
        }
        #[cfg(all(target_os = "linux", feature = "evdev"))]
        {
            self.feedback.stop_rumble();
        }
    }

    /// Sets every writable gamepad LED zone to `(r, g, b)`.
    pub fn set_led(&mut self, r: u8, g: u8, b: u8) {
        #[cfg(all(target_os = "linux", feature = "evdev"))]
        {
            self.feedback.set_led(r, g, b);
        }
        #[cfg(not(all(target_os = "linux", feature = "evdev")))]
        {
            let _ = (r, g, b);
        }
    }

    /// Sets one gamepad LED `zone` (index into [`Capabilities::leds`]) to `(r, g, b)`.
    pub fn set_led_zone(&mut self, zone: usize, r: u8, g: u8, b: u8) {
        #[cfg(all(target_os = "linux", feature = "evdev"))]
        {
            self.feedback.set_led_zone(zone, r, g, b);
        }
        #[cfg(not(all(target_os = "linux", feature = "evdev")))]
        {
            let _ = (zone, r, g, b);
        }
    }

    /// Turns off all writable gamepad LED zones.
    pub fn clear_leds(&mut self) {
        #[cfg(all(target_os = "linux", feature = "evdev"))]
        {
            self.feedback.clear_leds();
        }
    }

    /// This frame's controls. `time` is in seconds, for rescanning the
    /// handheld's devices.
    pub fn read(&mut self, time: f64) -> Frame {
        self.read_filtered(time, |_| {})
    }

    /// [`Input::read`], letting `filter` clear key bits (one for each of
    /// [`crate::KEYS`]) before they are mapped. In a browser the player reads
    /// the keyboard, and `filter` is not called.
    pub fn read_filtered(&mut self, time: f64, filter: impl FnOnce(&mut u128)) -> Frame {
        #[cfg(target_os = "emscripten")]
        {
            let _ = (time, filter);
            crate::web::frame()
        }
        #[cfg(not(target_os = "emscripten"))]
        {
            let mut raw = Raw::default();
            let mut frame = Frame::default();
            self.read_native(time, &mut raw, &mut frame);
            self.finish_native(raw, frame, filter)
        }
    }

    #[cfg(not(target_os = "emscripten"))]
    fn finish_native(&self, mut raw: Raw, mut frame: Frame, filter: impl FnOnce(&mut u128)) -> Frame {
        filter(&mut raw.keys);
        frame.guide = raw.pads.iter().any(|p| p.buttons[crate::GUIDE]);
        frame.mapped = self.config.resolve(&raw);
        frame.keys = self.config.resolve(&Raw { keys: raw.keys, pads: Vec::new() });
        frame.pads = self.config.resolve(&Raw { keys: 0, pads: raw.pads });
        frame
    }

    /// Resolves a frame from state read elsewhere, such as a test or a
    /// platform this crate has no reader for.
    pub fn resolve(&self, raw: &Raw, presses: &Pad) -> Frame {
        Frame {
            mapped: self.config.resolve(raw),
            presses: self.config.resolve_presses(presses),
            keyboard_is_gamepad: raw.pads.is_empty(),
            ..Frame::default()
        }
    }

    #[cfg(not(target_os = "emscripten"))]
    fn read_native(&mut self, time: f64, raw: &mut Raw, frame: &mut Frame) {
        let _ = (time, &raw, &frame);
        // The handheld's own devices replace raylib's view of the same gamepad.
        #[cfg(all(target_os = "linux", feature = "evdev"))]
        let has_pad = {
            self.feedback.poll(time);
            let reading = self.evdev.poll(time);
            raw.pads.extend(reading.pads);
            frame.presses = self.config.resolve_presses(&reading.presses);
            frame.extras = reading.extras;
            frame.controllers = self.evdev.pads();
            self.evdev.has_gamepad()
        };
        #[cfg(not(all(target_os = "linux", feature = "evdev")))]
        let has_pad = false;
        #[cfg(feature = "raylib")]
        {
            let mut has_pad = has_pad;
            if !has_pad {
                for (name, pad) in crate::raylib::pads() {
                    frame.controllers.push(name);
                    raw.pads.push(pad);
                    has_pad = true;
                }
            }
            apply_keyboard(has_pad, crate::raylib::keys, raw, frame);
        }
        let _ = has_pad;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Button;

    #[test]
    fn keyboard_acts_as_gamepad_only_without_a_controller() {
        let input = Input::new(InputConfig::default());
        let key_k = 1 << crate::key_index("KeyK").unwrap();

        let mut raw = Raw::default();
        let mut frame = Frame::default();
        apply_keyboard(false, || key_k, &mut raw, &mut frame);
        let frame = input.finish_native(raw, frame, |_| {});
        assert!(frame.keyboard_is_gamepad);
        assert!(frame.mapped.down(Button::A) && frame.keys.down(Button::A));

        let mut raw = Raw { keys: 0, pads: vec![Pad::default()] };
        let mut frame = Frame::default();
        apply_keyboard(true, || key_k, &mut raw, &mut frame);
        let frame = input.finish_native(raw, frame, |_| {});
        assert!(!frame.keyboard_is_gamepad);
        assert!(!frame.mapped.down(Button::A) && frame.keys.bits() == 0);
    }

    #[test]
    fn a_tap_counts_as_active() {
        let input = Input::new(InputConfig::default());
        let mut presses = Pad::default();
        presses.buttons[crate::position_index("east").unwrap()] = true;
        let frame = input.resolve(&Raw::default(), &presses);
        assert!(!frame.mapped.down(Button::A) && frame.active(Button::A));
        assert!(frame.keyboard_is_gamepad);
    }

    #[test]
    fn feedback_methods_are_safe_when_unsupported() {
        let mut input = Input::new(InputConfig::default());
        let caps = input.capabilities();
        let _ = (caps.rumble, caps.rumble_devices, caps.leds.len());
        input.rumble(1.0, 0.5, 100);
        input.rumble(f32::NAN, -1.0, 0);
        input.stop_rumble();
        input.set_led(255, 128, 0);
        input.set_led_zone(0, 10, 20, 30);
        input.set_led_zone(99, 10, 20, 30);
        input.clear_leds();
    }
}
