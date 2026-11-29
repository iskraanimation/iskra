//! What a bone timeline's keys make of a time: the reference the runtimes are held to.

use crate::{Curve, Key};

/// The value of `keys` at `time`, in seconds: before the first key the first's value, after
/// the last the last's, between two keys as the first one's curve goes. `None` with no keys.
///
/// Angles are values like any other: from 170 to -170 is 340 degrees back, not 20 on.
pub fn value_at(keys: &[Key], time: f32) -> Option<f32> {
    let (first, last) = (keys.first()?, keys.last()?);
    if time <= first.time {
        return Some(first.value);
    }
    if time >= last.time {
        return Some(last.value);
    }
    let after = keys.partition_point(|key| key.time <= time);
    let (key, next) = (&keys[after - 1], &keys[after]);
    let (t0, v0, t1, v1) = (f64::from(key.time), f64::from(key.value), f64::from(next.time), f64::from(next.value));
    let time = f64::from(time);
    let value = match key.curve {
        Curve::Held => v0,
        Curve::Linear => v0 + (v1 - v0) * (time - t0) / (t1 - t0),
        Curve::Bezier([x1, y1], [x2, y2]) => {
            let u = solve(t0, f64::from(x1), f64::from(x2), t1, time);
            cubic(v0, f64::from(y1), f64::from(y2), v1, u)
        }
    };
    Some(value as f32)
}

fn cubic(p0: f64, p1: f64, p2: f64, p3: f64, u: f64) -> f64 {
    let v = 1.0 - u;
    v * v * v * p0 + 3.0 * v * v * u * p1 + 3.0 * v * u * u * p2 + u * u * u * p3
}

/// The `u` at which the curve's time is `time`. The time handles lie between the keys, so the
/// time only goes forward and halving finds it.
fn solve(x0: f64, x1: f64, x2: f64, x3: f64, time: f64) -> f64 {
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..48 {
        let mid = (lo + hi) * 0.5;
        if cubic(x0, x1, x2, x3, mid) < time {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo + hi) * 0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(time: f32, value: f32, curve: Curve) -> Key {
        Key { time, value, curve }
    }

    #[test]
    fn values_go_from_key_to_key_and_hold_outside_them() {
        assert_eq!(value_at(&[], 1.0), None);
        let keys = [key(1.0, 10.0, Curve::Linear), key(2.0, 20.0, Curve::Held), key(3.0, 0.0, Curve::Linear)];
        let at = |time| value_at(&keys, time).unwrap();
        assert_eq!([at(0.0), at(1.0), at(1.5), at(2.0), at(2.9), at(3.0), at(9.0)], [10.0, 10.0, 15.0, 20.0, 20.0, 0.0, 0.0]);
    }

    #[test]
    fn a_bezier_with_handles_on_the_line_is_the_line_and_eases_otherwise() {
        let straight = [key(0.0, 0.0, Curve::Bezier([1.0 / 3.0, 10.0 / 3.0], [2.0 / 3.0, 20.0 / 3.0])), key(1.0, 10.0, Curve::Linear)];
        for time in [0.1, 0.25, 0.5, 0.9] {
            assert!((value_at(&straight, time).unwrap() - 10.0 * time).abs() < 1e-4);
        }
        // At rest on both keys, as an ease in and out: slow at the ends, half way at the middle.
        let eased = [key(0.0, 0.0, Curve::Bezier([1.0 / 3.0, 0.0], [2.0 / 3.0, 10.0])), key(1.0, 10.0, Curve::Linear)];
        assert!(value_at(&eased, 0.1).unwrap() < 1.0);
        assert!((value_at(&eased, 0.5).unwrap() - 5.0).abs() < 1e-4);
    }
}
