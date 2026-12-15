//! [design] Linux only. Keep the ordinary rodio open on the same device as
//! the final attempt, even if probing formats or opening the preference fails.

use super::RATE;
use rodio::cpal::{SampleFormat, SupportedStreamConfig, SupportedStreamConfigRange};

const BASELINE: u32 = 2048;

pub(super) fn period(setting: Option<&str>) -> u32 {
    match setting.map(str::trim) {
        Some("512") => 512,
        Some("1024") => 1024,
        _ => BASELINE,
    }
}

pub(super) fn configs(
    supported: impl Iterator<Item = SupportedStreamConfigRange>,
    surround: bool,
    frames: u32,
) -> Vec<(SupportedStreamConfig, u32)> {
    let mut stereo = None;
    let mut six = None;
    for range in supported {
        let slot = match range.channels() {
            2 => &mut stereo,
            6 if surround => &mut six,
            _ => continue,
        };
        // Don't pick the first enumerated format (can be 8-bit on ALSA).
        let rank = match range.sample_format() {
            SampleFormat::F32 => 5,
            SampleFormat::F64 => 4,
            SampleFormat::I32 => 3,
            SampleFormat::I24 => 2,
            SampleFormat::I16 => 1,
            _ => continue,
        };
        if let Some(config) = range.try_with_sample_rate(RATE) {
            if slot.as_ref().is_none_or(|&(r, _)| rank > r) {
                *slot = Some((rank, config));
            }
        }
    }
    let mut attempts = Vec::new();
    for (_, config) in six.into_iter().chain(stereo) {
        if frames != BASELINE {
            attempts.push((config.clone(), frames));
        }
        attempts.push((config, BASELINE));
    }
    attempts
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::cpal::SupportedBufferSize;

    #[test]
    fn opt_ins_are_bounded_and_have_a_baseline_retry_before_device_default() {
        for value in [None, Some("0"), Some("256"), Some("2048"), Some("garbage")] {
            assert_eq!(period(value), BASELINE);
        }
        assert_eq!(period(Some("1024")), 1024);
        let range = |ch, low, high, kind| SupportedStreamConfigRange::new(ch, low, high, SupportedBufferSize::Unknown, kind);
        let available = [
            range(2, 44100, 44100, SampleFormat::F64),
            range(2, 44100, 96000, SampleFormat::I16),
            range(2, RATE, RATE, SampleFormat::F32),
            range(6, RATE, RATE, SampleFormat::I32),
        ];
        let normal = configs(available.into_iter(), false, BASELINE);
        assert_eq!(normal.len(), 1);
        assert_eq!(normal[0].0.channels(), 2);
        assert_eq!(normal[0].0.sample_rate(), RATE);
        assert_eq!(normal[0].0.sample_format(), SampleFormat::F32);
        let attempts = configs(available.into_iter(), true, period(Some("512")));
        let order: Vec<_> = attempts.into_iter().map(|(c, f)| (c.channels(), f)).collect();
        assert_eq!(order, [(6, 512), (6, BASELINE), (2, 512), (2, BASELINE)]);
        assert!(configs(available[..1].iter().copied(), true, BASELINE).is_empty());
    }
}
