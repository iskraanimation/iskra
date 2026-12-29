//! The pen's path between its samples: a pen moved fast leaves few of them, and straight lines
//! from one to the next show as corners.

use photocraft_paint::StrokePoint;

/// A turn sharper than this at a sample is a corner the hand made, and stays one.
const CORNER: f64 = 75.0 / 180.0 * std::f64::consts::PI;
/// How much the path may turn from one piece to the next.
const TURN: f64 = 4.0 / 180.0 * std::f64::consts::PI;
/// Pieces are no shorter than this, in the drawing's pixels.
const SHORTEST: f64 = 2.0;

/// Puts points on a curve between the pen's samples as they come. The curve goes through every
/// sample, and nothing is held back: the last sample given is always the last point out, so
/// the line does not trail the pen.
#[derive(Clone, Debug, Default)]
pub struct PenPath {
    last: Option<StrokePoint>,
    /// The way the path came to `last`: its heading there, and the heading and the length of
    /// the straight line to it from the sample before.
    came: Option<(f64, Chord)>,
}

/// A straight line from a sample to the next: its heading and its length.
#[derive(Clone, Copy, Debug)]
struct Chord {
    heading: f64,
    length: f64,
}

/// `angle` as the same turn between half a turn back and half a turn on.
fn turn(angle: f64) -> f64 {
    let whole = std::f64::consts::TAU;
    (angle + whole / 2.0).rem_euclid(whole) - whole / 2.0
}

/// The heading at the sample between two chords, that of the circle through the three samples.
/// `None` at a corner.
fn between(into: Chord, out: Chord) -> Option<f64> {
    let by = turn(out.heading - into.heading);
    (by.abs() < CORNER).then(|| into.heading + by * into.length / (into.length + out.length))
}

impl PenPath {
    /// The samples with the points of the curve between them, going on from those given before.
    pub fn push(&mut self, samples: &[StrokePoint]) -> Vec<StrokePoint> {
        let mut out = Vec::with_capacity(samples.len());
        for (index, to) in samples.iter().enumerate() {
            let Some(from) = self.last.replace(*to) else {
                out.push(*to);
                continue;
            };
            let Some(chord) = chord(&from, to) else {
                // The pen stands still: only its pressure or its tilt changed.
                out.push(*to);
                continue;
            };
            // The heading at its end: of the circle through the sample after it, where that is
            // here already; else as the path turned so far, going on.
            let after = samples[index + 1..].iter().find_map(|next| self::chord(to, next));
            let end = match (after, self.came) {
                (Some(next), _) => between(chord, next).unwrap_or(chord.heading),
                (None, Some((_, before))) => {
                    let by = turn(chord.heading - before.heading);
                    if by.abs() < CORNER { chord.heading + by * chord.length / (before.length + chord.length) } else { chord.heading }
                }
                (None, None) => chord.heading,
            };
            let start = match self.came {
                Some((heading, before)) if turn(chord.heading - before.heading).abs() < CORNER && turn(chord.heading - heading).abs() < CORNER => heading,
                Some(_) => chord.heading,
                // The first piece starts as much to one side as it ends to the other.
                None => 2.0 * chord.heading - end,
            };
            curve(&from, to, chord, start, end, &mut out);
            self.came = Some((end, chord));
        }
        out
    }
}

fn chord(from: &StrokePoint, to: &StrokePoint) -> Option<Chord> {
    let (x, y) = (to.x - from.x, to.y - from.y);
    let length = x.hypot(y);
    (length.is_finite() && length > 1e-6).then(|| Chord { heading: y.atan2(x), length })
}

/// The points after `from` up to and with `to` on the curve that leaves with the heading
/// `start` and arrives with `end`; what else the pen says goes evenly from one to the other.
fn curve(from: &StrokePoint, to: &StrokePoint, chord: Chord, start: f64, end: f64, out: &mut Vec<StrokePoint>) {
    let (leaves, arrives) = (turn(chord.heading - start), turn(end - chord.heading));
    let turned = leaves.abs() + arrives.abs();
    let pieces = (turned / TURN).ceil().min((chord.length / SHORTEST).floor()).clamp(1.0, 64.0) as u32;
    // As long at its ends as an arc of a circle has it.
    let reach = |by: f64| chord.length * 2.0 / (1.0 + by.cos());
    let (a, b) = (reach(leaves), reach(arrives));
    let (out_x, out_y, in_x, in_y) = (a * start.cos(), a * start.sin(), b * end.cos(), b * end.sin());
    for piece in 1..pieces {
        let t = f64::from(piece) / f64::from(pieces);
        let (t2, t3) = (t * t, t * t * t);
        let (h00, h10, h01, h11) = (2.0 * t3 - 3.0 * t2 + 1.0, t3 - 2.0 * t2 + t, -2.0 * t3 + 3.0 * t2, t3 - t2);
        let even = |a: f32, b: f32| a + (b - a) * t as f32;
        // The barrel's rotation goes the shorter way round.
        let round = (to.rotation - from.rotation + 540.0).rem_euclid(360.0) - 180.0;
        out.push(StrokePoint {
            x: h00 * from.x + h10 * out_x + h01 * to.x + h11 * in_x,
            y: h00 * from.y + h10 * out_y + h01 * to.y + h11 * in_y,
            pressure: even(from.pressure, to.pressure),
            tilt_x: even(from.tilt_x, to.tilt_x),
            tilt_y: even(from.tilt_y, to.tilt_y),
            rotation: (from.rotation + round * t as f32).rem_euclid(360.0),
            wheel: even(from.wheel, to.wheel),
            time: from.time + (to.time - from.time) * t,
        });
    }
    out.push(*to);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Samples round a circle of radius 300, `step` degrees apart.
    fn circle(step: f64) -> Vec<StrokePoint> {
        (0..=(360.0 / step) as u32)
            .map(|i| {
                let at = (f64::from(i) * step).to_radians();
                StrokePoint { time: f64::from(i) * 16.0, ..StrokePoint::new(300.0 * at.cos(), 300.0 * at.sin(), i as f32 / 100.0) }
            })
            .collect()
    }

    fn in_batches(samples: &[StrokePoint], size: usize) -> Vec<StrokePoint> {
        let mut path = PenPath::default();
        samples.chunks(size).flat_map(|chunk| path.push(chunk)).collect()
    }

    fn sharpest(points: &[StrokePoint]) -> f64 {
        let chords: Vec<Chord> = points.windows(2).filter_map(|pair| chord(&pair[0], &pair[1])).collect();
        chords.windows(2).map(|pair| turn(pair[1].heading - pair[0].heading).abs().to_degrees()).fold(0.0, f64::max)
    }

    #[test]
    fn a_fast_circle_is_round_however_its_samples_come() {
        let samples = circle(18.0);
        assert!(sharpest(&samples) > 17.9);
        for size in [1, 2, 3, samples.len()] {
            let points = in_batches(&samples, size);
            // The first piece has nothing to say how it turns, where it comes alone.
            let rest = &points[points.iter().position(|p| *p == samples[2]).unwrap()..];
            assert!(sharpest(rest) < 7.0, "{size} at a time: {:.1} degrees", sharpest(rest));
            let off = rest.iter().map(|p| (p.x.hypot(p.y) - 300.0).abs()).fold(0.0, f64::max);
            assert!(off < 1.0, "{size} at a time: {off:.2} off the circle, where straight lines are 3.7");
            assert!(samples.iter().all(|sample| points.contains(sample)), "through every sample");
            assert!(points.windows(2).all(|pair| pair[1].time > pair[0].time && pair[1].pressure > pair[0].pressure));
        }
    }

    #[test]
    fn nothing_is_held_back_and_corners_and_straight_lines_stay() {
        let mut path = PenPath::default();
        for sample in circle(18.0) {
            assert_eq!(path.push(&[sample]).last(), Some(&sample));
        }
        let line: Vec<StrokePoint> = (0..5).map(|i| StrokePoint::new(f64::from(i) * 50.0, 10.0, 1.0)).collect();
        assert_eq!(in_batches(&line, 2), line);
        let corner = [(0.0, 0.0), (100.0, 0.0), (200.0, 0.0), (200.0, 100.0), (200.0, 200.0)].map(|(x, y)| StrokePoint::new(x, y, 1.0));
        for size in [1, 2, 5] {
            assert_eq!(in_batches(&corner, size), corner, "{size} at a time");
        }
        // Standing still, a change of pressure is kept.
        let pressed = [StrokePoint::new(5.0, 5.0, 0.2), StrokePoint::new(5.0, 5.0, 0.9)];
        assert_eq!(in_batches(&pressed, 1), pressed);
    }
}
