//! [design] Horizontal constant-power pan between adjacent speakers at 0, ±30
//! and ±110 degrees. Compute targets on the game thread, not per sample. The
//! game-space bearing is still available here (front and back have identical
//! stereo pan). No bass management: leave LFE to the receiver.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

/// FL FR RL RR FC. One writer, same eased atomic targets as the stereo pan.
#[derive(Clone, Debug)]
pub(super) struct Speakers(Arc<[AtomicU32; 5]>);

impl Speakers {
    pub(super) fn new() -> Self {
        Self(Arc::new([1.0f32, 1.0, 0.0, 0.0, 0.0].map(|v| AtomicU32::new(v.to_bits()))))
    }

    pub(super) fn place(&self, eye: [f32; 3], heading: f32, at: [f32; 3], stereo: [f32; 2]) {
        let x = at[0] - eye[0];
        let y = at[1] - eye[1];
        let mut gains = [stereo[0], stereo[1], 0.0, 0.0, 0.0];
        let distance = x.hypot(y);
        if distance >= 1.0 && distance.is_finite() && (at[2] - eye[2]).is_finite() && heading.is_finite() {
            let angle = (x.atan2(y) - heading).rem_euclid(std::f32::consts::TAU).to_degrees();
            let (i, j, t) = match angle {
                a if a < 30.0 => (4, 1, a / 30.0),
                a if a < 110.0 => (1, 3, (a - 30.0) / 80.0),
                a if a < 250.0 => (3, 2, (a - 110.0) / 140.0),
                a if a < 330.0 => (2, 0, (a - 250.0) / 80.0),
                a => (0, 4, (a - 330.0) / 30.0),
            };
            // Preserve the power of the original two gains at this bearing.
            let level = stereo[0].hypot(stereo[1]);
            let (b, a) = (t * std::f32::consts::FRAC_PI_2).sin_cos();
            gains = [0.0; 5];
            gains[i] = a * level;
            gains[j] = b * level;
        }
        for (target, gain) in self.0.iter().zip(gains) {
            target.store(gain.to_bits(), Ordering::Relaxed);
        }
    }

    pub(super) fn eased(&self, previous: Option<[f32; 5]>, step: f32) -> [f32; 5] {
        std::array::from_fn(|i| {
            let gain = f32::from_bits(self.0[i].load(Ordering::Relaxed));
            previous.map_or(gain, |p| p[i] + (gain - p[i]).clamp(-step, step))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_moves_the_same_sound_from_centre_to_both_rears() {
        let s = Speakers::new();
        let at = [0.0, 10.0, 0.0];
        s.place([0.0; 3], 0.0, at, [1.0; 2]);
        let front = s.eased(None, 0.01);
        assert_eq!(front, [0.0, 0.0, 0.0, 0.0, std::f32::consts::SQRT_2]);
        s.place([0.0; 3], std::f32::consts::PI, at, [1.0; 2]);
        let back = s.eased(None, 0.01);
        assert!(back[2] > 0.999 && back[3] > 0.999 && back[4] == 0.0);
        assert_eq!(s.eased(Some(front), 0.01)[2], 0.01);
    }

    #[test]
    fn speaker_order_power_and_undefined_bearings() {
        let s = Speakers::new();
        for (angle, channel) in [(-30.0f32, 0), (30.0, 1), (-110.0, 2), (110.0, 3)] {
            s.place([0.0; 3], -angle.to_radians(), [0.0, 5.0, 0.0], [0.6, 0.8]);
            assert!(s.eased(None, 0.01)[channel] > 0.999);
        }
        for at in [[0.0; 3], [0.0, 0.0, 50.0], [f32::NAN, 4.0, 0.0]] {
            s.place([0.0; 3], 0.0, at, [1.0; 2]);
            assert_eq!(s.eased(None, 0.01), [1.0, 1.0, 0.0, 0.0, 0.0]);
        }
    }
}
