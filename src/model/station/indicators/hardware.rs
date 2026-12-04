use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use super::{Frame, RING_PIXELS, SEGMENTS};

mod sysfs_ring;
use sysfs_ring::SysfsRing;

type RingFrame = [u8; RING_PIXELS * 3];
const LOGO_PIXELS: usize = 6;
const CLOCK_READBACK: Duration = Duration::from_millis(80);
const CLOCK_SETTLE: Duration = Duration::from_millis(40);

pub(in crate::model) struct Hardware {
    ring: RingDevice,
    logo: Option<PathBuf>,
    segments: Vec<Segment>,
}

enum RingDevice {
    Framebuffer(PathBuf),
    Sysfs(Box<[Segment]>),
}

pub(in crate::model) struct ClockLayout {
    pub prefix: &'static str,
    pub first_digit: usize,
    pub letters: &'static [u8; 7],
    pub symbols: &'static [&'static str],
}

impl Hardware {
    pub(in crate::model) fn detect_framebuffer(
        leds: &Path,
        device: &str,
        name: &str,
        pixels: usize,
    ) -> Option<PathBuf> {
        let graphics = leds.parent()?.join("graphics").join(device);
        for (attr, expected) in [
            ("name", name.to_owned()),
            ("virtual_size", format!("{pixels},1")),
            ("bits_per_pixel", "24".to_owned()),
            ("stride", (pixels * 3).to_string()),
        ] {
            if fs::read_to_string(graphics.join(attr)).ok()?.trim() != expected {
                return None;
            }
        }
        Some(Path::new("/dev").join(device))
    }

    pub(in crate::model) fn framebuffer(
        framebuffer: PathBuf,
        logo: Option<PathBuf>,
        leds: &Path,
        clock: ClockLayout,
    ) -> Self {
        Self {
            ring: RingDevice::Framebuffer(framebuffer),
            logo,
            segments: clock_segments(leds, clock),
        }
    }

    pub(in crate::model) fn sysfs_ring(
        leds: &Path,
        prefix: &str,
        pixels: usize,
        clock: Option<ClockLayout>,
    ) -> Option<Self> {
        let first = if leds.join(format!("{prefix}:red:ring0/brightness")).exists() {
            0
        } else {
            1
        };
        let channels = (first..first + pixels)
            .flat_map(|pixel| {
                ["blue", "green", "red"].map(|color| format!("{prefix}:{color}:ring{pixel}"))
            })
            .map(|name| Segment::detect(leds.join(name)))
            .collect::<Option<Vec<_>>>()?
            .into_boxed_slice();
        Some(Self {
            ring: RingDevice::Sysfs(channels),
            logo: None,
            segments: clock
                .map(|layout| clock_segments(leds, layout))
                .unwrap_or_default(),
        })
    }

    pub(super) fn ring_indicators(&self) -> &'static [&'static str] {
        match (self.logo.is_some(), self.segments.is_empty()) {
            (true, false) => &["ring", "logo", "clock"],
            (true, true) => &["ring", "logo"],
            (false, false) => &["ring", "clock"],
            (false, true) => &["ring"],
        }
    }

    pub(super) fn begin(&self) -> Lights<'_> {
        Lights {
            ring: match &self.ring {
                RingDevice::Framebuffer(path) => {
                    Framebuffer::open(path).ok().map(RingOutput::Framebuffer)
                }
                RingDevice::Sysfs(channels) => SysfsRing::open(channels).map(RingOutput::Sysfs),
            },
            logo: self
                .logo
                .as_deref()
                .and_then(|path| Framebuffer::open(path).ok()),
            clock: Clock::open(&self.segments),
        }
    }
}

fn clock_segments(leds: &Path, layout: ClockLayout) -> Vec<Segment> {
    let ClockLayout {
        prefix,
        first_digit,
        letters,
        symbols,
    } = layout;
    (first_digit..first_digit + 4)
        .flat_map(|digit| {
            letters
                .iter()
                .map(move |&letter| format!("{}{digit}", char::from(letter)))
        })
        .chain(symbols.iter().map(|&name| name.to_owned()))
        .map(|name| Segment::detect(leds.join(format!("{prefix}{name}"))))
        .collect::<Option<Vec<_>>>()
        .unwrap_or_default()
}

pub(super) struct Lights<'a> {
    ring: Option<RingOutput<'a>>,
    logo: Option<Framebuffer<{ LOGO_PIXELS * 3 }>>,
    clock: Option<Clock<'a>>,
}

enum RingOutput<'a> {
    Framebuffer(Framebuffer<{ RING_PIXELS * 3 }>),
    Sysfs(SysfsRing<'a>),
}

impl RingOutput<'_> {
    fn show(&mut self, frame: &RingFrame) -> bool {
        match self {
            Self::Framebuffer(ring) => ring.show(frame),
            Self::Sysfs(ring) => ring.show(frame),
        }
    }
}

impl Lights<'_> {
    pub(super) fn show(&mut self, frame: &Frame) {
        if let Some(ring) = &mut self.ring
            && !ring.show(&frame.ring)
        {
            // Another service has taken over the Station's indicators.
            self.ring = None;
            self.clock = None;
        }
        if let Some(logo) = &mut self.logo {
            // Sample the ring animation around the smaller circular logo.
            let ring = frame.ring.as_chunks::<3>().0;
            let mut colors = [0; LOGO_PIXELS * 3];
            for (index, pixel) in colors.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                *pixel = ring[index * ring.len() / LOGO_PIXELS];
            }
            if !logo.show(&colors) {
                self.logo = None;
            }
        }
        if let Some(clock) = &mut self.clock
            && !clock.show(&frame.clock, Instant::now())
        {
            self.clock = None;
        }
    }
}

struct Framebuffer<const N: usize> {
    file: File,
    before: [u8; N],
    last: [u8; N],
}

impl<const N: usize> Framebuffer<N> {
    fn open(path: &Path) -> io::Result<Self> {
        let mut file = OpenOptions::new().read(true).write(true).open(path)?;
        let before = read_ring(&mut file)?;
        Ok(Self {
            file,
            before,
            last: before,
        })
    }

    fn show(&mut self, frame: &[u8; N]) -> bool {
        let Ok(current) = read_ring(&mut self.file) else {
            return false;
        };
        if current != self.last {
            // A firmware redraw can clear the ring even when its animation is idle.
            if current != [0; N] {
                return false;
            }
            self.before = current;
            self.last = current;
        }
        if self.last != *frame {
            if write_ring(&mut self.file, frame).is_err() {
                return false;
            }
            self.last = *frame;
        }
        true
    }
}

impl<const N: usize> Drop for Framebuffer<N> {
    fn drop(&mut self) {
        if self.last != self.before
            && read_ring(&mut self.file).is_ok_and(|current| current == self.last)
        {
            let _ = write_ring(&mut self.file, &self.before);
        }
    }
}

fn read_ring<const N: usize>(file: &mut File) -> io::Result<[u8; N]> {
    let mut frame = [0; N];
    file.seek(SeekFrom::Start(0))?;
    file.read_exact(&mut frame)?;
    Ok(frame)
}

fn write_ring(file: &mut File, frame: &[u8]) -> io::Result<()> {
    file.seek(SeekFrom::Start(0))?;
    file.write_all(frame)
}

struct Segment {
    path: PathBuf,
    max: u8,
}

impl Segment {
    fn detect(dir: PathBuf) -> Option<Self> {
        Some(Self {
            path: dir.join("brightness"),
            max: brightness(&dir.join("max_brightness"))?,
        })
    }
}

struct Clock<'a> {
    segments: &'a [Segment],
    native: [u8; SEGMENTS],
    last: [u8; SEGMENTS],
    intensity: u8,
    next_readback: Instant,
    redraw: Option<ClockRedraw>,
}

struct ClockRedraw {
    frame: [u8; SEGMENTS],
    since: Instant,
}

impl<'a> Clock<'a> {
    fn open(segments: &'a [Segment]) -> Option<Self> {
        if segments.is_empty() {
            return None;
        }
        let native = read_leds(segments)?;
        let brightest = native.iter().copied().max().unwrap_or_default();
        let intensity = if brightest == 0 {
            48
        } else {
            brightest.min(110)
        };
        Some(Self {
            segments,
            native,
            last: native,
            intensity,
            next_readback: Instant::now() + CLOCK_READBACK,
            redraw: None,
        })
    }

    fn show(&mut self, frame: &[u8; SEGMENTS], now: Instant) -> bool {
        if self.redraw.is_some() || now >= self.next_readback {
            self.next_readback = now + CLOCK_READBACK;
            let Some(current) = read_leds(self.segments) else {
                return false;
            };
            if current != self.last {
                // Firmware redraws the clock segment by segment. Leave it alone until the frame settles.
                if !self.redraw.as_ref().is_some_and(|redraw| {
                    redraw.frame == current && now.duration_since(redraw.since) >= CLOCK_SETTLE
                }) {
                    if self
                        .redraw
                        .as_ref()
                        .is_none_or(|redraw| redraw.frame != current)
                    {
                        self.redraw = Some(ClockRedraw {
                            frame: current,
                            since: now,
                        });
                    }
                    return true;
                }
                self.native = current;
                self.last = current;
            }
            self.redraw = None;
        }

        let mut desired = [0; SEGMENTS];
        for ((value, &level), segment) in desired.iter_mut().zip(frame).zip(self.segments) {
            let limit = self.intensity.min(segment.max);
            *value = (u16::from(level) * u16::from(limit) / 255) as u8;
        }
        for (segment, (&last, &value)) in self.segments.iter().zip(self.last.iter().zip(&desired)) {
            if last != value && brightness(&segment.path) != Some(last) {
                self.next_readback = now;
                return true;
            }
        }
        for (segment, (last, value)) in self.segments.iter().zip(self.last.iter_mut().zip(desired))
        {
            if *last != value && set_brightness(&segment.path, value).is_err() {
                return false;
            }
            *last = value;
        }
        true
    }
}

impl Drop for Clock<'_> {
    fn drop(&mut self) {
        // A newer firmware frame wins if it arrived just before the turn ended.
        if read_leds(self.segments) != Some(self.last) {
            return;
        }
        for ((segment, &native), &last) in self.segments.iter().zip(&self.native).zip(&self.last) {
            if native != last && brightness(&segment.path) == Some(last) {
                let _ = set_brightness(&segment.path, native);
            }
        }
    }
}

fn read_leds<const N: usize>(segments: &[Segment]) -> Option<[u8; N]> {
    let mut frame = [0; N];
    for (value, segment) in frame.get_mut(..segments.len())?.iter_mut().zip(segments) {
        *value = brightness(&segment.path)?;
    }
    Some(frame)
}

fn brightness(path: &Path) -> Option<u8> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

fn set_brightness(path: &Path, value: u8) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).truncate(true).open(path)?;
    file.write_all(format!("{value}\n").as_bytes())
}

#[cfg(test)]
mod tests;
