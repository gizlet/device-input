//! The handheld's own controls and other controllers, read straight from
//! evdev on Gizlet OS.
//!
//! The R36S reports its buttons and sticks as `r36s_Gamepad` and its volume
//! keys as `gpio-keys-vol`. Linux's standard gamepad codes name buttons by
//! position (BTN_EAST, BTN_SOUTH, ...), so each device becomes a [`Pad`] and
//! the mapping decides which Gizlet button each position is. Keyboards are
//! left to the app's own reader. Devices are rescanned every two seconds for
//! hotplug.
//!
//! Gizlet OS changes the volume itself when the keys of
//! `/dev/input/gizlet-volume-keys` (or `GIZLET_VOLUME_KEYS_DEVICE`) are
//! pressed, whatever app is in front. Those keys are reported apart, in
//! [`Extras::system`], so an app can show them without acting on them a
//! second time.

pub use crate::input::{Extras, POWER, VOLUME_DOWN, VOLUME_UP};
use crate::{Pad, POSITIONS};
use std::ffi::CStr;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

const EV_KEY: u16 = 0x01;
const EV_ABS: u16 = 0x03;
const KEY_CNT: usize = 0x300;

const KEY_A: usize = 30;
const KEY_VOLUMEDOWN: usize = 114;
const KEY_VOLUMEUP: usize = 115;
const KEY_POWER: usize = 116;
const KEY_BACK: usize = 158;
const KEY_HOMEPAGE: usize = 172;
const BTN_SOUTH: usize = 0x130;
const BTN_EAST: usize = 0x131;
const BTN_NORTH: usize = 0x133;
const BTN_WEST: usize = 0x134;
const BTN_TL: usize = 0x136;
const BTN_TR: usize = 0x137;
const BTN_TL2: usize = 0x138;
const BTN_TR2: usize = 0x139;
const BTN_SELECT: usize = 0x13a;
const BTN_START: usize = 0x13b;
const BTN_MODE: usize = 0x13c;
const BTN_THUMBL: usize = 0x13d;
const BTN_THUMBR: usize = 0x13e;
const BTN_DPAD_UP: usize = 0x220;
const BTN_DPAD_DOWN: usize = 0x221;
const BTN_DPAD_LEFT: usize = 0x222;
const BTN_DPAD_RIGHT: usize = 0x223;

const ABS_X: usize = 0x00;
const ABS_Y: usize = 0x01;
const ABS_Z: usize = 0x02;
const ABS_RX: usize = 0x03;
const ABS_RY: usize = 0x04;
const ABS_RZ: usize = 0x05;
const ABS_GAS: usize = 0x09;
const ABS_BRAKE: usize = 0x0a;
const ABS_HAT0X: usize = 0x10;
const ABS_HAT0Y: usize = 0x11;
const ABS_CNT: usize = 0x40;

const BUS_I2C: u16 = 0x18;
const BUS_HOST: u16 = 0x19;
const USB_VENDOR_MICROSOFT: u16 = 0x045e;

/// Whether a Linux evdev device follows the `xpad` / Microsoft Xbox convention
/// where `BTN_NORTH` (`0x133` = `BTN_X`) is physical West (X) and `BTN_WEST`
/// (`0x134` = `BTN_Y`) is physical North (Y). Covers both real Linux `xpad` /
/// Xbox BLE controllers and `gizlet-inputd`'s canonical `Microsoft X-Box 360 pad`
/// (`045e:028e`).
fn has_xpad_xy_quirk(bustype: u16, vendor: u16, name: &str) -> bool {
    if bustype == BUS_HOST || bustype == BUS_I2C {
        return false;
    }
    if vendor == USB_VENDOR_MICROSOFT {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    lower.contains("x-box") || lower.contains("xbox 360") || lower.contains("xbox one")
}

/// Where a Linux code lands: a position in [`POSITIONS`] or one of the
/// [`Extras`] keys.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Slot {
    Position(&'static str),
    Extra(usize),
}

const MAP: [(usize, Slot); 20] = [
    (BTN_DPAD_UP, Slot::Position("dpad_up")),
    (BTN_DPAD_DOWN, Slot::Position("dpad_down")),
    (BTN_DPAD_LEFT, Slot::Position("dpad_left")),
    (BTN_DPAD_RIGHT, Slot::Position("dpad_right")),
    (BTN_EAST, Slot::Position("east")),
    (BTN_SOUTH, Slot::Position("south")),
    (BTN_NORTH, Slot::Position("north")),
    (BTN_WEST, Slot::Position("west")),
    (BTN_TL, Slot::Position("left_shoulder")),
    (BTN_TR, Slot::Position("right_shoulder")),
    (BTN_TL2, Slot::Position("left_trigger")),
    (BTN_TR2, Slot::Position("right_trigger")),
    (BTN_SELECT, Slot::Position("back")),
    (BTN_START, Slot::Position("start")),
    (BTN_MODE, Slot::Position("guide")),
    (BTN_THUMBL, Slot::Position("left_stick")),
    (BTN_THUMBR, Slot::Position("right_stick")),
    (KEY_VOLUMEUP, Slot::Extra(VOLUME_UP)),
    (KEY_VOLUMEDOWN, Slot::Extra(VOLUME_DOWN)),
    (KEY_POWER, Slot::Extra(POWER)),
];

fn position(name: &str) -> usize {
    POSITIONS.iter().position(|p| *p == name).expect("a known position")
}

/// Presses `slot` on `pad`: a digital trigger counts as fully pulled.
fn press(pad: &mut Pad, extras: &mut [bool; 3], slot: Slot) {
    match slot {
        Slot::Position("left_trigger") => pad.axes[4] = 1.0,
        Slot::Position("right_trigger") => pad.axes[5] = 1.0,
        Slot::Position(name) => pad.buttons[position(name)] = true,
        Slot::Extra(e) => extras[e] = true,
    }
}

/// The D-pad position a hat axis `code` at `value` points to, if any.
fn hat(code: usize, value: i32) -> Option<&'static str> {
    match (code, value.signum()) {
        (ABS_HAT0X, -1) => Some("dpad_left"),
        (ABS_HAT0X, 1) => Some("dpad_right"),
        (ABS_HAT0Y, -1) => Some("dpad_up"),
        (ABS_HAT0Y, 1) => Some("dpad_down"),
        _ => None,
    }
}

const VPAD_PHYS_PREFIX: &str = "gizlet-vpad/";

/// Whether an evdev `EVIOCGPHYS` string belongs to a canonical virtual gamepad
/// managed by `gizlet-inputd`.
pub(crate) fn is_vpad_phys(phys: &str) -> bool {
    phys.starts_with(VPAD_PHYS_PREFIX)
}

/// Reads the device's `EVIOCGPHYS` physical path string, or empty on failure.
pub(crate) fn device_phys(raw: libc::c_int) -> String {
    let mut phys = [0u8; 256];
    if unsafe { libc::ioctl(raw, eviocg(0x07, phys.len() - 1) as _, phys.as_mut_ptr()) } < 0 {
        return String::new();
    }
    CStr::from_bytes_until_nul(&phys).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

/// `_IOC(_IOC_READ, 'E', nr, size)`.
pub(crate) fn eviocg(nr: u64, size: usize) -> u64 {
    (2 << 30) | ((size as u64) << 16) | ((b'E' as u64) << 8) | nr
}

pub(crate) fn bit(bits: &[u8], n: usize) -> bool {
    bits.get(n / 8).is_some_and(|b| b & (1 << (n % 8)) != 0)
}

pub(crate) fn sorted_event_paths(dir_path: &std::path::Path) -> Vec<String> {
    let Ok(dir) = std::fs::read_dir(dir_path) else {
        return Vec::new();
    };
    let mut paths: Vec<String> = dir
        .flatten()
        .map(|e| e.path().to_string_lossy().into_owned())
        .filter(|p| p.rsplit('/').next().is_some_and(|n| n.starts_with("event")))
        .collect();
    paths.sort();
    paths
}

#[derive(Clone, Copy, Default)]
struct Abs {
    value: i32,
    min: i32,
    max: i32,
    flat: i32,
}

impl Abs {
    /// -1..1 around the middle of the range, with the driver's dead zone.
    fn centered(self) -> f32 {
        let half = (self.max - self.min) as f32 / 2.0;
        if half <= 0.0 {
            return 0.0;
        }
        let v = self.value as f32 - (self.min as f32 + half);
        if v.abs() <= self.flat as f32 {
            0.0
        } else {
            (v / half).clamp(-1.0, 1.0)
        }
    }

    /// 0..1 from the bottom of the range.
    fn ranged(self) -> f32 {
        let span = (self.max - self.min) as f32;
        if span <= 0.0 {
            0.0
        } else {
            ((self.value - self.min) as f32 / span).clamp(0.0, 1.0)
        }
    }
}

struct Device {
    path: String,
    fd: OwnedFd,
    name: String,
    gamepad: bool,
    /// Canonical virtual gamepad created by `gizlet-inputd` (`gizlet-vpad/*`).
    vpad: bool,
    /// Linux `xpad` / Microsoft Xbox convention: `BTN_NORTH` (`0x133`) is physical West,
    /// `BTN_WEST` (`0x134`) is physical North.
    xpad_xy_quirk: bool,
    /// The system turns this device's volume keys into volume changes.
    system_volume: bool,
    keys: Vec<bool>,
    abs: [Abs; ABS_CNT],
    has_abs: [bool; ABS_CNT],
}

impl Device {
    fn open(path: &str) -> Option<Device> {
        let c = std::ffi::CString::new(path).ok()?;
        let raw = unsafe { libc::open(c.as_ptr(), libc::O_RDONLY | libc::O_NONBLOCK | libc::O_CLOEXEC) };
        if raw < 0 {
            return None;
        }
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        let mut keys = [0u8; KEY_CNT / 8];
        if unsafe { libc::ioctl(raw, eviocg(0x20 + EV_KEY as u64, keys.len()) as _, keys.as_mut_ptr()) } < 0 {
            return None;
        }
        let gamepad =
            (BTN_SOUTH..=BTN_THUMBR).any(|b| bit(&keys, b)) || (BTN_DPAD_UP..=BTN_DPAD_RIGHT).any(|b| bit(&keys, b));
        let extra = [KEY_VOLUMEUP, KEY_VOLUMEDOWN, KEY_POWER].iter().any(|&k| bit(&keys, k));
        // Keyboards are the app's.
        if bit(&keys, KEY_A) || !(gamepad || extra) {
            return None;
        }
        let mut name = [0u8; 256];
        unsafe { libc::ioctl(raw, eviocg(0x06, name.len() - 1) as _, name.as_mut_ptr()) };
        let name = CStr::from_bytes_until_nul(&name).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut id_raw = [0u16; 4];
        let (bustype, vendor) = if unsafe { libc::ioctl(raw, eviocg(0x02, 8) as _, id_raw.as_mut_ptr()) } == 0 {
            (id_raw[0], id_raw[1])
        } else {
            (0, 0)
        };
        let xpad_xy_quirk = has_xpad_xy_quirk(bustype, vendor, &name);
        let vpad = is_vpad_phys(&device_phys(raw));
        let mut abs_bits = [0u8; ABS_CNT / 8];
        unsafe { libc::ioctl(raw, eviocg(0x20 + EV_ABS as u64, abs_bits.len()) as _, abs_bits.as_mut_ptr()) };
        let mut abs = [Abs::default(); ABS_CNT];
        let mut has_abs = [false; ABS_CNT];
        for (code, slot) in abs.iter_mut().enumerate() {
            if !bit(&abs_bits, code) {
                continue;
            }
            let mut info: libc::input_absinfo = unsafe { std::mem::zeroed() };
            let size = std::mem::size_of::<libc::input_absinfo>();
            if unsafe { libc::ioctl(raw, eviocg(0x40 + code as u64, size) as _, &mut info) } == 0 {
                *slot = Abs { value: info.value, min: info.minimum, max: info.maximum, flat: info.flat };
                has_abs[code] = true;
            }
        }
        // Buttons already held when the app starts.
        let mut held = [0u8; KEY_CNT / 8];
        unsafe { libc::ioctl(raw, eviocg(0x18, held.len()) as _, held.as_mut_ptr()) };
        let keys = (0..KEY_CNT).map(|k| bit(&held, k)).collect();
        // The configured device, or the default, may be a symlink to the node.
        let configured = std::env::var_os("GIZLET_VOLUME_KEYS_DEVICE").filter(|device| !device.is_empty());
        let system_volume = [configured.as_deref(), Some("/dev/input/gizlet-volume-keys".as_ref())]
            .into_iter()
            .flatten()
            .any(|device| {
                device == path || std::fs::canonicalize(device).is_ok_and(|node| node == std::path::Path::new(path))
            });
        Some(Device {
            path: path.to_string(),
            fd,
            name,
            gamepad,
            vpad,
            xpad_xy_quirk,
            system_volume,
            keys,
            abs,
            has_abs,
        })
    }

    fn trigger_axes(&self) -> (usize, usize) {
        let brake_gas =
            self.has_abs[ABS_BRAKE] && self.has_abs[ABS_GAS] && !self.has_abs[ABS_RX] && !self.has_abs[ABS_RY];
        if brake_gas {
            (ABS_BRAKE, ABS_GAS)
        } else {
            (ABS_Z, ABS_RZ)
        }
    }

    /// The system acts on this device's volume keys for every app.
    fn system_handles(&self, slot: Slot) -> bool {
        self.system_volume && matches!(slot, Slot::Extra(VOLUME_UP | VOLUME_DOWN))
    }

    fn slot(&self, code: usize) -> Option<Slot> {
        if self.xpad_xy_quirk {
            match code {
                BTN_NORTH => return Some(Slot::Position("west")),
                BTN_WEST => return Some(Slot::Position("north")),
                _ => {}
            }
        }
        MAP.iter().find(|&&(key, _)| key == code).map(|&(_, slot)| slot).or_else(|| {
            if !self.gamepad {
                return None;
            }
            match code {
                KEY_BACK => Some(Slot::Position("back")),
                KEY_HOMEPAGE => Some(Slot::Position("guide")),
                _ => None,
            }
        })
    }

    /// Applies pending events, adding each button that went down to
    /// `presses`, even if it went up again in the same batch. False when the
    /// device is gone.
    fn read(&mut self, presses: &mut Pad, extras: &mut [bool; 3]) -> bool {
        let mut events: [libc::input_event; 64] = unsafe { std::mem::zeroed() };
        loop {
            let size = std::mem::size_of_val(&events);
            let n = unsafe { libc::read(self.fd.as_raw_fd(), events.as_mut_ptr().cast(), size) };
            if n < 0 {
                return std::io::Error::last_os_error().raw_os_error() == Some(libc::EAGAIN);
            }
            if n == 0 {
                return false;
            }
            let count = n as usize / std::mem::size_of::<libc::input_event>();
            for e in &events[..count] {
                let code = e.code as usize;
                match e.type_ {
                    EV_KEY if code < KEY_CNT && e.value != 2 => {
                        if e.value == 1 && !self.keys[code] {
                            if let Some(slot) = self.slot(code) {
                                if !self.system_handles(slot) {
                                    press(presses, extras, slot);
                                }
                            }
                        }
                        self.keys[code] = e.value != 0;
                    }
                    EV_ABS if code < ABS_CNT => {
                        // A hat D-pad pushed into a direction it was not in.
                        if let Some(p) = hat(code, e.value) {
                            if hat(code, self.abs[code].value) != Some(p) {
                                presses.buttons[position(p)] = true;
                            }
                        }
                        // An analog trigger pulled past half-way from below half-way.
                        let (left_trigger, right_trigger) = self.trigger_axes();
                        let trigger_slot = if code == left_trigger {
                            Some(4)
                        } else if code == right_trigger {
                            Some(5)
                        } else {
                            None
                        };
                        let prev_ranged = trigger_slot.map(|_| self.abs[code].ranged());
                        self.abs[code].value = e.value;
                        if let (Some(slot), Some(prev)) = (trigger_slot, prev_ranged) {
                            if self.has_abs[code] {
                                let now = self.abs[code].ranged();
                                if prev < 0.5 && now >= 0.5 {
                                    presses.axes[slot] = presses.axes[slot].max(now);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            if count < events.len() {
                return true;
            }
        }
    }

    /// This device's controller state, adding its extra keys to `extras`.
    fn state(&self, extras: &mut Extras) -> Pad {
        let mut pad = Pad::default();
        let fallback = [(KEY_BACK, Slot::Position("back")), (KEY_HOMEPAGE, Slot::Position("guide"))];
        for (code, default_slot) in MAP.into_iter().chain(self.gamepad.then_some(fallback).into_iter().flatten()) {
            if self.keys[code] {
                let slot = self.slot(code).unwrap_or(default_slot);
                if self.system_handles(slot) {
                    if let Slot::Extra(e) = slot {
                        extras.system[e] = true;
                    }
                } else {
                    press(&mut pad, &mut extras.held, slot);
                }
            }
        }
        for code in [ABS_HAT0X, ABS_HAT0Y] {
            if let Some(p) = hat(code, self.abs[code].value).filter(|_| self.has_abs[code]) {
                pad.buttons[position(p)] = true;
            }
        }
        // Xbox BLE gamepads report right stick on Z/RZ and triggers on Brake/Gas.
        let brake_gas_triggers =
            self.has_abs[ABS_BRAKE] && self.has_abs[ABS_GAS] && !self.has_abs[ABS_RX] && !self.has_abs[ABS_RY];
        let (right_x, right_y, left_trigger, right_trigger) =
            if brake_gas_triggers { (ABS_Z, ABS_RZ, ABS_BRAKE, ABS_GAS) } else { (ABS_RX, ABS_RY, ABS_Z, ABS_RZ) };
        for (slot, code) in [ABS_X, ABS_Y, right_x, right_y].into_iter().enumerate() {
            if self.has_abs[code] {
                pad.axes[slot] = self.abs[code].centered();
            }
        }
        for (slot, code) in [(4, left_trigger), (5, right_trigger)] {
            if self.has_abs[code] {
                pad.axes[slot] = pad.axes[slot].max(self.abs[code].ranged());
            }
        }
        pad
    }
}

/// One poll of the devices.
#[derive(Clone, Debug, Default)]
pub struct Reading {
    /// Each gamepad's state, by position.
    pub pads: Vec<Pad>,
    /// Controller buttons pressed since the previous poll, including ones
    /// released again before it.
    pub presses: Pad,
    pub extras: Extras,
}

#[derive(Default)]
pub struct Evdev {
    devices: Vec<Device>,
    scanned: Option<f64>,
    /// Last observed `/dev/input` mtime, so periodic hotplug polling skips
    /// re-opening ignored nodes (vibrator, headphone jack, keyboard) while no
    /// device nodes have been added or removed.
    dir_mtime: Option<std::time::SystemTime>,
}

impl Evdev {
    fn has_vpad(&self) -> bool {
        self.devices.iter().any(|d| d.gamepad && d.vpad)
    }

    fn active_gamepad(d: &Device, vpad_only: bool) -> bool {
        d.gamepad && (!vpad_only || d.vpad)
    }

    /// Reads pending events. `time` is in seconds, for rescanning devices.
    pub fn poll(&mut self, time: f64) -> Reading {
        if self.scanned.is_none_or(|t| time - t > 2.0) {
            self.scanned = Some(time);
            self.maybe_scan(std::path::Path::new("/dev/input"));
        }
        let mut reading = Reading::default();
        let mut vpad_presses = Pad::default();
        let mut phys_presses = Pad::default();
        let mut presses = [false; 3];
        let before = self.devices.len();
        self.devices.retain_mut(|d| {
            let target = if d.vpad { &mut vpad_presses } else { &mut phys_presses };
            d.read(target, &mut presses)
        });
        if self.devices.len() < before {
            // A device disappeared; re-check `/dev/input` on the next poll even
            // if the filesystem mtime granularity matched the previous scan.
            self.dir_mtime = None;
        }
        let vpad_only = self.has_vpad();
        reading.presses = if vpad_only { vpad_presses } else { phys_presses };
        reading.extras.presses = presses;
        for d in &self.devices {
            let pad = d.state(&mut reading.extras);
            if Self::active_gamepad(d, vpad_only) {
                reading.pads.push(pad);
            }
        }
        reading
    }

    fn maybe_scan(&mut self, dir: &std::path::Path) -> bool {
        let mtime = std::fs::metadata(dir).and_then(|m| m.modified()).ok();
        if mtime.is_some() && self.dir_mtime == mtime {
            return false;
        }
        self.dir_mtime = mtime;
        self.scan(dir);
        true
    }

    fn scan(&mut self, dir_path: &std::path::Path) {
        for path in sorted_event_paths(dir_path) {
            if !self.devices.iter().any(|d| d.path == path) {
                if let Some(d) = Device::open(&path) {
                    self.devices.push(d);
                }
            }
        }
    }

    /// The connected controllers' names.
    pub fn pads(&self) -> Vec<String> {
        let vpad_only = self.has_vpad();
        self.devices.iter().filter(|d| Self::active_gamepad(d, vpad_only)).map(|d| d.name.clone()).collect()
    }

    /// Whether a gamepad is connected.
    pub fn has_gamepad(&self) -> bool {
        self.devices.iter().any(|d| d.gamepad)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixStream;

    /// A gamepad that also has the system's volume keys and a hat D-pad,
    /// read from the other end of a socket.
    fn test_device() -> (Device, UnixStream) {
        let (reader, writer) = UnixStream::pair().unwrap();
        reader.set_nonblocking(true).unwrap();
        let mut has_abs = [false; ABS_CNT];
        has_abs[ABS_HAT0X] = true;
        has_abs[ABS_HAT0Y] = true;
        let device = Device {
            path: String::new(),
            fd: reader.into(),
            name: String::new(),
            gamepad: true,
            vpad: false,
            xpad_xy_quirk: false,
            system_volume: true,
            keys: vec![false; KEY_CNT],
            abs: [Abs::default(); ABS_CNT],
            has_abs,
        };
        (device, writer)
    }

    fn send(writer: &UnixStream, events: &[(u16, usize, i32)]) {
        for &(type_, code, value) in events {
            let mut event: libc::input_event = unsafe { std::mem::zeroed() };
            event.type_ = type_;
            event.code = code as u16;
            event.value = value;
            let size = std::mem::size_of_val(&event);
            assert_eq!(unsafe { libc::write(writer.as_raw_fd(), (&raw const event).cast(), size) }, size as isize);
        }
    }

    fn down(pad: &Pad) -> Vec<&'static str> {
        (0..POSITIONS.len()).filter(|&p| pad.buttons[p]).map(|p| POSITIONS[p]).collect()
    }

    #[test]
    fn taps_released_in_the_same_batch_are_still_presses() {
        let (mut device, writer) = test_device();
        // Left and A tapped, the system's volume key tapped, and X only repeating.
        send(
            &writer,
            &[
                (EV_KEY, BTN_DPAD_LEFT, 1),
                (EV_KEY, BTN_DPAD_LEFT, 0),
                (EV_KEY, BTN_EAST, 1),
                (EV_KEY, BTN_EAST, 0),
                (EV_KEY, KEY_VOLUMEUP, 1),
                (EV_KEY, KEY_VOLUMEUP, 0),
                (EV_KEY, BTN_NORTH, 2),
            ],
        );
        let (mut presses, mut extras) = (Pad::default(), [false; 3]);
        assert!(device.read(&mut presses, &mut extras));
        assert_eq!(down(&presses), ["east", "dpad_left"]);
        assert_eq!(extras, [false; 3], "the system handles the volume key");
        let mut shown = Extras::default();
        assert_eq!(device.state(&mut shown), Pad::default(), "all released");
        let (mut next, mut extras) = (Pad::default(), [false; 3]);
        assert!(device.read(&mut next, &mut extras));
        assert_eq!(next, Pad::default(), "a press counts once");
    }

    #[test]
    fn hat_taps_released_in_the_same_batch_are_still_presses() {
        let (mut device, writer) = test_device();
        send(
            &writer,
            &[
                (EV_ABS, ABS_HAT0Y, 1),
                (EV_ABS, ABS_HAT0Y, 0),
                (EV_ABS, ABS_HAT0X, 1),
                (EV_ABS, ABS_HAT0X, -1),
                (EV_ABS, ABS_HAT0X, 0),
            ],
        );
        let (mut presses, mut extras) = (Pad::default(), [false; 3]);
        assert!(device.read(&mut presses, &mut extras));
        assert_eq!(down(&presses), ["dpad_down", "dpad_left", "dpad_right"]);
        send(&writer, &[(EV_ABS, ABS_HAT0Y, -1)]);
        let mut presses = Pad::default();
        assert!(device.read(&mut presses, &mut extras));
        assert_eq!(down(&presses), ["dpad_up"]);
        assert_eq!(down(&device.state(&mut Extras::default())), ["dpad_up"]);
    }

    #[test]
    fn held_volume_keys_of_the_system_are_only_shown() {
        let (mut device, writer) = test_device();
        send(&writer, &[(EV_KEY, KEY_VOLUMEDOWN, 1), (EV_KEY, BTN_TL2, 1)]);
        let (mut presses, mut extras) = (Pad::default(), [false; 3]);
        assert!(device.read(&mut presses, &mut extras));
        let mut shown = Extras::default();
        let pad = device.state(&mut shown);
        assert!(shown.system[VOLUME_DOWN] && !shown.held[VOLUME_DOWN]);
        assert_eq!(pad.axes[4], 1.0, "a digital L2 is fully pulled");
    }

    #[test]
    fn the_handheld_resolves_through_the_mapping() {
        let mut pad = Pad::default();
        pad.buttons[position("east")] = true;
        let mapped = crate::InputConfig::default().resolve(&crate::Raw { keys: 0, pads: vec![pad] });
        assert!(mapped.down(crate::Button::A));
    }

    #[test]
    fn rescan_skips_unchanged_directory_and_rescans_on_change() {
        let dir = std::env::temp_dir().join(format!("gizlet-evdev-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        let event0 = dir.join("event0");
        std::fs::write(&event0, b"").unwrap();

        let mut evdev = Evdev::default();
        assert!(evdev.maybe_scan(&dir), "first scan inspects the directory");
        assert!(evdev.dir_mtime.is_some());
        assert!(!evdev.maybe_scan(&dir), "unchanged mtime skips rescan");

        // Simulate a directory mtime change (e.g. a device plugged in).
        evdev.dir_mtime = Some(std::time::SystemTime::UNIX_EPOCH);
        assert!(evdev.maybe_scan(&dir), "changed mtime rescans the directory");
        assert!(!evdev.maybe_scan(&dir), "matching mtime skips again");

        // Clearing dir_mtime (as done on device disconnect) forces a rescan.
        evdev.dir_mtime = None;
        assert!(evdev.maybe_scan(&dir), "cleared mtime forces rescan");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn xbox_ble_maps_brake_gas_triggers_z_rz_right_stick_and_back_homepage() {
        let (mut device, writer) = test_device();
        for code in [ABS_X, ABS_Y, ABS_Z, ABS_RZ, ABS_GAS, ABS_BRAKE] {
            device.has_abs[code] = true;
            device.abs[code] = if code == ABS_GAS || code == ABS_BRAKE {
                Abs { value: 0, min: 0, max: 1023, flat: 0 }
            } else {
                Abs { value: 32768, min: 0, max: 65535, flat: 4096 }
            };
        }
        send(
            &writer,
            &[
                (EV_KEY, KEY_BACK, 1),
                (EV_KEY, KEY_HOMEPAGE, 1),
                (EV_ABS, ABS_Z, 65535),
                (EV_ABS, ABS_RZ, 0),
                (EV_ABS, ABS_BRAKE, 512),
                (EV_ABS, ABS_GAS, 1023),
            ],
        );
        let (mut presses, mut extras) = (Pad::default(), [false; 3]);
        assert!(device.read(&mut presses, &mut extras));
        assert_eq!(down(&presses), ["back", "guide"]);

        let pad = device.state(&mut Extras::default());
        assert_eq!(down(&pad), ["back", "guide"]);
        assert!((pad.axes[2] - 1.0).abs() < 1e-3, "ABS_Z -> right_x: {}", pad.axes[2]);
        assert!((pad.axes[3] + 1.0).abs() < 1e-3, "ABS_RZ -> right_y: {}", pad.axes[3]);
        assert!((pad.axes[4] - 512.0 / 1023.0).abs() < 1e-3, "ABS_BRAKE -> L2: {}", pad.axes[4]);
        assert!((pad.axes[5] - 1.0).abs() < 1e-3, "ABS_GAS -> R2: {}", pad.axes[5]);
    }

    #[test]
    fn non_gamepad_ignores_key_back_and_homepage() {
        let (mut device, writer) = test_device();
        device.gamepad = false;
        send(&writer, &[(EV_KEY, KEY_BACK, 1), (EV_KEY, KEY_HOMEPAGE, 1)]);
        let (mut presses, mut extras) = (Pad::default(), [false; 3]);
        assert!(device.read(&mut presses, &mut extras));
        assert_eq!(presses, Pad::default());
        assert_eq!(device.state(&mut Extras::default()), Pad::default());
    }

    #[test]
    fn analog_trigger_single_frame_tap_records_press() {
        let (mut device, writer) = test_device();
        for code in [ABS_Z, ABS_RZ] {
            device.has_abs[code] = true;
            device.abs[code] = Abs { value: 0, min: 0, max: 255, flat: 0 };
        }
        send(&writer, &[(EV_ABS, ABS_Z, 255), (EV_ABS, ABS_Z, 0), (EV_ABS, ABS_RZ, 100)]);
        let (mut presses, mut extras) = (Pad::default(), [false; 3]);
        assert!(device.read(&mut presses, &mut extras));
        assert_eq!(presses.axes[4], 1.0, "L2 analog tap crossed 0.5");
        assert_eq!(presses.axes[5], 0.0, "R2 below 0.5 does not trigger press");
        assert_eq!(device.state(&mut Extras::default()).axes[4], 0.0, "L2 released");

        // Crossing 0.5 from 100 -> 200 triggers R2 press once; further movement above 0.5 does not re-trigger.
        send(&writer, &[(EV_ABS, ABS_RZ, 200), (EV_ABS, ABS_RZ, 255)]);
        let (mut presses, mut extras) = (Pad::default(), [false; 3]);
        assert!(device.read(&mut presses, &mut extras));
        assert!(presses.axes[5] >= 0.5);
        send(&writer, &[(EV_ABS, ABS_RZ, 250)]);
        let (mut presses, mut extras) = (Pad::default(), [false; 3]);
        assert!(device.read(&mut presses, &mut extras));
        assert_eq!(presses.axes[5], 0.0);
    }

    #[test]
    fn vpad_preferred_over_physical_gamepads_with_automatic_fallback() {
        assert!(is_vpad_phys("gizlet-vpad/slot0"));
        assert!(!is_vpad_phys("gizlet-uinput-broker"));
        assert!(!is_vpad_phys(""));

        let (mut phys, phys_w) = test_device();
        phys.name = "H700 Gamepad".into();
        phys.vpad = false;
        let (mut vpad, vpad_w) = test_device();
        vpad.name = "Microsoft X-Box 360 pad".into();
        vpad.vpad = true;

        let mut evdev = Evdev { devices: vec![phys, vpad], scanned: Some(0.0), dir_mtime: None };
        assert_eq!(evdev.pads(), vec!["Microsoft X-Box 360 pad"]);

        send(&phys_w, &[(EV_KEY, BTN_SOUTH, 1)]);
        send(&vpad_w, &[(EV_KEY, BTN_EAST, 1)]);
        let reading = evdev.poll(0.5);
        assert_eq!(reading.pads.len(), 1);
        assert_eq!(down(&reading.pads[0]), ["east"]);
        assert_eq!(down(&reading.presses), ["east"]);

        // Disconnecting vpad seamlessly falls back to physical gamepad on the same poll.
        drop(vpad_w);
        send(&phys_w, &[(EV_KEY, BTN_NORTH, 1)]);
        let reading = evdev.poll(1.0);
        assert_eq!(evdev.pads(), vec!["H700 Gamepad"]);
        assert_eq!(reading.pads.len(), 1);
        assert_eq!(down(&reading.pads[0]), ["south", "north"]);
        assert_eq!(down(&reading.presses), ["north"]);
    }

    #[test]
    fn xpad_and_canonical_vpad_map_btn_north_to_west_and_btn_west_to_north() {
        assert!(has_xpad_xy_quirk(0x0003, 0x045e, "Microsoft X-Box 360 pad"));
        assert!(has_xpad_xy_quirk(0x0005, 0x045e, "Xbox Wireless Controller"));
        assert!(has_xpad_xy_quirk(0x0003, 0x2dc8, "8BitDo X-Box 360 pad"));
        assert!(!has_xpad_xy_quirk(BUS_HOST, 0x0001, "r36s_Gamepad"));
        assert!(!has_xpad_xy_quirk(BUS_HOST, 0x045e, "Synthetic Host Pad"));
        assert!(!has_xpad_xy_quirk(BUS_I2C, 0x045e, "Synthetic I2C Pad"));
        assert!(!has_xpad_xy_quirk(0x0005, 0x054c, "DualSense Wireless Controller"));

        let (mut xpad, writer) = test_device();
        xpad.name = "Microsoft X-Box 360 pad".into();
        xpad.vpad = true;
        xpad.xpad_xy_quirk = true;

        // Linux xpad emits BTN_NORTH (0x133 = BTN_X) for physical West (Xbox X / Gizlet Y),
        // and BTN_WEST (0x134 = BTN_Y) for physical North (Xbox Y / Gizlet X).
        send(&writer, &[(EV_KEY, BTN_NORTH, 1), (EV_KEY, BTN_NORTH, 0), (EV_KEY, BTN_WEST, 1)]);
        let (mut presses, mut extras) = (Pad::default(), [false; 3]);
        assert!(xpad.read(&mut presses, &mut extras));
        assert_eq!(down(&presses), ["west", "north"]);
        let state = xpad.state(&mut Extras::default());
        assert_eq!(down(&state), ["north"]);

        let mapped = crate::InputConfig::default().resolve(&crate::Raw { keys: 0, pads: vec![state] });
        assert!(mapped.down(crate::Button::X) && !mapped.down(crate::Button::Y));
        let mapped_west = crate::InputConfig::default().resolve(&crate::Raw { keys: 0, pads: vec![presses] });
        assert!(mapped_west.down(crate::Button::Y) && mapped_west.down(crate::Button::X));
    }
}
