//! Times opening a project file and loading each of its shots. The file is only read.
//!
//! ```text
//! cargo run --release -p iskra-engine --example load_shots -- <project.iskra>
//! ```

use std::time::Instant;

use iskra_engine::Session;
use serde_json::json;

fn main() {
    let path = std::env::args().nth(1).expect("usage: load_shots <project.iskra>");
    let mut session = Session::new();
    let start = Instant::now();
    session.execute("file.open", json!({ "path": path })).expect("the project opens");
    println!("opened in {:.0} ms", start.elapsed().as_secs_f64() * 1000.0);
    let shots: Vec<_> = session.project().shots.iter().map(|shot| (shot.id.0, shot.name.clone())).collect();
    let all = Instant::now();
    for (shot, name) in shots {
        let start = Instant::now();
        session.execute("shot.load", json!({ "shot": shot })).expect("the shot loads");
        let took = start.elapsed().as_secs_f64() * 1000.0;
        if took > 20.0 {
            println!("`{name}` in {took:.0} ms");
        }
    }
    println!("all shots in {:.0} ms", all.elapsed().as_secs_f64() * 1000.0);
}
