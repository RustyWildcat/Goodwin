use std::time::{Duration, Instant};

use esp_idf_svc::hal::{
    gpio::AnyIOPin,
    rmt::{PinState, Symbol, TxChannelDriver, config::TxChannelConfig, encoder::CopyEncoder},
    units::Hertz,
};
use esp_idf_svc::sys::EspError;

use crate::{model::voice_light::VoiceLight, panel_core::Stage};

#[derive(Default)]
pub(super) struct Indicator<'d> {
    pixel: Option<Pixel<'d>>,
    shown: Option<[u8; 3]>,
    wake: Option<Instant>,
}

impl<'d> Indicator<'d> {
    pub(super) fn attach(&mut self, pin: AnyIOPin<'d>) {
        if cfg!(feature = "esp-emulator") {
            return;
        }
        self.pixel = Pixel::new(pin)
            .map_err(|error| log::warn!("Initialize RGB indicator: {error}"))
            .ok();
        self.update(None, None);
        if self.pixel.is_some() {
            log::info!("RGB indicator ready");
        }
    }

    #[cfg(feature = "wake-tflite")]
    pub(super) fn wake_detected(&mut self) {
        self.wake = Some(Instant::now());
        self.update(None, None);
    }

    pub(super) fn update(&mut self, stage: Option<Stage>, failed: Option<Instant>) {
        let rgb = VoiceLight::resolve(stage, self.wake, failed, Instant::now()).rgb();
        if self.shown != Some(rgb)
            && let Some(pixel) = &mut self.pixel
        {
            match pixel.write(rgb) {
                Ok(()) => self.shown = Some(rgb),
                Err(error) => {
                    log::warn!("Disable RGB indicator after write failure: {error}");
                    self.pixel = None;
                }
            }
        }
    }
}

struct Pixel<'d> {
    channel: TxChannelDriver<'d>,
    encoder: CopyEncoder,
    zero: Symbol,
    one: Symbol,
    latch: Symbol,
}

impl<'d> Pixel<'d> {
    fn new(pin: AnyIOPin<'d>) -> Result<Self, EspError> {
        use PinState::{High, Low};
        let resolution = Hertz(10_000_000);
        let symbol = |a, ns_a, b, ns_b| {
            Symbol::new_with(
                resolution,
                a,
                Duration::from_nanos(ns_a),
                b,
                Duration::from_nanos(ns_b),
            )
        };
        Ok(Self {
            channel: TxChannelDriver::new(
                pin,
                &TxChannelConfig {
                    resolution,
                    transaction_queue_depth: 1,
                    ..Default::default()
                },
            )?,
            encoder: CopyEncoder::new()?,
            zero: symbol(High, 400, Low, 800)?,
            one: symbol(High, 800, Low, 400)?,
            latch: symbol(Low, 150_000, Low, 150_000)?,
        })
    }

    fn write(&mut self, [r, g, b]: [u8; 3]) -> Result<(), EspError> {
        let mut frame = [self.latch; 25];
        for (byte, symbols) in [g, r, b].into_iter().zip(frame.chunks_exact_mut(8)) {
            for (bit, symbol) in symbols.iter_mut().enumerate() {
                *symbol = if byte & (0x80 >> bit) == 0 {
                    self.zero
                } else {
                    self.one
                };
            }
        }
        self.channel
            .send_and_wait(&mut self.encoder, &frame, &Default::default())
    }
}
