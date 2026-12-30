//! Out-of-process virtual gamepad channel (`GIZLET_VIRTUAL_INPUT`).
//!
//! When `GIZLET_VIRTUAL_INPUT` points to a 136-byte `GZVI` v1 seqlock state
//! file, [`VirtualInput`] supplies logical Gizlet buttons, sticks, triggers
//! and sub-frame press pulses directly, bypassing `InputConfig`,
//! `GIZLET_SWAP_AB` and stick dead zones. Physical keyboards and controllers
//! are suppressed while the channel is active.
//!
//! Wire layout (136 bytes, little-endian):
//! - `0..4`:   `magic` (`b"GZVI"`)
//! - `4..8`:   `version` (`1u32`)
//! - `8..16`:  `seq_head` (`u64`; odd while writing, even when committed)
//! - `16..20`: `buttons` (`u32`, bit `n` for [`crate::Button::ALL`]`[n]`)
//! - `20..24`: `presses` (`u32`, one-shot pulse edge mask for `seq`)
//! - `24..40`: `sticks` (`[f32; 4]`: `lx, ly, rx, ry` in `-1..=1`)
//! - `40..48`: `triggers` (`[f32; 2]`: `l2, r2` in `0..=1`)
//! - `48..52`: `ttl_ms` (`u32`; `0` = hold until updated, `>0` = auto-zero after `ttl_ms`)
//! - `52..56`: `flags` (`u32`, reserved `0`)
//! - `56..64`: `updated_unix_ms` (`u64`, wall-clock epoch ms for stale-at-open checks)
//! - `64..128`: `press_counts` (`[u32; 16]`, monotonic per-button press counters)
//! - `128..136`: `seq_tail` (`u64`; must match `seq_head` and be even)

use crate::feedback::clamp_unit;
use crate::input::{Extras, Frame};
use crate::{Button, Mapped, BUTTONS};
use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Environment variable naming the `GZVI` v1 virtual gamepad state file.
pub const VIRTUAL_INPUT_ENV: &str = "GIZLET_VIRTUAL_INPUT";

/// Controller name populated in [`Frame::controllers`] while virtual input is active.
pub const VIRTUAL_CONTROLLER_NAME: &str = "Gizlet Virtual Gamepad";

/// Four-byte file magic (`"GZVI"`).
pub const MAGIC: [u8; 4] = *b"GZVI";

/// Wire protocol version.
pub const VERSION: u32 = 1;

/// Exact byte length of one serialized `GZVI` v1 record.
pub const RECORD_SIZE: usize = 136;

const BUTTON_MASK: u32 = (1u32 << BUTTONS) - 1;
const MAX_READ_RETRIES: usize = 4;

fn clamp_axis(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

fn now_unix_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis().min(u64::MAX as u128) as u64)
}

#[cfg(unix)]
fn read_exact_at(file: &File, mut buf: &mut [u8], mut offset: u64) -> io::Result<()> {
    use std::os::unix::fs::FileExt;
    while !buf.is_empty() {
        let n = file.read_at(buf, offset)?;
        if n == 0 {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
        }
        buf = &mut buf[n..];
        offset += n as u64;
    }
    Ok(())
}

#[cfg(windows)]
fn read_exact_at(file: &File, mut buf: &mut [u8], mut offset: u64) -> io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !buf.is_empty() {
        let n = file.seek_read(buf, offset)?;
        if n == 0 {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
        }
        buf = &mut buf[n..];
        offset += n as u64;
    }
    Ok(())
}

#[cfg(unix)]
fn write_all_at(file: &File, mut buf: &[u8], mut offset: u64) -> io::Result<()> {
    use std::os::unix::fs::FileExt;
    while !buf.is_empty() {
        let n = file.write_at(buf, offset)?;
        if n == 0 {
            return Err(io::Error::from(io::ErrorKind::WriteZero));
        }
        buf = &buf[n..];
        offset += n as u64;
    }
    Ok(())
}

#[cfg(windows)]
fn write_all_at(file: &File, mut buf: &[u8], mut offset: u64) -> io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !buf.is_empty() {
        let n = file.seek_write(buf, offset)?;
        if n == 0 {
            return Err(io::Error::from(io::ErrorKind::WriteZero));
        }
        buf = &buf[n..];
        offset += n as u64;
    }
    Ok(())
}

/// One decoded logical gamepad snapshot from a `GZVI` v1 state file.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VirtualPadState {
    pub seq: u64,
    pub buttons: u32,
    pub presses: u32,
    pub sticks: [(f32, f32); 2],
    pub triggers: [f32; 2],
    pub ttl_ms: u32,
    pub flags: u32,
    pub updated_unix_ms: u64,
    pub press_counts: [u32; BUTTONS],
}

impl VirtualPadState {
    /// Serializes this snapshot into a 136-byte `GZVI` v1 record.
    pub fn encode(&self) -> [u8; RECORD_SIZE] {
        let mut buf = [0u8; RECORD_SIZE];
        buf[0..4].copy_from_slice(&MAGIC);
        buf[4..8].copy_from_slice(&VERSION.to_le_bytes());
        buf[8..16].copy_from_slice(&self.seq.to_le_bytes());
        buf[16..20].copy_from_slice(&(self.buttons & BUTTON_MASK).to_le_bytes());
        buf[20..24].copy_from_slice(&(self.presses & BUTTON_MASK).to_le_bytes());
        let sticks = [
            clamp_axis(self.sticks[0].0),
            clamp_axis(self.sticks[0].1),
            clamp_axis(self.sticks[1].0),
            clamp_axis(self.sticks[1].1),
        ];
        for (i, v) in sticks.into_iter().enumerate() {
            let off = 24 + i * 4;
            buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
        }
        for (i, v) in [clamp_unit(self.triggers[0]), clamp_unit(self.triggers[1])].into_iter().enumerate() {
            let off = 40 + i * 4;
            buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
        }
        buf[48..52].copy_from_slice(&self.ttl_ms.to_le_bytes());
        buf[52..56].copy_from_slice(&self.flags.to_le_bytes());
        buf[56..64].copy_from_slice(&self.updated_unix_ms.to_le_bytes());
        for (i, count) in self.press_counts.into_iter().enumerate() {
            let off = 64 + i * 4;
            buf[off..off + 4].copy_from_slice(&count.to_le_bytes());
        }
        buf[128..136].copy_from_slice(&self.seq.to_le_bytes());
        buf
    }

    /// Decodes a 136-byte `GZVI` v1 record, returning `None` if magic, version,
    /// or seqlock parity/consistency checks fail.
    pub fn decode(buf: &[u8; RECORD_SIZE]) -> Option<VirtualPadState> {
        if buf[0..4] != MAGIC {
            return None;
        }
        let version = u32::from_le_bytes(buf[4..8].try_into().ok()?);
        if version != VERSION {
            return None;
        }
        let seq_head = u64::from_le_bytes(buf[8..16].try_into().ok()?);
        let seq_tail = u64::from_le_bytes(buf[128..136].try_into().ok()?);
        if seq_head != seq_tail || (seq_head & 1) != 0 {
            return None;
        }
        let read_u32 = |off: usize| u32::from_le_bytes(buf[off..off + 4].try_into().unwrap());
        let read_f32 = |off: usize| f32::from_le_bytes(buf[off..off + 4].try_into().unwrap());
        let sticks = [
            (clamp_axis(read_f32(24)), clamp_axis(read_f32(28))),
            (clamp_axis(read_f32(32)), clamp_axis(read_f32(36))),
        ];
        let triggers = [clamp_unit(read_f32(40)), clamp_unit(read_f32(44))];
        let press_counts = std::array::from_fn(|i| read_u32(64 + i * 4));
        Some(VirtualPadState {
            seq: seq_head,
            buttons: read_u32(16) & BUTTON_MASK,
            presses: read_u32(20) & BUTTON_MASK,
            sticks,
            triggers,
            ttl_ms: read_u32(48),
            flags: read_u32(52),
            updated_unix_ms: u64::from_le_bytes(buf[56..64].try_into().unwrap()),
            press_counts,
        })
    }

    /// Converts this logical snapshot into a [`Mapped`] frame without applying
    /// user remappings, `GIZLET_SWAP_AB`, or dead zones.
    pub fn to_mapped(&self) -> Mapped {
        let mut buttons = std::array::from_fn::<bool, BUTTONS, _>(|i| (self.buttons >> i) & 1 == 1);
        let l2 = Button::L2 as usize;
        let r2 = Button::R2 as usize;
        let mut triggers = [clamp_unit(self.triggers[0]), clamp_unit(self.triggers[1])];
        if buttons[l2] && triggers[0] < 1.0 {
            triggers[0] = 1.0;
        } else if triggers[0] >= 0.5 {
            buttons[l2] = true;
        }
        if buttons[r2] && triggers[1] < 1.0 {
            triggers[1] = 1.0;
        } else if triggers[1] >= 0.5 {
            buttons[r2] = true;
        }
        let sticks = [
            (clamp_axis(self.sticks[0].0), clamp_axis(self.sticks[0].1)),
            (clamp_axis(self.sticks[1].0), clamp_axis(self.sticks[1].1)),
        ];
        Mapped { buttons, raw: sticks, sticks, triggers }
    }
}

/// Seqlock writer for a `GZVI` v1 virtual gamepad state file.
pub struct VirtualPadWriter {
    path: PathBuf,
    file: File,
    seq: u64,
    press_counts: [u32; BUTTONS],
    last_buttons: u32,
}

impl VirtualPadWriter {
    /// Creates and initializes a 136-byte idle `GZVI` v1 state file at `path`.
    pub fn create(path: impl AsRef<Path>) -> io::Result<VirtualPadWriter> {
        let path = path.as_ref().to_path_buf();
        let mut opts = OpenOptions::new();
        opts.read(true).write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let file = opts.open(&path)?;
        let initial = VirtualPadState { updated_unix_ms: now_unix_ms(), ..VirtualPadState::default() };
        write_all_at(&file, &initial.encode(), 0)?;
        Ok(VirtualPadWriter { path, file, seq: 0, press_counts: [0; BUTTONS], last_buttons: 0 })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Publishes a logical state update using the 3-step odd/even seqlock protocol.
    /// Newly pressed buttons in `buttons` and any bits set in `presses` increment
    /// the monotonic per-button `press_counts` automatically.
    pub fn publish(
        &mut self,
        buttons: u32,
        presses: u32,
        sticks: [(f32, f32); 2],
        triggers: [f32; 2],
        ttl_ms: u32,
    ) -> io::Result<u64> {
        let buttons = buttons & BUTTON_MASK;
        let pulses = (presses & BUTTON_MASK) | (buttons & !self.last_buttons);
        for (i, count) in self.press_counts.iter_mut().enumerate() {
            if (pulses >> i) & 1 == 1 {
                *count = count.wrapping_add(1);
            }
        }
        self.last_buttons = buttons;
        let state = VirtualPadState {
            seq: 0,
            buttons,
            presses: pulses,
            sticks,
            triggers,
            ttl_ms,
            flags: 0,
            updated_unix_ms: now_unix_ms(),
            press_counts: self.press_counts,
        };
        self.write_raw(state)
    }

    /// Writes a fully constructed [`VirtualPadState`], assigning the next even `seq`.
    pub fn write_raw(&mut self, mut state: VirtualPadState) -> io::Result<u64> {
        let writing_seq = self.seq.wrapping_add(1);
        let next_seq = self.seq.wrapping_add(2);
        let next_seq = if next_seq == 0 { 2 } else { next_seq };
        state.seq = next_seq;
        let encoded = state.encode();
        write_all_at(&self.file, &writing_seq.to_le_bytes(), 8)?;
        write_all_at(&self.file, &encoded[16..RECORD_SIZE], 16)?;
        write_all_at(&self.file, &next_seq.to_le_bytes(), 8)?;
        self.seq = next_seq;
        Ok(next_seq)
    }
}

/// Stateful reader for one `GZVI` v1 virtual gamepad file.
pub(crate) struct VirtualInput {
    path: PathBuf,
    file: Option<File>,
    last_state: Option<VirtualPadState>,
    last_seq_change: Option<Instant>,
    last_buttons: [bool; BUTTONS],
    last_press_counts: [u32; BUTTONS],
    initialized: bool,
}

impl VirtualInput {
    pub(crate) fn from_env() -> Option<VirtualInput> {
        let path = std::env::var_os(VIRTUAL_INPUT_ENV).filter(|p| !p.is_empty())?;
        Some(VirtualInput::new(PathBuf::from(path)))
    }

    pub(crate) fn new(path: PathBuf) -> VirtualInput {
        let file = File::open(&path).ok();
        VirtualInput {
            path,
            file,
            last_state: None,
            last_seq_change: None,
            last_buttons: [false; BUTTONS],
            last_press_counts: [0; BUTTONS],
            initialized: false,
        }
    }

    fn read_snapshot(&mut self) -> Option<VirtualPadState> {
        if self.file.is_none() {
            self.file = File::open(&self.path).ok();
        }
        let mut buf = [0u8; RECORD_SIZE];
        for _ in 0..MAX_READ_RETRIES {
            let file = self.file.as_ref()?;
            if read_exact_at(file, &mut buf, 0).is_err() {
                self.file = File::open(&self.path).ok();
                continue;
            }
            if let Some(state) = VirtualPadState::decode(&buf) {
                return Some(state);
            }
            std::thread::yield_now();
        }
        None
    }

    fn is_expired(&self, state: &VirtualPadState, now: Instant) -> bool {
        if state.seq == 0 {
            return true;
        }
        if state.ttl_ms == 0 {
            return false;
        }
        self.last_seq_change
            .is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_millis(state.ttl_ms as u64))
    }

    fn frame_from(mapped: Mapped, presses: [bool; BUTTONS]) -> Frame {
        Frame {
            mapped,
            keys: Mapped::default(),
            pads: mapped,
            presses,
            extras: Extras::default(),
            guide: false,
            keyboard_is_gamepad: false,
            controllers: vec![VIRTUAL_CONTROLLER_NAME.to_string()],
        }
    }

    pub(crate) fn read(&mut self) -> Frame {
        self.read_at(Instant::now(), now_unix_ms())
    }

    /// Peeks the latest committed seqlock sequence number (`seq`) from the
    /// virtual gamepad state file without consuming press edges.
    pub(crate) fn peek_seq(&mut self) -> Option<u64> {
        self.read_snapshot().map(|s| s.seq)
    }

    fn read_at(&mut self, now: Instant, wall_unix_ms: u64) -> Frame {
        let Some(state) = self.read_snapshot() else {
            if let Some(prev) = self.last_state {
                if !self.is_expired(&prev, now) {
                    return Self::frame_from(prev.to_mapped(), [false; BUTTONS]);
                }
            }
            self.last_buttons = [false; BUTTONS];
            return Self::frame_from(Mapped::default(), [false; BUTTONS]);
        };

        let seq_changed = self.last_state.is_none_or(|prev| prev.seq != state.seq);
        if !self.initialized {
            self.initialized = true;
            let stale_at_open = state.seq > 0
                && state.ttl_ms > 0
                && state.updated_unix_ms > 0
                && wall_unix_ms.saturating_sub(state.updated_unix_ms) >= state.ttl_ms as u64;
            if state.seq == 0 || stale_at_open {
                self.last_press_counts = state.press_counts;
                self.last_seq_change = None;
            } else {
                self.last_seq_change = Some(now);
            }
        } else if seq_changed {
            self.last_seq_change = if state.seq == 0 { None } else { Some(now) };
        }

        self.last_state = Some(state);

        if self.is_expired(&state, now) {
            self.last_buttons = [false; BUTTONS];
            self.last_press_counts = state.press_counts;
            return Self::frame_from(Mapped::default(), [false; BUTTONS]);
        }

        let mapped = state.to_mapped();
        let mut presses = [false; BUTTONS];
        for (i, slot) in presses.iter_mut().enumerate() {
            let count_delta = state.press_counts[i] != self.last_press_counts[i];
            let explicit_pulse = seq_changed && ((state.presses >> i) & 1 == 1);
            let rising_edge = mapped.buttons[i] && !self.last_buttons[i];
            *slot = count_delta || explicit_pulse || rising_edge;
        }
        self.last_buttons = mapped.buttons;
        self.last_press_counts = state.press_counts;
        Self::frame_from(mapped, presses)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn temp_path(name: &str) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("gizlet-vpad-{name}-{}-{id}.bin", std::process::id()))
    }

    #[test]
    fn encodes_and_decodes_exact_136_byte_record() {
        let mut state = VirtualPadState {
            seq: 42,
            buttons: Button::Up.bit() | Button::A.bit(),
            presses: Button::A.bit(),
            sticks: [(-0.75, 0.5), (0.25, -1.0)],
            triggers: [0.4, 0.9],
            ttl_ms: 500,
            flags: 0,
            updated_unix_ms: 1_700_000_000_123,
            press_counts: [0; BUTTONS],
        };
        state.press_counts[Button::A as usize] = 7;
        let bytes = state.encode();
        assert_eq!(bytes.len(), RECORD_SIZE);
        assert_eq!(&bytes[0..4], b"GZVI");
        assert_eq!(VirtualPadState::decode(&bytes), Some(state));

        let mut odd = bytes;
        odd[8..16].copy_from_slice(&41u64.to_le_bytes());
        assert_eq!(VirtualPadState::decode(&odd), None);

        let mut bad_tail = bytes;
        bad_tail[128..136].copy_from_slice(&40u64.to_le_bytes());
        assert_eq!(VirtualPadState::decode(&bad_tail), None);

        let mut bad_magic = bytes;
        bad_magic[0] = b'X';
        assert_eq!(VirtualPadState::decode(&bad_magic), None);
    }

    #[test]
    fn preserves_subframe_multi_taps_and_does_not_refire_while_held() {
        let path = temp_path("taps");
        let mut writer = VirtualPadWriter::create(&path).unwrap();
        let mut reader = VirtualInput::new(path.clone());

        let idle = reader.read();
        assert_eq!(idle.mapped.bits(), 0);
        assert_eq!(idle.controllers, [VIRTUAL_CONTROLLER_NAME]);
        assert!(!idle.keyboard_is_gamepad);

        // Two distinct taps arrive and release before a single read.
        writer.publish(Button::A.bit(), 0, [(0.0, 0.0); 2], [0.0; 2], 500).unwrap();
        writer.publish(0, 0, [(0.0, 0.0); 2], [0.0; 2], 500).unwrap();
        writer.publish(Button::B.bit(), 0, [(0.0, 0.0); 2], [0.0; 2], 500).unwrap();
        writer.publish(0, 0, [(0.0, 0.0); 2], [0.0; 2], 500).unwrap();

        let frame = reader.read();
        assert_eq!(frame.mapped.bits(), 0);
        assert!(frame.presses[Button::A as usize]);
        assert!(frame.presses[Button::B as usize]);
        assert!(frame.active(Button::A) && frame.active(Button::B));

        // Next read with no new write clears presses.
        let frame = reader.read();
        assert!(!frame.presses[Button::A as usize] && !frame.presses[Button::B as usize]);

        // Holding a button sets press once, then stays held without refiring press.
        writer.publish(Button::X.bit(), 0, [(0.3, -0.4), (0.0, 0.0)], [0.0, 0.8], 0).unwrap();
        let f1 = reader.read();
        assert!(f1.mapped.down(Button::X) && f1.presses[Button::X as usize]);
        assert!(f1.mapped.down(Button::R2) && (f1.mapped.triggers[1] - 0.8).abs() < 1e-5);
        assert_eq!(f1.pads, f1.mapped);
        assert_eq!(f1.keys.bits(), 0);

        let f2 = reader.read();
        assert!(f2.mapped.down(Button::X) && !f2.presses[Button::X as usize]);

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn expires_held_controls_after_ttl_ms() {
        let path = temp_path("ttl");
        let mut writer = VirtualPadWriter::create(&path).unwrap();
        let mut reader = VirtualInput::new(path.clone());
        let t0 = Instant::now();
        let wall = now_unix_ms();

        let _ = reader.read_at(t0, wall);
        writer.publish(Button::Right.bit(), 0, [(1.0, 0.0), (0.0, 0.0)], [0.0; 2], 100).unwrap();

        let active = reader.read_at(t0 + Duration::from_millis(10), wall + 10);
        assert!(active.mapped.down(Button::Right));
        assert_eq!(active.mapped.sticks[0], (1.0, 0.0));

        let still_active = reader.read_at(t0 + Duration::from_millis(90), wall + 90);
        assert!(still_active.mapped.down(Button::Right));

        let expired = reader.read_at(t0 + Duration::from_millis(120), wall + 120);
        assert_eq!(expired.mapped.bits(), 0);
        assert_eq!(expired.mapped.sticks[0], (0.0, 0.0));
        assert_eq!(expired.controllers, [VIRTUAL_CONTROLLER_NAME]);

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn sanitizes_non_finite_and_out_of_range_axes() {
        let state = VirtualPadState {
            seq: 2,
            buttons: Button::L2.bit(),
            presses: 0,
            sticks: [(f32::NAN, 2.5), (f32::NEG_INFINITY, -3.0)],
            triggers: [0.0, 1.5],
            ttl_ms: 0,
            flags: 0,
            updated_unix_ms: 0,
            press_counts: [0; BUTTONS],
        };
        let mapped = state.to_mapped();
        assert_eq!(mapped.sticks, [(0.0, 1.0), (0.0, -1.0)]);
        assert_eq!(mapped.raw, mapped.sticks);
        assert!(mapped.down(Button::L2) && mapped.triggers[0] == 1.0);
        assert!(mapped.down(Button::R2) && mapped.triggers[1] == 1.0);
    }
}
