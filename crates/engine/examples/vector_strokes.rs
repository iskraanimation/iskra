//! Times what a stroke on vector art costs once the pen lifts, on a drawing that has more and
//! more of them, and what the undo history holds by then.
//!
//! ```text
//! cargo run --release -p iskra-engine --example vector_strokes
//! ```

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use iskra_drawing::{StrokePoint, Tile, VectorBrush};
use iskra_engine::Session;
use iskra_model::ArtContent;
use serde_json::{Value, json};

/// A wavy stroke of 60 samples somewhere on the frame.
fn points(seed: u32) -> Vec<StrokePoint> {
    let (x, y) = (200.0 + f64::from(seed * 97 % 1100), 200.0 + f64::from(seed * 61 % 650));
    let at = |i: u32| (f64::from(i) / 60.0, f64::from(seed));
    (0..60)
        .map(|i| {
            let (t, s) = at(i);
            StrokePoint::new(x + 360.0 * t, y + 90.0 * (t * 5.0 + s).sin(), 0.4 + 0.5 * (t * 3.0).sin().abs() as f32)
        })
        .collect()
}

/// How long the command took, in ms.
fn timed(session: &mut Session, id: &str, params: Value) -> f64 {
    let start = Instant::now();
    session.execute(id, params).expect("the command runs");
    start.elapsed().as_secs_f64() * 1000.0
}

fn main() {
    let mut session = Session::fresh();
    let shot = session.project().shots[0].id.0;
    session.execute("layer.new", json!({ "shot": shot, "kind": "vector" })).expect("a layer");
    let layer = session.project().shots[0].layers[0].id.0;
    let swatch = session.project().palette.swatches[0].id.0;
    let stroke = |seed: u32| json!({ "layer": layer, "frame": 0, "swatch": swatch, "brush": VectorBrush::default(), "points": points(seed) });
    let with = |seed: u32, more: Value| {
        let mut params = stroke(seed);
        params.as_object_mut().expect("an object").extend(more.as_object().expect("an object").clone());
        params
    };
    let mut held: HashMap<*const Tile, Arc<Tile>> = HashMap::new();
    let mut took = Vec::new();
    println!("strokes   stroke   behind   eraser   flatten   surface (ms)   history (MB)");
    for count in 1..=400u32 {
        took.push(timed(&mut session, "drawing.vectorStroke", stroke(count)));
        for art in session.project().shots[0].layers.iter().flat_map(|layer| &layer.drawings).flat_map(|entry| &entry.drawing.art_layers) {
            if let ArtContent::Vector(art) = &art.content {
                held.extend(art.raster().tiles().tiles().map(|(_, tile)| (Arc::as_ptr(tile), tile.clone())));
            }
        }
        if ![10, 50, 100, 200, 400].contains(&count) {
            continue;
        }
        let last = took.iter().rev().take(5).sum::<f64>() / 5.0;
        let mut others = Vec::new();
        for (id, params) in [
            ("drawing.vectorStroke", with(1000, json!({ "mode": "behind" }))),
            ("drawing.vectorErase", with(1001, json!({ "brush": VectorBrush { size: 20.0, ..Default::default() } }))),
            ("drawing.vectorStroke", with(1002, json!({ "flatten": true }))),
            ("drawing.vectorStroke", with(1003, json!({ "surface": true, "brush": VectorBrush { size: 30.0, ..Default::default() } }))),
        ] {
            others.push(timed(&mut session, id, params));
            session.undo();
        }
        let held = held.len() * 256 * 256 * 4 / 1_000_000;
        println!("{count:>7} {last:>8.1} {:>8.1} {:>8.1} {:>9.1} {:>9.1} {held:>19}", others[0], others[1], others[2], others[3]);
    }
}
