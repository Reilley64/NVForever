//! The voice filter: dialogue said through a helmet (docs/spec-notes/audio.md §15.5).
//!
//! - **Who** [documented: xEdit ARMO/ARMA DNAM flag "Modulates Voice"; GECK wiki Armor,
//!   "Checked if the item modulates the actor's voice", and ArmorAddon, "distorts the
//!   character's voice (like Power Armor helmets do, for example)"]: a speaker wearing an
//!   armour with the flag (38 of FalloutNV.esm's armours, all helmets and masks: the power
//!   armour helmets, the NCR Ranger combat helmet, the Legion helmets, gas, welding and
//!   surgical masks [observed]).
//! - **Not talking activators** [observed 2026-11-06, observer batch o28, issue #992]: the
//!   original plays a line said through an intercom without a radio band. Benny's line
//!   through the Tops' security intercom (a TACT without "No Voice Filter") came out of the
//!   original within 4 dB of the file from 200 Hz to 6 kHz (no band at 350 or 3,200 Hz),
//!   and the intercom lines' voice files are mostly band-limited already
//!   (docs/spec-notes/audio.md §15.5).
//! - **A talking activator's mild EQ** [observed 2026-11-27, capture jobs
//!   `o35_chris_intercom9`-`11`, #4486]: Chris Haversam's GREETING 0x000CD87D said through
//!   REPCONN's ObservationIntercom against the same line face to face: the intercom takes
//!   about 0.5 dB at 250-500 Hz, 2.5 at 0.5-1 kHz, 6 at 1-2 kHz, 8 at 2-4.5 kHz, 3 at
//!   4.5-6 kHz and more above (repeated to 0.1 dB across runs, both channels alike; the
//!   tilt o28 saw at the Tops). That is the masks' effect below, within 0.5 dB
//!   ([`VoiceFilter::intercom`]); for every line said through a talking activator (the
//!   speech's or the conversation's `through`; FalloutNV.esm's 87 TACT all lack "No Voice Filter", audio.md §15.5).
//! - **How it sounds** [observed: references/fnv_decomp, references/radio-and-mask-audio-comparison.md
//!   §B.1]: the original sets sound flag 0x80000 on a masked speaker's line
//!   (`Actor::SpeakSoundFunction` @fnv 0x008a20d0, `Actor::ShouldModulateVoice` @0x00880910), and
//!   `BSWin32GameSound` gives such a buffer DirectSound's Distortion effect
//!   (GUID_DSFX_STANDARD_DISTORTION) with `fFilterDistortionGain` ([`GAIN_DB`], the shipped
//!   `Fallout_default.ini`'s −7.5), edge 0, post-EQ [`POST_EQ_HZ`] wide [`POST_EQ_BANDWIDTH_HZ`],
//!   pre-low-pass [`PRE_LOWPASS_HZ`], at the buffer's (the file's) rate. [`VoiceFilter`] is that
//!   effect, after OpenMPT's re-implementation of the DMO (`Distortion.cpp`): a muffle, the
//!   lows kept, 4-8 dB off from 1 to 4 kHz, a bump near 5 kHz, steep above 6 kHz, about 2 dB
//!   quieter on speech, linear at speech levels. Windows' look: under Proton (Wine's dsdmo)
//!   the original plays these lines dry (`tweak-no-voice-filter`).
//! - **Talking activators** take the same effect ([`VoiceFilter::intercom`]): NVForever's own
//!   capture of the original's intercom EQ (#4486, above) is this curve within 0.5 dB at
//!   24 kHz (comparison §B.1.5).
//! - Played by `crate::voice`: a filtered line always goes through `crate::sfx::Panned`
//!   (the conversation's at both ears whole), with the filter on.

use fnv_sim::FormId;

use crate::sim::SimState;

/// The Distortion effect's parameters (module notes): gain in dB, the post-EQ's centre and
/// bandwidth and the pre-low-pass cutoff in Hz; edge 0.
pub const GAIN_DB: f32 = -7.5;
pub const POST_EQ_HZ: f32 = 5000.0;
pub const POST_EQ_BANDWIDTH_HZ: f32 = 1135.0;
pub const PRE_LOWPASS_HZ: f32 = 5000.0;
/// Edge 0: the shaper's edge factor `0 · 29 + 2` and its shift (bit width of 2), and the
/// gain normalisation for that edge (OpenMPT's `LogNorm[2]`).
const EDGE: i32 = 2;
const SHIFT: i32 = 2;
const LOG_NORM: f32 = 1.5;
/// Samples are worked as 32-bit integers, 2^30 to full scale, as the DMO does.
const SCALE: f32 = 1_073_741_824.0;

/// Whether `speaker`'s lines go through the voice filter (module notes): a speaker
/// wearing an armour that modulates the voice. A talking activator never is.
pub fn speaker_filtered(sim: &SimState, speaker: FormId) -> bool {
    sim.world.equipment(speaker).is_some_and(|items| items.iter().any(|&i| sim.forms.item(i).is_some_and(|it| it.modulates_voice)))
}

/// The effect's waveshaper, an approximation of a log curve on the 32-bit sample: shifted
/// up by `shift_l` bits until it would overflow, the overflow kept as the exponent, then
/// down by `shift_r` (linear while the sample stays under half scale).
fn log_gain(x: f32, mut shift_l: i32, shift_r: i32) -> f32 {
    let mut s = (x as i64) as u32;
    let sign = s & 0x8000_0000;
    if sign != 0 {
        s = (!s).wrapping_add(1);
    }
    while shift_l > 0 && s < 0x8000_0000 {
        s = s.wrapping_add(s);
        shift_l -= 1;
    }
    if s >= 0x8000_0000 {
        s &= 0x7FFF_FFFF;
        shift_l += 1;
    }
    s = ((shift_l as u32) << (31 - shift_r)) | (s >> shift_r);
    if sign != 0 {
        s = !s | sign;
    }
    s as i32 as f32
}

/// One channel of the voice filter: DirectSound's Distortion effect (module notes).
#[derive(Clone, Debug)]
pub struct VoiceFilter {
    pre_a0: f32,
    pre_b1: f32,
    pre_z1: f32,
    post_a0: f32,
    post_b0: f32,
    post_b1: f32,
    post_z1: f32,
    post_z2: f32,
}

impl VoiceFilter {
    /// The effect at `rate`, the line's own sample rate (the original's buffer rate).
    pub fn new(rate: u32) -> VoiceFilter {
        use std::f32::consts::{PI, TAU};
        let r = rate.max(1) as f32;
        let pre_b1 = ((2.0 * (TAU * (PRE_LOWPASS_HZ / r).min(0.5)).cos() + 3.0) / 5.0).sqrt();
        let pre_a0 = (1.0 - pre_b1 * pre_b1).sqrt();
        let t = (PI * (POST_EQ_BANDWIDTH_HZ / r).min(0.5)).tan();
        let post_b1 = (1.0 - t) / (1.0 + t);
        let post_b0 = -(TAU * (POST_EQ_HZ / r).min(0.5)).cos();
        let post_a0 = (1.0 - post_b0 * post_b0).sqrt() * (1.0 - post_b1 * post_b1).sqrt() * 10f32.powf(GAIN_DB / 20.0) * LOG_NORM;
        VoiceFilter { pre_a0, pre_b1, pre_z1: 0.0, post_a0, post_b0, post_b1, post_z1: 0.0, post_z2: 0.0 }
    }

    /// A line said through a talking activator: the same effect (module notes).
    pub fn intercom(rate: u32) -> VoiceFilter {
        VoiceFilter::new(rate)
    }

    /// One sample through the effect.
    pub fn run(&mut self, x: f32) -> f32 {
        let mut z = x * self.pre_a0 + self.pre_z1 * self.pre_b1;
        self.pre_z1 = z;
        z = log_gain(z * SCALE, EDGE, SHIFT);
        z = z * self.post_a0 - self.post_z1 * self.post_b1 - self.post_z2 * self.post_b0;
        self.post_z1 = z * self.post_b0 + self.post_z2;
        self.post_z2 = z;
        (z / SCALE).clamp(-1.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The level in dB of a sine at `hz` after the filter at `rate` has settled, against before.
    fn db(rate: u32, hz: f32) -> f32 {
        let mut f = VoiceFilter::new(rate);
        let n = rate as usize;
        let (mut inp, mut out) = (0.0f32, 0.0f32);
        for i in 0..n {
            let x = 0.1 * (std::f32::consts::TAU * hz * i as f32 / rate as f32).sin();
            let y = f.run(x);
            if i > n / 2 {
                inp += x * x;
                out += y * y;
            }
        }
        10.0 * (out / inp).log10()
    }

    /// The original's effect at 24 kHz (most voice files), by OpenMPT's DMO simulation
    /// (references/radio-and-mask-audio-comparison.md §B.1.4): a muffle, lows kept.
    #[test]
    fn a_mask_muffles_as_the_original() {
        for (hz, want) in [(200.0, 0.3), (750.0, -2.6), (1000.0, -4.0), (2000.0, -7.5), (3000.0, -8.2), (5200.0, -2.9), (6000.0, -9.6), (8000.0, -19.6)] {
            let got = db(24000, hz);
            assert!((got - want).abs() < 1.0, "{hz} Hz: {got:.1} dB, the original {want}");
        }
    }

    /// NVForever's capture of the original's intercom EQ (#4486) is the same curve.
    #[test]
    fn an_intercom_takes_the_measured_curve() {
        for (hz, want) in [(375.0, -0.5), (750.0, -2.5), (1414.0, -6.1), (2450.0, -8.0), (3670.0, -7.6), (5200.0, -3.1)] {
            let got = 10.0 * {
                let mut f = VoiceFilter::intercom(24000);
                let (mut i2, mut o2) = (0.0f32, 0.0f32);
                for i in 0..24000 {
                    let x = 0.1 * (std::f32::consts::TAU * hz * i as f32 / 24000.0).sin();
                    let y = f.run(x);
                    if i > 12000 {
                        i2 += x * x;
                        o2 += y * y;
                    }
                }
                (o2 / i2).log10()
            };
            assert!((got - want).abs() < 1.0, "{hz} Hz: {got:.1} dB, measured {want}");
        }
    }

    #[test]
    fn silence_stays_silent_and_loud_input_is_bounded() {
        let mut f = VoiceFilter::new(44100);
        assert!((0..1000).all(|_| f.run(0.0) == 0.0));
        assert!((0..1000).map(|i| f.run(if i % 2 == 0 { 1.0 } else { -1.0 })).all(|y| y.abs() <= 1.0));
    }

    #[test]
    fn the_shaper_is_linear_at_speech_levels() {
        for x in [1000.0f32, -1000.0, 2.0e8, -2.0e8] {
            assert!((log_gain(x, EDGE, SHIFT) - x).abs() <= 1.0 + x.abs() * 1e-6, "{x}");
        }
    }
}
