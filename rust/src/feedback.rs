//! Controller rumble (`EV_FF` / `FF_RUMBLE`) and gamepad RGB LED feedback
//! (`/sys/class/leds/`).

/// Position of a controller or handheld LED zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum LedPosition {
    All = 0,
    Left = 1,
    Right = 2,
    Center = 3,
}

/// One addressable LED zone on the device or connected controller.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LedZone {
    pub position: LedPosition,
    pub rgb: bool,
    /// Maximum brightness level per channel (`1` for GPIO binary, `255` for PWM/RGB).
    pub max_levels: u16,
    /// Whether this process has write permission to the zone's sysfs files.
    pub writable: bool,
}

/// Feedback capabilities currently available on this device.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    pub rumble: bool,
    pub rumble_devices: usize,
    pub leds: Vec<LedZone>,
}

/// Clamps `v` to `0.0..=1.0`, mapping non-finite values to `0.0`.
#[cfg(any(test, target_os = "emscripten", all(target_os = "linux", feature = "evdev")))]
pub(crate) fn clamp_unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

#[cfg(any(test, all(target_os = "linux", feature = "evdev")))]
mod leds {
    use super::{LedPosition, LedZone};
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum ColorChannel {
        Red,
        Green,
        Blue,
        Mono,
    }

    #[derive(Debug)]
    struct SingleChannel {
        color: ColorChannel,
        brightness: PathBuf,
        max_brightness: u32,
        writable: bool,
        touched: bool,
    }

    #[derive(Debug)]
    enum ZoneBackend {
        Channels(Vec<SingleChannel>),
        Multicolor {
            brightness: PathBuf,
            multi_intensity: PathBuf,
            order: Vec<ColorChannel>,
            max_brightness: u32,
            writable: bool,
            touched: bool,
        },
    }

    #[derive(Debug)]
    struct ManagedLedZone {
        zone: LedZone,
        backend: ZoneBackend,
    }

    /// Discovered gamepad/controller LED zones and their sysfs channel handles.
    #[derive(Debug, Default)]
    pub(crate) struct LedBank {
        zones: Vec<ManagedLedZone>,
    }

    const SYSTEM_TOKENS: &[&str] = &[
        "status",
        "charging",
        "charge",
        "battery",
        "heartbeat",
        "alive",
        "capslock",
        "numlock",
        "scrolllock",
        "compose",
        "kana",
        "power",
        "pwr",
        "disk",
        "activity",
        "mute",
        "micmute",
    ];

    const SYSTEM_PREFIXES: &[&str] = &["mmc", "phy", "wlan", "ath", "rtw", "wifi", "rfkill"];

    fn rgb_suffix_position(rest: &str) -> Option<LedPosition> {
        let is_pos = |short: &str, long: &str, alt: Option<&str>| {
            if rest == short || rest.starts_with(long) || alt.is_some_and(|a| rest.starts_with(a)) {
                return true;
            }
            let Some(after) = rest.strip_prefix(short) else {
                return false;
            };
            after.starts_with(['_', '-', ':'])
                || after.starts_with("stick")
                || after.as_bytes().first().is_some_and(u8::is_ascii_digit)
        };
        if is_pos("l", "left", None) {
            Some(LedPosition::Left)
        } else if is_pos("r", "right", None) {
            Some(LedPosition::Right)
        } else if is_pos("c", "center", Some("centre")) {
            Some(LedPosition::Center)
        } else {
            None
        }
    }

    fn tokenize(lower: &str) -> Vec<&str> {
        lower.split([':', '-', '_', '.']).filter(|t| !t.is_empty()).collect()
    }

    pub(crate) fn is_gamepad_led_name(name: &str) -> bool {
        let lower = name.to_ascii_lowercase();
        if lower.contains("backlight") || SYSTEM_PREFIXES.iter().any(|p| lower.starts_with(p)) {
            return false;
        }
        let tokens = tokenize(&lower);
        if tokens.iter().any(|t| SYSTEM_TOKENS.contains(t)) {
            return false;
        }
        if lower.contains("gamepad") || lower.contains("joystick") {
            return true;
        }
        lower.strip_prefix("rgb:").and_then(rgb_suffix_position).is_some()
    }

    fn token_position(token: &str, allow_short: bool) -> Option<LedPosition> {
        let short_match = |ch: char| {
            allow_short
                && (token.len() == 1 && token.starts_with(ch)
                    || (token.starts_with(ch) && token[1..].bytes().all(|b| b.is_ascii_digit())))
        };
        if token == "left" || token == "leftstick" || token == "lstick" || short_match('l') {
            Some(LedPosition::Left)
        } else if token == "right" || token == "rightstick" || token == "rstick" || short_match('r') {
            Some(LedPosition::Right)
        } else if token == "center" || token == "centre" || token == "cstick" || short_match('c') {
            Some(LedPosition::Center)
        } else {
            None
        }
    }

    fn token_color(token: &str) -> Option<ColorChannel> {
        match token {
            "red" => Some(ColorChannel::Red),
            "green" => Some(ColorChannel::Green),
            "blue" => Some(ColorChannel::Blue),
            _ => None,
        }
    }

    fn parse_name(name: &str) -> (LedPosition, ColorChannel, String) {
        let lower = name.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("rgb:") {
            if let Some(pos) = rgb_suffix_position(rest) {
                let mut color = ColorChannel::Mono;
                let mut stem = Vec::new();
                for token in tokenize(&lower) {
                    if let Some(c) = token_color(token) {
                        color = c;
                    } else {
                        stem.push(token);
                    }
                }
                return (pos, color, stem.join(":"));
            }
        }
        let tokens = tokenize(&lower);
        let allow_short = tokens.iter().any(|t| matches!(*t, "rgb" | "gamepad" | "joystick"));
        let mut pos = LedPosition::All;
        let mut color = ColorChannel::Mono;
        let mut stem = Vec::new();
        for token in tokens {
            if let Some(c) = token_color(token) {
                color = c;
                continue;
            }
            if pos == LedPosition::All {
                if let Some(p) = token_position(token, allow_short) {
                    pos = p;
                }
            }
            stem.push(token);
        }
        (pos, color, stem.join(":"))
    }

    /// Scales an 8-bit color component to `0..=max_brightness`.
    pub(crate) fn scale_channel(val: u8, max_brightness: u32) -> u32 {
        if max_brightness <= 1 {
            u32::from(val >= 128)
        } else {
            (val as u32 * max_brightness + 127) / 255
        }
    }

    fn is_writable(path: &Path) -> bool {
        let Ok(meta) = std::fs::metadata(path) else {
            return false;
        };
        if meta.permissions().readonly() {
            return false;
        }
        std::fs::OpenOptions::new().write(true).open(path).is_ok()
    }

    fn read_max_brightness(dir: &Path) -> u32 {
        std::fs::read_to_string(dir.join("max_brightness"))
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok())
            .unwrap_or(1)
            .max(1)
    }

    fn write_sysfs(path: &Path, text: &str) -> bool {
        std::fs::write(path, text).is_ok()
    }

    fn channel_value(color: ColorChannel, r: u8, g: u8, b: u8) -> u8 {
        match color {
            ColorChannel::Red => r,
            ColorChannel::Green => g,
            ColorChannel::Blue => b,
            ColorChannel::Mono => r.max(g).max(b),
        }
    }

    impl LedBank {
        #[cfg(any(all(target_os = "linux", feature = "evdev"), all(unix, test)))]
        pub(crate) fn from_sysfs(root: &Path) -> Self {
            let Ok(entries) = std::fs::read_dir(root) else {
                return Self::default();
            };
            let dirs: Vec<(String, PathBuf)> = entries
                .flatten()
                .filter_map(|e| {
                    let path = e.path();
                    path.is_dir().then(|| (e.file_name().to_string_lossy().into_owned(), path))
                })
                .collect();
            Self::from_entries(dirs)
        }

        pub(crate) fn from_entries(mut dirs: Vec<(String, PathBuf)>) -> Self {
            dirs.sort_by(|a, b| a.0.cmp(&b.0));

            let mut grouped: BTreeMap<(u8, String), Vec<(LedPosition, SingleChannel)>> = BTreeMap::new();
            let mut multicolor: Vec<((u8, String), ManagedLedZone)> = Vec::new();

            for (name, dir) in dirs {
                if !is_gamepad_led_name(&name) {
                    continue;
                }
                let brightness = dir.join("brightness");
                if !brightness.is_file() {
                    continue;
                }
                let max_brightness = read_max_brightness(&dir);
                let (position, color, stem) = parse_name(&name);
                let multi_intensity = dir.join("multi_intensity");
                let multi_index = dir.join("multi_index");
                if multi_intensity.is_file() && multi_index.is_file() {
                    let order: Vec<ColorChannel> = std::fs::read_to_string(&multi_index)
                        .unwrap_or_default()
                        .split_whitespace()
                        .map(|t| token_color(&t.to_ascii_lowercase()).unwrap_or(ColorChannel::Mono))
                        .collect();
                    if !order.is_empty() {
                        let rgb_count = order
                            .iter()
                            .filter(|c| matches!(c, ColorChannel::Red | ColorChannel::Green | ColorChannel::Blue))
                            .count();
                        let writable = is_writable(&brightness) && is_writable(&multi_intensity);
                        let zone = LedZone {
                            position,
                            rgb: rgb_count >= 2,
                            max_levels: max_brightness.min(u16::MAX as u32) as u16,
                            writable,
                        };
                        multicolor.push((
                            (position as u8, stem),
                            ManagedLedZone {
                                zone,
                                backend: ZoneBackend::Multicolor {
                                    brightness,
                                    multi_intensity,
                                    order,
                                    max_brightness,
                                    writable,
                                    touched: false,
                                },
                            },
                        ));
                        continue;
                    }
                }
                let writable = is_writable(&brightness);
                let ch = SingleChannel { color, brightness, max_brightness, writable, touched: false };
                grouped.entry((position as u8, stem)).or_default().push((position, ch));
            }

            let mut all_zones: Vec<((u8, String), ManagedLedZone)> = multicolor;
            for (key, list) in grouped {
                let position = list[0].0;
                let channels: Vec<SingleChannel> = list.into_iter().map(|(_, c)| c).collect();
                let mut has_rgb = [false; 3];
                for c in &channels {
                    match c.color {
                        ColorChannel::Red => has_rgb[0] = true,
                        ColorChannel::Green => has_rgb[1] = true,
                        ColorChannel::Blue => has_rgb[2] = true,
                        ColorChannel::Mono => {}
                    }
                }
                let rgb = has_rgb.into_iter().filter(|&b| b).count() >= 2;
                let max_levels =
                    channels.iter().map(|c| c.max_brightness).min().unwrap_or(1).min(u16::MAX as u32) as u16;
                let writable = channels.iter().all(|c| c.writable);
                let zone = LedZone { position, rgb, max_levels, writable };
                all_zones.push((key, ManagedLedZone { zone, backend: ZoneBackend::Channels(channels) }));
            }

            all_zones.sort_by(|a, b| a.0.cmp(&b.0));
            LedBank { zones: all_zones.into_iter().map(|(_, z)| z).collect() }
        }

        pub(crate) fn zones(&self) -> Vec<LedZone> {
            self.zones.iter().map(|z| z.zone.clone()).collect()
        }

        pub(crate) fn set_zone(&mut self, index: usize, r: u8, g: u8, b: u8) {
            let Some(entry) = self.zones.get_mut(index) else {
                return;
            };
            if !entry.zone.writable {
                return;
            }
            Self::write_entry(entry, r, g, b, true);
        }

        pub(crate) fn set_all(&mut self, r: u8, g: u8, b: u8) {
            for entry in &mut self.zones {
                if entry.zone.writable {
                    Self::write_entry(entry, r, g, b, true);
                }
            }
        }

        pub(crate) fn clear(&mut self) {
            for entry in &mut self.zones {
                if entry.zone.writable {
                    Self::write_entry(entry, 0, 0, 0, false);
                }
            }
        }

        fn write_entry(entry: &mut ManagedLedZone, r: u8, g: u8, b: u8, mark_touched: bool) {
            match &mut entry.backend {
                ZoneBackend::Channels(channels) => {
                    for ch in channels {
                        if !ch.writable {
                            continue;
                        }
                        let raw = channel_value(ch.color, r, g, b);
                        let val = scale_channel(raw, ch.max_brightness);
                        if write_sysfs(&ch.brightness, &val.to_string()) {
                            ch.touched = mark_touched;
                        }
                    }
                }
                ZoneBackend::Multicolor { brightness, multi_intensity, order, max_brightness, writable, touched } => {
                    if !*writable {
                        return;
                    }
                    let intensity: Vec<String> = order
                        .iter()
                        .map(|&c| scale_channel(channel_value(c, r, g, b), *max_brightness).to_string())
                        .collect();
                    let master = if r == 0 && g == 0 && b == 0 { "0".to_string() } else { max_brightness.to_string() };
                    if write_sysfs(multi_intensity, &intensity.join(" ")) && write_sysfs(brightness, &master) {
                        *touched = mark_touched;
                    }
                }
            }
        }
    }

    impl Drop for LedBank {
        fn drop(&mut self) {
            for entry in &mut self.zones {
                match &mut entry.backend {
                    ZoneBackend::Channels(channels) => {
                        for ch in channels {
                            if ch.touched && ch.writable {
                                let _ = write_sysfs(&ch.brightness, "0");
                                ch.touched = false;
                            }
                        }
                    }
                    ZoneBackend::Multicolor { brightness, multi_intensity, order, writable, touched, .. } => {
                        if *touched && *writable {
                            let zeros = vec!["0"; order.len()].join(" ");
                            let _ = write_sysfs(multi_intensity, &zeros);
                            let _ = write_sysfs(brightness, "0");
                            *touched = false;
                        }
                    }
                }
            }
        }
    }
}

#[cfg(all(target_os = "linux", feature = "evdev"))]
mod linux {
    use super::leds::LedBank;
    use super::{clamp_unit, Capabilities};
    use crate::evdev::{bit, device_phys, eviocg, is_vpad_phys, sorted_event_paths};
    use std::ffi::CString;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;
    use std::time::{Duration, Instant, SystemTime};

    const EV_FF: u16 = 0x15;
    const EV_CNT: usize = 0x20;
    const FF_RUMBLE: usize = 0x50;
    const FF_CNT: usize = 0x80;

    fn eviocw(nr: u64, size: usize) -> u64 {
        (1 << 30) | ((size as u64) << 16) | ((b'E' as u64) << 8) | nr
    }

    fn eviocsff() -> u64 {
        eviocw(0x80, std::mem::size_of::<libc::ff_effect>())
    }

    fn eviocrmff() -> u64 {
        eviocw(0x81, std::mem::size_of::<libc::c_int>())
    }

    fn not_enodev(rc: isize) -> bool {
        rc >= 0 || std::io::Error::last_os_error().raw_os_error() != Some(libc::ENODEV)
    }

    struct RumbleDevice {
        path: String,
        dev_ino: (u64, u64),
        fd: OwnedFd,
        vpad: bool,
        effect_id: Option<i16>,
    }

    impl RumbleDevice {
        fn open(path: &str) -> Option<Self> {
            let c = CString::new(path).ok()?;
            let raw = unsafe { libc::open(c.as_ptr(), libc::O_RDWR | libc::O_NONBLOCK | libc::O_CLOEXEC) };
            if raw < 0 {
                return None;
            }
            let fd = unsafe { OwnedFd::from_raw_fd(raw) };
            let mut ev_bits = [0u8; EV_CNT / 8];
            if unsafe { libc::ioctl(raw, eviocg(0x20, ev_bits.len()) as _, ev_bits.as_mut_ptr()) } < 0 {
                return None;
            }
            if !bit(&ev_bits, EV_FF as usize) {
                return None;
            }
            let mut ff_bits = [0u8; FF_CNT / 8];
            if unsafe { libc::ioctl(raw, eviocg(0x20 + EV_FF as u64, ff_bits.len()) as _, ff_bits.as_mut_ptr()) } < 0 {
                return None;
            }
            if !bit(&ff_bits, FF_RUMBLE) {
                return None;
            }
            let meta = std::fs::metadata(path).ok()?;
            let vpad = is_vpad_phys(&device_phys(raw));
            Some(Self { path: path.to_string(), dev_ino: (meta.rdev(), meta.ino()), fd, vpad, effect_id: None })
        }

        fn still_present(&self) -> bool {
            std::fs::metadata(&self.path).is_ok_and(|m| (m.rdev(), m.ino()) == self.dev_ino)
        }

        fn play(&mut self, strong: u16, weak: u16, duration_ms: u16) -> bool {
            let mut effect: libc::ff_effect = unsafe { std::mem::zeroed() };
            effect.type_ = FF_RUMBLE as u16;
            effect.id = self.effect_id.unwrap_or(-1);
            effect.replay.length = duration_ms;
            unsafe {
                std::ptr::write(
                    effect.u.as_mut_ptr().cast::<libc::ff_rumble_effect>(),
                    libc::ff_rumble_effect { strong_magnitude: strong, weak_magnitude: weak },
                );
            }
            let mut rc = unsafe { libc::ioctl(self.fd.as_raw_fd(), eviocsff() as _, &mut effect) };
            if rc < 0 && self.effect_id.is_some() {
                if !not_enodev(rc as isize) {
                    return false;
                }
                self.stop();
                effect.id = -1;
                rc = unsafe { libc::ioctl(self.fd.as_raw_fd(), eviocsff() as _, &mut effect) };
            }
            if rc < 0 {
                return not_enodev(rc as isize);
            }
            self.effect_id = Some(effect.id);

            let mut play: libc::input_event = unsafe { std::mem::zeroed() };
            play.type_ = EV_FF;
            play.code = effect.id as u16;
            play.value = 1;
            let n = unsafe { libc::write(self.fd.as_raw_fd(), (&raw const play).cast(), std::mem::size_of_val(&play)) };
            not_enodev(n)
        }

        fn stop(&mut self) {
            if let Some(id) = self.effect_id.take() {
                let mut stop: libc::input_event = unsafe { std::mem::zeroed() };
                stop.type_ = EV_FF;
                stop.code = id as u16;
                stop.value = 0;
                unsafe {
                    libc::write(self.fd.as_raw_fd(), (&raw const stop).cast(), std::mem::size_of_val(&stop));
                    libc::ioctl(self.fd.as_raw_fd(), eviocrmff() as _, id as libc::c_ulong);
                }
            }
        }
    }

    impl Drop for RumbleDevice {
        fn drop(&mut self) {
            self.stop();
        }
    }

    #[derive(Default)]
    struct RumbleBank {
        devices: Vec<RumbleDevice>,
        dir_mtime: Option<SystemTime>,
        scanned_time: Option<f64>,
        scanned_instant: Option<Instant>,
    }

    impl RumbleBank {
        fn has_vpad(&self) -> bool {
            self.devices.iter().any(|d| d.vpad)
        }

        fn maybe_scan(&mut self, dir: &Path) {
            let mtime = std::fs::metadata(dir).and_then(|m| m.modified()).ok();
            if mtime.is_some() && self.dir_mtime == mtime {
                return;
            }
            self.dir_mtime = mtime;
            self.scan(dir);
        }

        fn scan(&mut self, dir_path: &Path) {
            self.devices.retain(|d| d.still_present());
            for path in sorted_event_paths(dir_path) {
                if !self.devices.iter().any(|d| d.path == path) {
                    if let Some(dev) = RumbleDevice::open(&path) {
                        self.devices.push(dev);
                    }
                }
            }
        }
    }

    /// Combined Linux evdev rumble and sysfs gamepad LED feedback controller.
    pub(crate) struct Feedback {
        rumble: RumbleBank,
        leds: LedBank,
    }

    impl Feedback {
        pub(crate) fn new() -> Self {
            let mut rumble = RumbleBank::default();
            rumble.maybe_scan(Path::new("/dev/input"));
            rumble.scanned_instant = Some(Instant::now());
            let leds = LedBank::from_sysfs(Path::new("/sys/class/leds"));
            Self { rumble, leds }
        }

        pub(crate) fn poll(&mut self, time: f64) {
            if self.rumble.scanned_time.is_none_or(|t| time - t > 2.0) {
                self.rumble.scanned_time = Some(time);
                self.rumble.scanned_instant = Some(Instant::now());
                self.rumble.maybe_scan(Path::new("/dev/input"));
            }
        }

        pub(crate) fn capabilities(&self) -> Capabilities {
            let vpad_only = self.rumble.has_vpad();
            let rumble_devices = self.rumble.devices.iter().filter(|d| !vpad_only || d.vpad).count();
            Capabilities { rumble: rumble_devices > 0, rumble_devices, leds: self.leds.zones() }
        }

        pub(crate) fn rumble(&mut self, strong: f32, weak: f32, duration_ms: u32) {
            if self.rumble.scanned_instant.is_none_or(|t| t.elapsed() >= Duration::from_secs(2)) {
                self.rumble.scanned_instant = Some(Instant::now());
                self.rumble.maybe_scan(Path::new("/dev/input"));
            }
            let s = clamp_unit(strong);
            let w = clamp_unit(weak);
            if duration_ms == 0 || (s <= 0.0 && w <= 0.0) {
                self.stop_rumble();
                return;
            }
            let strong_mag = (s * 65535.0).round() as u16;
            let weak_mag = (w * 65535.0).round() as u16;
            let len = duration_ms.min(u16::MAX as u32) as u16;
            let vpad_only = self.rumble.has_vpad();
            let before = self.rumble.devices.len();
            self.rumble.devices.retain_mut(|d| {
                if vpad_only && !d.vpad {
                    d.stop();
                    return d.still_present();
                }
                d.play(strong_mag, weak_mag, len)
            });
            if self.rumble.devices.len() < before {
                self.rumble.dir_mtime = None;
            }
        }

        pub(crate) fn stop_rumble(&mut self) {
            for dev in &mut self.rumble.devices {
                dev.stop();
            }
        }

        pub(crate) fn set_led(&mut self, r: u8, g: u8, b: u8) {
            self.leds.set_all(r, g, b);
        }

        pub(crate) fn set_led_zone(&mut self, zone: usize, r: u8, g: u8, b: u8) {
            self.leds.set_zone(zone, r, g, b);
        }

        pub(crate) fn clear_leds(&mut self) {
            self.leds.clear();
        }
    }
}

#[cfg(all(target_os = "linux", feature = "evdev"))]
pub(crate) use linux::Feedback;

#[cfg(test)]
mod tests {
    use super::leds::{is_gamepad_led_name, scale_channel, LedBank};
    use super::*;
    use std::path::PathBuf;

    struct TempDir {
        root: PathBuf,
        entries: Vec<(String, PathBuf)>,
    }

    impl TempDir {
        fn new(suffix: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("gizlet-feedback-{suffix}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self { root: dir, entries: Vec::new() }
        }

        fn add_led(&mut self, name: &str, max_brightness: u32, initial: &str, writable: bool) -> PathBuf {
            // Windows forbids ':' in directory names; store under an underscore-safe folder while keeping the logical LED name.
            let dir_name = name.replace(':', "_");
            let led_dir = self.root.join(dir_name);
            std::fs::create_dir_all(&led_dir).unwrap();
            std::fs::write(led_dir.join("max_brightness"), format!("{max_brightness}\n")).unwrap();
            let brightness = led_dir.join("brightness");
            std::fs::write(&brightness, initial).unwrap();
            if !writable {
                let mut perms = std::fs::metadata(&brightness).unwrap().permissions();
                perms.set_readonly(true);
                std::fs::set_permissions(&brightness, perms).unwrap();
            }
            self.entries.push((name.to_string(), led_dir.clone()));
            led_dir
        }

        fn add_multicolor_led(&mut self, name: &str, max_brightness: u32, index: &str, writable: bool) -> PathBuf {
            let led_dir = self.add_led(name, max_brightness, "0", writable);
            std::fs::write(led_dir.join("multi_index"), format!("{index}\n")).unwrap();
            let multi = led_dir.join("multi_intensity");
            std::fs::write(&multi, "0 0 0").unwrap();
            if !writable {
                let mut perms = std::fs::metadata(&multi).unwrap().permissions();
                perms.set_readonly(true);
                std::fs::set_permissions(&multi, perms).unwrap();
            }
            led_dir
        }

        fn bank(&self) -> LedBank {
            LedBank::from_entries(self.entries.clone())
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            if let Ok(entries) = std::fs::read_dir(&self.root) {
                for entry in entries.flatten() {
                    for file in ["brightness", "multi_intensity"] {
                        let p = entry.path().join(file);
                        if let Ok(meta) = std::fs::metadata(&p) {
                            let mut perms = meta.permissions();
                            if perms.readonly() {
                                #[allow(clippy::permissions_set_readonly_false)]
                                perms.set_readonly(false);
                                let _ = std::fs::set_permissions(&p, perms);
                            }
                        }
                    }
                }
            }
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn filters_system_leds_and_keeps_gamepad_leds() {
        assert!(!is_gamepad_led_name("blue:status"));
        assert!(!is_gamepad_led_name("red:charging"));
        assert!(!is_gamepad_led_name("green:heartbeat"));
        assert!(!is_gamepad_led_name("mmc0::"));
        assert!(!is_gamepad_led_name("phy0-led"));
        assert!(!is_gamepad_led_name("wlan0"));
        assert!(!is_gamepad_led_name("lcd-backlight"));
        assert!(!is_gamepad_led_name("input0::capslock"));
        assert!(!is_gamepad_led_name("rgb:red"));
        assert!(!is_gamepad_led_name("rgb:lcd"));

        assert!(is_gamepad_led_name("red:gamepad"));
        assert!(is_gamepad_led_name("green:gamepad"));
        assert!(is_gamepad_led_name("blue:gamepad"));
        assert!(is_gamepad_led_name("rgb:l"));
        assert!(is_gamepad_led_name("rgb:r"));
        assert!(is_gamepad_led_name("rgb:c"));
        assert!(is_gamepad_led_name("rgb:l_red"));
        assert!(is_gamepad_led_name("rgb:left"));
        assert!(is_gamepad_led_name("rgb:right"));
        assert!(is_gamepad_led_name("left:joystick"));
        assert!(is_gamepad_led_name("gamepad_led"));
    }

    #[test]
    fn merges_max2_rgb_gamepad_leds_scales_and_cleans_up_on_drop() {
        let mut tmp = TempDir::new("max2");
        let status = tmp.add_led("blue:status", 1, "1", true);
        let charging = tmp.add_led("red:charging", 1, "1", true);
        let red = tmp.add_led("red:gamepad", 1, "0", true);
        let green = tmp.add_led("green:gamepad", 1, "0", true);
        let blue = tmp.add_led("blue:gamepad", 1, "0", true);

        {
            let mut bank = tmp.bank();
            assert_eq!(
                bank.zones(),
                vec![LedZone { position: LedPosition::All, rgb: true, max_levels: 1, writable: true }]
            );

            bank.set_all(255, 128, 127);
            assert_eq!(std::fs::read_to_string(red.join("brightness")).unwrap(), "1");
            assert_eq!(std::fs::read_to_string(green.join("brightness")).unwrap(), "1");
            assert_eq!(std::fs::read_to_string(blue.join("brightness")).unwrap(), "0");
            assert_eq!(std::fs::read_to_string(status.join("brightness")).unwrap(), "1");
            assert_eq!(std::fs::read_to_string(charging.join("brightness")).unwrap(), "1");
        }

        // Drop zeros touched gamepad channels and leaves system LEDs untouched.
        assert_eq!(std::fs::read_to_string(red.join("brightness")).unwrap(), "0");
        assert_eq!(std::fs::read_to_string(green.join("brightness")).unwrap(), "0");
        assert_eq!(std::fs::read_to_string(blue.join("brightness")).unwrap(), "0");
        assert_eq!(std::fs::read_to_string(status.join("brightness")).unwrap(), "1");
        assert_eq!(std::fs::read_to_string(charging.join("brightness")).unwrap(), "1");
    }

    #[test]
    fn untouched_and_non_writable_leds_are_preserved_on_drop() {
        let mut tmp = TempDir::new("untouched");
        let left = tmp.add_led("left:gamepad", 255, "99", true);
        let right = tmp.add_led("right:gamepad", 255, "77", true);
        let ro = tmp.add_led("center:gamepad", 255, "55", false);

        {
            let mut bank = tmp.bank();
            let zones = bank.zones();
            assert_eq!(zones.len(), 3);
            assert_eq!(zones[0], LedZone { position: LedPosition::Left, rgb: false, max_levels: 255, writable: true });
            assert_eq!(zones[1], LedZone { position: LedPosition::Right, rgb: false, max_levels: 255, writable: true });
            assert_eq!(
                zones[2],
                LedZone { position: LedPosition::Center, rgb: false, max_levels: 255, writable: false }
            );

            // Touch only zone 0 (Left) and attempt zone 2 (Center, read-only).
            bank.set_zone(0, 128, 0, 0);
            bank.set_zone(2, 255, 255, 255);
            bank.set_zone(99, 255, 255, 255); // out-of-range safe no-op
            assert_eq!(std::fs::read_to_string(left.join("brightness")).unwrap(), "128");
            assert_eq!(std::fs::read_to_string(right.join("brightness")).unwrap(), "77");
            assert_eq!(std::fs::read_to_string(ro.join("brightness")).unwrap(), "55");
        }

        // Only zone 0 was touched, so only zone 0 resets to 0 on Drop.
        assert_eq!(std::fs::read_to_string(left.join("brightness")).unwrap(), "0");
        assert_eq!(std::fs::read_to_string(right.join("brightness")).unwrap(), "77");
        assert_eq!(std::fs::read_to_string(ro.join("brightness")).unwrap(), "55");
    }

    #[test]
    fn multicolor_and_pwm_zones_group_by_position_and_clear() {
        let mut tmp = TempDir::new("multicolor");
        let left = tmp.add_multicolor_led("rgb:l", 255, "red green blue", true);
        let right_r = tmp.add_led("rgb:r_red", 255, "0", true);
        let right_g = tmp.add_led("rgb:r_green", 255, "0", true);
        let right_b = tmp.add_led("rgb:r_blue", 255, "0", true);
        let center = tmp.add_multicolor_led("rgb:c", 255, "blue green red", true);

        let mut bank = tmp.bank();
        assert_eq!(
            bank.zones(),
            vec![
                LedZone { position: LedPosition::Left, rgb: true, max_levels: 255, writable: true },
                LedZone { position: LedPosition::Right, rgb: true, max_levels: 255, writable: true },
                LedZone { position: LedPosition::Center, rgb: true, max_levels: 255, writable: true },
            ]
        );

        bank.set_zone(0, 10, 20, 30);
        assert_eq!(std::fs::read_to_string(left.join("multi_intensity")).unwrap(), "10 20 30");
        assert_eq!(std::fs::read_to_string(left.join("brightness")).unwrap(), "255");

        bank.set_zone(1, 200, 100, 50);
        assert_eq!(std::fs::read_to_string(right_r.join("brightness")).unwrap(), "200");
        assert_eq!(std::fs::read_to_string(right_g.join("brightness")).unwrap(), "100");
        assert_eq!(std::fs::read_to_string(right_b.join("brightness")).unwrap(), "50");

        bank.set_zone(2, 1, 2, 3);
        assert_eq!(std::fs::read_to_string(center.join("multi_intensity")).unwrap(), "3 2 1");

        bank.clear();
        assert_eq!(std::fs::read_to_string(left.join("brightness")).unwrap(), "0");
        assert_eq!(std::fs::read_to_string(left.join("multi_intensity")).unwrap(), "0 0 0");
        assert_eq!(std::fs::read_to_string(right_r.join("brightness")).unwrap(), "0");
        assert_eq!(std::fs::read_to_string(center.join("brightness")).unwrap(), "0");
    }

    #[cfg(unix)]
    #[test]
    fn from_sysfs_reads_real_colon_led_directories() {
        let dir = std::env::temp_dir().join(format!("gizlet-feedback-sysfs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let red = dir.join("red:gamepad");
        std::fs::create_dir_all(&red).unwrap();
        std::fs::write(red.join("max_brightness"), "1\n").unwrap();
        std::fs::write(red.join("brightness"), "0\n").unwrap();

        let mut bank = LedBank::from_sysfs(&dir);
        assert_eq!(
            bank.zones(),
            vec![LedZone { position: LedPosition::All, rgb: false, max_levels: 1, writable: true }]
        );
        bank.set_all(255, 0, 0);
        assert_eq!(std::fs::read_to_string(red.join("brightness")).unwrap(), "1");
        drop(bank);
        assert_eq!(std::fs::read_to_string(red.join("brightness")).unwrap(), "0");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rgb_scaling_matches_binary_and_pwm_ranges() {
        assert_eq!(scale_channel(0, 1), 0);
        assert_eq!(scale_channel(127, 1), 0);
        assert_eq!(scale_channel(128, 1), 1);
        assert_eq!(scale_channel(255, 1), 1);

        assert_eq!(scale_channel(0, 255), 0);
        assert_eq!(scale_channel(128, 255), 128);
        assert_eq!(scale_channel(255, 255), 255);

        assert_eq!(scale_channel(0, 100), 0);
        assert_eq!(scale_channel(128, 100), 50);
        assert_eq!(scale_channel(255, 100), 100);

        assert_eq!(clamp_unit(f32::NAN), 0.0);
        assert_eq!(clamp_unit(f32::INFINITY), 0.0);
        assert_eq!(clamp_unit(-0.5), 0.0);
        assert_eq!(clamp_unit(0.4), 0.4);
        assert_eq!(clamp_unit(2.0), 1.0);
    }
}
