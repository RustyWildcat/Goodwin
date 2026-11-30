use goodwin_error::{Result, ensure};

// Each 20 ms capture frame contains an even number of mono samples at 16 kHz.
pub(super) fn pcm24(input: &[u8], previous: &mut Option<i16>) -> Result<Vec<u8>> {
    let (pairs, remainder) = input.as_chunks::<4>();
    ensure!(
        !pairs.is_empty() && remainder.is_empty(),
        "Invalid capture frame"
    );
    let mut pcm = Vec::with_capacity(pairs.len() * 6);
    for &[lo_a, hi_a, lo_b, hi_b] in pairs {
        let first = i16::from_le_bytes([lo_a, hi_a]);
        let second = i16::from_le_bytes([lo_b, hi_b]);
        let prev = i32::from(previous.replace(second).unwrap_or(first));
        let a = i32::from(first);
        let b = i32::from(second);
        for value in [(prev + 2 * a) / 3, (2 * a + b) / 3, b] {
            pcm.extend((value as i16).to_le_bytes());
        }
    }
    Ok(pcm)
}

#[cfg(test)]
mod tests {
    use super::pcm24;

    #[test]
    fn microphone_resampling_continues_across_chunks_and_rejects_partial_pairs() {
        fn pcm(samples: &[i16]) -> Vec<u8> {
            samples.iter().flat_map(|s| s.to_le_bytes()).collect()
        }
        let mut previous = None;
        assert_eq!(
            pcm24(&pcm(&[300, 600]), &mut previous).unwrap(),
            pcm(&[300, 400, 600])
        );
        assert!(pcm24(&pcm(&[42]), &mut previous).is_err());
        assert_eq!(
            pcm24(&pcm(&[-300, -600]), &mut previous).unwrap(),
            pcm(&[0, -400, -600])
        );
    }
}
