//! A record of all that the tests' windows paint and ask for, to hold a change of the code that
//! should change nothing against the code before it: `cargo xtask frames` makes two and compares
//! them. Off, unless [`DIR`] names the folder to write to; each test then has a file there, with a
//! line for each thing recorded: what it is, and a hash of it.

use std::fmt::Write;
use std::path::PathBuf;
use std::sync::OnceLock;

/// The variable of the environment that turns it on.
const DIR: &str = "ISKRA_RECORD_FRAMES";

/// FNV-1a: the same from one run, and one build, to the next.
struct Hash(u64);

impl Hash {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    fn take(&mut self, byte: u8) {
        self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }
}

impl Write for Hash {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        text.bytes().for_each(|byte| self.take(byte));
        Ok(())
    }
}

/// Record what `write` writes, as one line of the test that runs: `what` it is, for the
/// comparison to say. Nothing is written, nor worked out, unless the record is on.
pub(crate) fn record(what: &str, write: impl FnOnce(&mut dyn Write) -> std::fmt::Result) {
    static TO: OnceLock<Option<PathBuf>> = OnceLock::new();
    let Some(folder) = TO.get_or_init(|| std::env::var_os(DIR).map(PathBuf::from)) else { return };
    // The test runner names each test's thread after it. What another thread does, does not
    // come at the same time from one run to the next.
    let Some(test) = std::thread::current().name().filter(|name| name.starts_with("tests::")).map(|name| name.replace("::", ".")) else { return };
    let mut hash = Hash::new();
    write(&mut hash).expect("a hash takes all");
    let line = format!("{what} {:016x}\n", hash.0);
    let file = std::fs::OpenOptions::new().create(true).append(true).open(folder.join(test));
    std::io::Write::write_all(&mut file.expect("the folder of the record"), line.as_bytes()).expect("the record is written");
}

/// Wait for what another thread does, for so many milliseconds. A test that does shows a frame
/// more or less from one run to the next, so its record is marked, to be left out.
pub(super) fn wait(milliseconds: u64) {
    record("unsteady", |_| Ok(()));
    std::thread::sleep(std::time::Duration::from_millis(milliseconds));
}

/// Record a frame of the window: the pictures sent to the card, by what is in them, and what is
/// painted, with the pointer.
pub(super) fn frame(output: &egui::FullOutput) {
    record("pictures", |to| {
        // They come in no order.
        let mut sent = Vec::new();
        for (id, deltas) in &output.textures_delta.set {
            for (at, delta) in deltas.iter().enumerate() {
                let egui::ImageData::Color(image) = &delta.image;
                let mut hash = Hash::new();
                image.pixels.iter().flat_map(|pixel| pixel.to_array()).for_each(|byte| hash.take(byte));
                sent.push(format!("{id:?} {at} {:?} {:?} {}", delta.pos, image.size, hash.0));
            }
        }
        sent.sort();
        write!(to, "{sent:?}")
    });
    record("painted", |to| write!(to, "{:?} {:?}", output.shapes, output.platform_output.cursor_icon));
}
