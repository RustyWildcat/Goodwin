//! A voice-v1 turn has one microphone stream and one reply stream. Direction
//! identifies the stream, and the authenticated socket identifies the session.
use goodwin_error::{Result, ensure};

pub const FEATURE: &str = "voice-pcm-v1";
pub const CHUNK_BYTES: usize = 4096;
pub const REPLY_HZ: u32 = 24_000;

pub fn packet(turn: u64, sequence: u32, pcm: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(12 + pcm.len());
    bytes.extend(turn.to_be_bytes());
    bytes.extend(sequence.to_be_bytes());
    bytes.extend(pcm);
    bytes
}

pub fn unpack(bytes: &[u8]) -> Result<(u64, u32, &[u8])> {
    ensure!(
        (14..=12 + CHUNK_BYTES).contains(&bytes.len()) && bytes.len().is_multiple_of(2),
        "Invalid PCM frame length"
    );
    let (turn, rest) = bytes.split_first_chunk::<8>().expect("checked header");
    let (sequence, pcm) = rest.split_first_chunk::<4>().expect("checked header");
    Ok((
        u64::from_be_bytes(*turn),
        u32::from_be_bytes(*sequence),
        pcm,
    ))
}
