use std::io;

pub use goodwin_plugin::audio::PcmAudio;

pub(crate) struct PcmLayout {
    pub sample_rate: u32,
    pub channels: u16,
    pub data: std::ops::Range<usize>,
}

/// Locate interleaved PCM16 samples, skipping metadata chunks and their RIFF padding.
pub(crate) fn pcm16_layout(wave: &[u8]) -> Option<PcmLayout> {
    if wave.get(..4)? != b"RIFF" || wave.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut offset = 12;
    let mut format = None;
    let mut pcm = None;
    loop {
        let (header, body) = wave.get(offset..)?.split_at_checked(8)?;
        let len = u32::from_le_bytes(header[4..].try_into().ok()?) as usize;
        let chunk = body.get(..len)?;
        offset += 8;
        match &header[..4] {
            b"fmt " => {
                let encoding = u16::from_le_bytes(chunk.get(..2)?.try_into().ok()?);
                let channels = u16::from_le_bytes(chunk.get(2..4)?.try_into().ok()?);
                let rate = u32::from_le_bytes(chunk.get(4..8)?.try_into().ok()?);
                let bits = u16::from_le_bytes(chunk.get(14..16)?.try_into().ok()?);
                if encoding != 1
                    || bits != 16
                    || !(1..=2).contains(&channels)
                    || !(8_000..=96_000).contains(&rate)
                {
                    return None;
                }
                format = Some((rate, channels));
            }
            b"data" => pcm = Some(offset..offset + len),
            _ => {}
        }
        if let (Some((sample_rate, channels)), Some(data)) = (format, &pcm) {
            return data
                .len()
                .is_multiple_of(usize::from(channels) * 2)
                .then(|| PcmLayout {
                    sample_rate,
                    channels,
                    data: data.clone(),
                });
        }
        offset = (offset + len).checked_add(len % 2)?;
    }
}

pub fn check_recording(data: &[u8]) -> io::Result<()> {
    if data.len() <= 44 || !data.starts_with(b"RIFF") || &data[8..12] != b"WAVE" {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "The input must be a WAV recording containing audio",
        ));
    }
    Ok(())
}
