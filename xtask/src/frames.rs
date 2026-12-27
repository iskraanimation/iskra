//! `cargo xtask frames before`, then the change, then `cargo xtask frames after`: whether the
//! UI's tests still paint and ask for the same, frame by frame. For a change that should change
//! nothing: code moved, a long function cut up.
//!
//! The tests write the record (`crates/ui/src/tests/recorder.rs`), a file for each test, a line
//! for each thing: what it is, and a hash. *Before* is recorded twice, as some tests differ from
//! one run to the next, by the names of temporary folders or by what a thread has done by then:
//! those are left out, and are said to be. A test that waits for a thread may come out the same
//! twice, so it says itself that it is not steady (`recorder::wait`). It says nothing of what no test reaches, nor of the
//! pictures the graphics card makes, only of what it was asked for.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

/// What one run recorded: for each test, its lines.
type Record = BTreeMap<String, Vec<String>>;

pub fn run(which: Option<&str>) -> Result<(), String> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/frames");
    let [first, second] = [folder.join("before-1"), folder.join("before-2")];
    match which {
        Some("before") => {
            let before = [record(&first)?, record(&second)?];
            let steady = before[0].iter().filter(|(test, lines)| is_steady(lines, before[1].get(*test)));
            let (tests, lines) = steady.fold((0, 0), |(tests, all), (_, lines)| (tests + 1, all + lines.len()));
            if tests == 0 {
                return Err("nothing was recorded".into());
            }
            println!("frames: {lines} things recorded, of {tests} tests; {} more differ from run to run", before[0].len() - tests);
            println!("frames: make the change, then `cargo xtask frames after`");
            Ok(())
        }
        Some("after") => {
            let before = [read(&first)?, read(&second)?];
            let mut after = vec![record(&folder.join("after-1"))?];
            // What seems changed may only be a test that differs now and then: it is run again.
            if !compare(&before, &after).changed.is_empty() {
                println!("frames: some differ; once more, to see whether they always do");
                after.push(record(&folder.join("after-2"))?);
            }
            compare(&before, &after).say()
        }
        _ => Err("usage: cargo xtask frames <before|after>".into()),
    }
}

/// Run the UI's tests with the record on, into `folder`, emptied first.
fn record(folder: &Path) -> Result<Record, String> {
    let said = |e: std::io::Error| format!("{}: {e}", folder.display());
    if folder.exists() {
        std::fs::remove_dir_all(folder).map_err(said)?;
    }
    std::fs::create_dir_all(folder).map_err(said)?;
    let folder: PathBuf = folder.canonicalize().map_err(said)?;
    let mut tests = Command::new(env!("CARGO"));
    tests.args(["test", "-p", "iskra-ui", "--lib", "--locked", "--quiet"]).env("ISKRA_RECORD_FRAMES", &folder);
    if !tests.status().map_err(|e| e.to_string())?.success() {
        return Err("the UI's tests fail: they are to pass before what they paint is compared".into());
    }
    read(&folder)
}

fn read(folder: &Path) -> Result<Record, String> {
    let files = std::fs::read_dir(folder).map_err(|_| "there is no record of before: run `cargo xtask frames before` on the code as it was".to_string())?;
    files
        .map(|file| {
            let file = file.map_err(|e| e.to_string())?;
            let text = std::fs::read_to_string(file.path()).map_err(|e| e.to_string())?;
            Ok((file.file_name().to_string_lossy().into_owned(), text.lines().map(str::to_string).collect()))
        })
        .collect()
}

/// Whether a test can be compared: it was the same in both runs, and did not say that it may not be.
fn is_steady(lines: &[String], again: Option<&Vec<String>>) -> bool {
    again.is_some_and(|again| again == lines) && !lines.iter().any(|line| line.starts_with("unsteady "))
}

#[derive(Debug, Default, PartialEq)]
struct Compared {
    /// How many tests are the same, and how many things of them.
    same: (usize, usize),
    /// The tests that are not, each with the first thing that differs: where, and what it is.
    changed: Vec<(String, usize, String)>,
    /// Those left out, as they differ from run to run.
    unsteady: usize,
    /// Those that are only in one of the two.
    new: Vec<String>,
    gone: Vec<String>,
}

/// Compare the two runs of before with those of after. A test is changed only if no run of after
/// is as before.
fn compare(before: &[Record; 2], after: &[Record]) -> Compared {
    let mut found = Compared::default();
    for (test, was) in &before[0] {
        let runs: Vec<&Vec<String>> = after.iter().filter_map(|run| run.get(test)).collect();
        if runs.is_empty() {
            found.gone.push(test.clone());
        } else if !is_steady(was, before[1].get(test)) {
            found.unsteady += 1;
        } else if runs.contains(&was) {
            found.same = (found.same.0 + 1, found.same.1 + was.len());
        } else {
            let now = runs[0];
            let at = was.iter().zip(now).position(|(was, now)| was != now).unwrap_or(was.len().min(now.len()));
            let what = now.get(at).or(was.get(at)).and_then(|line| line.rsplit_once(' ')).map_or("", |(what, _)| what);
            found.changed.push((test.clone(), at + 1, what.to_string()));
        }
    }
    found.new = after.first().into_iter().flat_map(|run| run.keys()).filter(|test| !before[0].contains_key(*test)).cloned().collect();
    found
}

impl Compared {
    fn say(&self) -> Result<(), String> {
        let (tests, things) = self.same;
        println!("frames: {things} things alike, of {tests} tests; {} tests left out, which differ from run to run", self.unsteady);
        for (tests, how) in [(&self.new, "new since before"), (&self.gone, "gone since before")] {
            if !tests.is_empty() {
                println!("frames: {how}: {}", tests.join(", "));
            }
        }
        if self.changed.is_empty() {
            // With nothing compared, nothing is known to be alike.
            return if tests == 0 { Err("no test was compared".into()) } else { Ok(()) };
        }
        let each = self.changed.iter().map(|(test, at, what)| format!("  {test}: first at line {at}, `{what}`"));
        Err(format!("{} tests differ from before:\n{}", self.changed.len(), each.collect::<Vec<_>>().join("\n")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(tests: &[(&str, &[&str])]) -> Record {
        tests.iter().map(|(test, lines)| (test.to_string(), lines.iter().map(|line| line.to_string()).collect())).collect()
    }

    #[test]
    fn a_change_is_found_and_a_test_that_differs_from_run_to_run_is_left_out() {
        let before = [
            record(&[("same", &["painted 1", "state 2"]), ("changed", &["painted 1", "given back 2"]), ("unsteady", &["painted 1"]), ("gone", &["painted 1"])]),
            record(&[("same", &["painted 1", "state 2"]), ("changed", &["painted 1", "given back 2"]), ("unsteady", &["painted 2"]), ("gone", &["painted 1"])]),
        ];
        let after = record(&[("same", &["painted 1", "state 2"]), ("changed", &["painted 1", "given back 3"]), ("unsteady", &["painted 3"]), ("new", &[])]);
        let found = compare(&before, &[after]);
        assert_eq!((found.same, found.unsteady), ((1, 2), 1));
        assert_eq!(found.changed, [("changed".to_string(), 2, "given back".to_string())]);
        assert_eq!((found.new.as_slice(), found.gone.as_slice()), (["new".to_string()].as_slice(), ["gone".to_string()].as_slice()));
        assert!(found.say().is_err());
    }

    #[test]
    fn a_test_that_is_as_before_in_one_run_is_not_changed_and_one_cut_short_is() {
        let was = record(&[("now and then", &["painted 1"]), ("shorter", &["painted 1", "painted 2"])]);
        let before = [was.clone(), was];
        let after = [
            record(&[("now and then", &["painted 2"]), ("shorter", &["painted 1"])]),
            record(&[("now and then", &["painted 1"]), ("shorter", &["painted 1"])]),
        ];
        let found = compare(&before, &after);
        assert_eq!((found.same, found.changed), ((1, 1), vec![("shorter".to_string(), 2, "painted".to_string())]));
    }

    #[test]
    fn a_test_that_waits_is_left_out_though_it_was_the_same_twice() {
        let was = record(&[("waits", &["painted 1", "unsteady 0"]), ("same", &["painted 1"])]);
        let found = compare(&[was.clone(), was], &[record(&[("waits", &["painted 2", "unsteady 0"]), ("same", &["painted 1"])])]);
        assert_eq!((found.same, found.unsteady, found.changed), ((1, 1), 1, vec![]));
    }

    #[test]
    fn nothing_compared_is_not_said_to_be_alike() {
        assert!(compare(&[Record::new(), Record::new()], &[Record::new()]).say().is_err());
    }
}
