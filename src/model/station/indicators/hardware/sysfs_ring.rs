use super::{RING_PIXELS, RingFrame, Segment, brightness, read_leds, set_brightness};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub(super) struct SysfsRing<'a> {
    channels: &'a [Segment; RING_PIXELS * 3],
    triggers: RingTriggers,
    before: RingFrame,
    last: RingFrame,
    previous_frame: Option<RingFrame>,
    next_readback: Instant,
}

impl<'a> SysfsRing<'a> {
    pub(super) fn open(channels: &'a [Segment]) -> Option<Self> {
        let channels: &[_; RING_PIXELS * 3] = channels.try_into().ok()?;
        let before = read_leds(channels)?;
        let triggers = RingTriggers::claim(channels)?;
        let last = read_leds(channels)?;
        Some(Self {
            channels,
            triggers,
            before,
            last,
            previous_frame: None,
            next_readback: Instant::now(),
        })
    }

    pub(super) fn show(&mut self, frame: &RingFrame) -> bool {
        let now = Instant::now();
        if self.previous_frame == Some(*frame) && now < self.next_readback {
            return true;
        }
        if !self.triggers.still_owned() || read_leds(self.channels) != Some(self.last) {
            return false;
        }
        self.previous_frame = Some(*frame);
        self.next_readback = now + Duration::from_millis(80);
        for ((channel, last), &level) in self.channels.iter().zip(&mut self.last).zip(frame) {
            let value = (u16::from(level) * u16::from(channel.max) / 255) as u8;
            if value != *last {
                if set_brightness(&channel.path, value).is_err() {
                    return false;
                }
                *last = value;
            }
        }
        true
    }
}

impl Drop for SysfsRing<'_> {
    fn drop(&mut self) {
        if self.triggers.still_owned() && read_leds(self.channels) == Some(self.last) {
            for ((channel, before), last) in self.channels.iter().zip(self.before).zip(self.last) {
                if before != last && brightness(&channel.path) == Some(last) {
                    let _ = set_brightness(&channel.path, before);
                }
            }
        }
    }
}

// Linux LED triggers keep driving brightness until the channel is switched to manual mode.
// Keep a guard while claiming the channels so a partial claim also gets rolled back.
struct RingTriggers {
    native: Vec<PathBuf>,
}

impl RingTriggers {
    fn claim(channels: &[Segment]) -> Option<Self> {
        let mut guard = Self { native: Vec::new() };
        for channel in channels {
            let path = channel.path.with_file_name("trigger");
            let trigger = fs::read_to_string(&path).ok()?;
            match active_trigger(&trigger)? {
                "none" => {}
                "ledfb-ring" => {
                    fs::write(&path, "none\n").ok()?;
                    guard.native.push(path);
                }
                _ => return None,
            }
        }
        Some(guard)
    }

    fn still_owned(&self) -> bool {
        self.native.iter().all(|path| manual(path))
    }
}

impl Drop for RingTriggers {
    fn drop(&mut self) {
        for path in &self.native {
            if manual(path) {
                let _ = fs::write(path, "ledfb-ring\n");
            }
        }
    }
}

fn manual(path: &Path) -> bool {
    fs::read_to_string(path).is_ok_and(|value| active_trigger(&value) == Some("none"))
}

fn active_trigger(value: &str) -> Option<&str> {
    // KUYASE also accepts a single active trigger name without the kernel's brackets.
    let value = value.trim();
    value
        .split_whitespace()
        .find_map(|s| s.strip_prefix('[')?.strip_suffix(']'))
        .or_else(|| (!value.contains(char::is_whitespace)).then_some(value))
}
