use iskra_game_format::read;
use iskra_model::Point;

use super::*;
use crate::chain::tests::haired;
use crate::rig::tests::{layer, peg};

/// The haired Huhu with a fist riding the arm's end, turned and moved from the arm's space,
/// that bends the drawing on it by the arm: Warp's way through another space.
fn fisted() -> (Project, Shot) {
    let (mut project, mut shot) = haired();
    let body = shot.pegs.iter().find(|peg| peg.name == "Body-P").unwrap().id;
    let arm = shot.deformers.iter().find(|deformer| deformer.name == "Arm Bones").unwrap().id;
    let mut fist = peg(&mut project, "Fist-P", Some(body));
    fist.transform.position = [3.0, -2.0];
    fist.transform.rotation = 20.0;
    fist.follows = Some(Follow { deformer: arm, point: None, bends: true });
    let drawing = layer(&mut project, "Fist", Some(fist.id), &["1"]);
    Arc::make_mut(&mut shot.groups[0]).members.extend([fist.id.0, drawing.id.0]);
    shot.connect_on_top(drawing.id);
    shot.layers.push(Arc::new(drawing));
    shot.pegs.push(Arc::new(fist));
    (project, shot)
}

/// Made back from what the export writes, a shot poses as the one it was exported from: the
/// chain with its IK, the curve, what they bend and the pegs that ride them, a fist bending
/// its drawing by the chain among them, on frames between keys too, where the timelines'
/// curves stand in for Iskra's.
#[test]
fn a_package_made_back_poses_as_the_shot_it_came_from() {
    let (mut project, shot) = fisted();
    project.shots[0] = Arc::new(shot.clone());
    let board = project.storyboards[0].id;
    let package = crate::export(&project, board, "Huhu", "huhu", &crate::AtlasOptions::default()).unwrap().package;
    let near = |a: Point, b: Point, what: &str| assert!((a.x - b.x).abs() < 1e-2 && (a.y - b.y).abs() < 1e-2, "{what}: {a:?} and {b:?}");
    let id = |name: &str| shot.deformers.iter().find(|deformer| deformer.name == name).unwrap().id;
    for frame in [0, 3, 6, 9, 12, 20] {
        let made = posed(&package, At::Animation(0, frame as f32 / 24.0), true);
        for (name, ours) in [("Arm Bones", chain(0)), ("Hair", curve(0))] {
            let (theirs, ours) = (shot.chain(id(name), frame).unwrap().joints(Some(frame)), made.chain(ours, 0).unwrap().joints(Some(0)));
            assert_eq!(theirs.len(), ours.len());
            theirs.iter().zip(&ours).for_each(|(a, b)| near(*a, *b, &format!("{name} on frame {frame}")));
        }
        for name in ["Elbow-P", "Toe-P", "Fist-P"] {
            let theirs = shot.pegs.iter().find(|peg| peg.name == name).unwrap();
            let ours = made.pegs.iter().find(|peg| peg.name == name).unwrap();
            let (a, b) = (shot.followed(theirs, frame), made.followed(ours, 0));
            for at in [Point::new(0.0, 0.0), Point::new(10.0, -5.0)] {
                near(a.apply(at), b.apply(at), &format!("{name} on frame {frame}"));
            }
        }
        for name in ["Arm", "Head", "Fist"] {
            let theirs = shot.layers.iter().find(|layer| layer.name == name).unwrap();
            let ours = made.layers.iter().find(|layer| layer.name == name).unwrap();
            let (a, b) = (shot.warp_of(theirs, frame).unwrap(), made.warp_of(ours, 0).unwrap());
            let density = theirs.density;
            // Drawn where its pegs put it, less what carries a bending fist along the arm.
            let (seen, ours_seen) = (shot.layer_world(theirs, frame), made.layer_world(ours, 0));
            for at in [Point::new(0.0, 0.0), Point::new(10.0, -5.0)] {
                near(seen.apply(at), ours_seen.apply(at), &format!("{name}'s world on frame {frame}"));
            }
            for at in [Point::new(0.0, -20.0), Point::new(20.0, -18.0), Point::new(45.0, -10.0), Point::new(12.0, 3.0)] {
                let bent = a.apply(Point::new(at.x * density, at.y * density));
                near(Point::new(bent.x / density, bent.y / density), b.apply(at), &format!("{name} on frame {frame} at {at:?}"));
            }
        }
    }
}

/// `fixtures/warp.txt` of `iskra-game-format`, which a runtime's port of the warp is held to:
/// what [`describe`] makes of `arm.iskrt`, `curve.iskrt` and `ik.iskrt` in the setup and at three times of
/// the walk, the arm's with its IK as the package has it and off. It must be what this
/// version makes of them: `ISKRA_WRITE_FIXTURES=1 cargo test -p iskra-game-export` writes it
/// anew.
#[test]
fn the_warp_fixture_is_what_iskra_makes_of_the_packages() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../game-format/fixtures");
    let mut text = String::from(
        "# What Iskra's deformers make of arm.iskrt, curve.iskrt and ik.iskrt (iskra-game-export, posed.rs).\n\
         # Each pose: every bone's world; each chain's turn (degrees) and stretch after its IK and its\n\
         # joints, each curve's points and its line at rest and posed, all in the deformer's space;\n\
         # for each bent slot, its setup attachment's world (the slot's bone's, less a bending\n\
         # follower's carry) and a 5 by 5 grid over that attachment, in the bone's space, with\n\
         # where the warp puts each point, then another over its deformer at rest, 10 units about\n\
         # its joints or its line; each follower's carry (between its parent's world and\n\
         # its own transform) and world. Affines are [a, b, c, d, e, f] of [a c e; b d f].\n",
    );
    for file in ["arm.iskrt", "curve.iskrt", "ik.iskrt"] {
        let package = read(&std::fs::read(folder.join(file)).unwrap()).unwrap();
        let walk = package.animations.iter().position(|animation| animation.name == "walk").unwrap();
        let mut poses = vec![("setup".to_string(), At::Setup)];
        poses.extend([0.0, 0.25, 0.5].map(|time| (format!("walk at {time}"), At::Animation(walk, time))));
        // The arm also with its IK off, for a warp port made before its IK.
        let switches: &[bool] = if file == "arm.iskrt" { &[true, false] } else { &[true] };
        for &ik in switches {
            for (name, at) in &poses {
                let said = if switches.len() == 1 {
                    ""
                } else if ik {
                    ", IK as the package has it"
                } else {
                    ", IK off"
                };
                text += &format!("\n## {file}, {name}{said}\n");
                text += &describe(&package, *at, ik);
            }
        }
    }
    // Which part is on top where a drawing folds: fold.txt.
    let mut folds = String::from(
        "# Which part of what the deformers of arm.iskrt, curve.iskrt and ik.iskrt bend is on top where it\n\
         # folds (iskra-game-export, posed.rs; the game format's *Folds*). For each bent slot, the\n\
         # grids of warp.txt, at rest, with Warp::order at each point: less is on top.\n",
    );
    for file in ["arm.iskrt", "curve.iskrt", "ik.iskrt"] {
        let package = read(&std::fs::read(folder.join(file)).unwrap()).unwrap();
        folds += &format!("\n## {file}\n");
        folds += &describe_folds(&package);
    }
    let path = folder.join("fold.txt");
    if std::env::var_os("ISKRA_WRITE_FIXTURES").is_some() {
        std::fs::write(&path, &folds).unwrap();
    }
    let kept = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(kept == folds, "fixtures/fold.txt is not what this version makes: ISKRA_WRITE_FIXTURES=1 writes it anew");
    let path = folder.join("warp.txt");
    if std::env::var_os("ISKRA_WRITE_FIXTURES").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    let kept = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(kept == text, "fixtures/warp.txt is not what this version makes: ISKRA_WRITE_FIXTURES=1 writes it anew");
}
