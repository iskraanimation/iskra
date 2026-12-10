use std::sync::Arc;

use iskra_drawing::ArtLayerKind;
use iskra_game_format::Timeline;
use iskra_model::{Clip, LayerId, Shot, ShotId, Source};

use super::*;
use crate::Severity;
use crate::rig::tests::huhu;

/// Huhu's shot on the project's board, and a second shot, `walk`, made of it.
fn board(walk: impl FnOnce(&mut Shot)) -> (Project, StoryboardId) {
    let (mut project, shot) = huhu();
    let mut second = Shot { id: ShotId(project.new_id()), name: "walk".into(), ..shot.clone() };
    walk(&mut second);
    project.shots[0] = Arc::new(shot);
    project.shots.push(Arc::new(second.clone()));
    let board = Arc::make_mut(&mut project.storyboards[0]);
    board.put(Clip { shot: second.id, start: 48, in_point: 0, out_point: 48 }, false).unwrap();
    let id = board.id;
    (project, id)
}

fn said(problems: &[Problem]) -> Vec<(Severity, &str)> {
    problems.iter().map(|problem| (problem.severity, problem.message.as_str())).collect()
}

#[test]
fn the_characters_are_the_first_shot_s_groups_and_top_pegs() {
    let (project, board) = board(|_| {});
    assert_eq!(characters(&project, board), ["Huhu", "Body-P"]);
}

#[test]
fn a_board_is_checked_shot_by_shot_errors_first() {
    let (project, board) = board(|walk| {
        // The walk's body walks off, and its head peg is renamed.
        let body = Arc::make_mut(walk.pegs.iter_mut().find(|peg| peg.name == "Body-P").unwrap());
        body.animation.position.set(0, [0.0, 0.0]);
        body.animation.position.set(47, [200.0, 0.0]);
        Arc::make_mut(walk.pegs.iter_mut().find(|peg| peg.name == "Head-P").unwrap()).name = "Noggin-P".into();
    });
    let problems = check(&project, board, "Huhu", crate::Cuts::Bake);
    assert_eq!(
        said(&problems),
        [
            (Severity::Error, "the rig's peg Head-P is not in Huhu here"),
            (Severity::Error, "Head is under Noggin-P here and under Head-P in the rig"),
            (Severity::Error, "Noggin-P is in Huhu here and not in the rig"),
            (Severity::Warning, "if it loops, it does not close: on frame 48, after its last, Head-P is not as on frame 0"),
            (Severity::Warning, "Body-P moves Huhu along: a game cycle usually runs in place, the game moving the character"),
            (Severity::Warning, "if it loops, it does not close: on frame 48, after its last, Body-P is not as on frame 0"),
        ]
    );
    assert_eq!(problems[3].shot, project.shots[0].id, "the rig shot's head turns away and stays");
    assert_eq!(problems[4].shot, project.shots[1].id);
    assert!(export(&project, board, "Huhu", "huhu", &AtlasOptions::default()).is_err());
}

#[test]
fn two_shots_of_one_name_are_an_error() {
    let (project, board) = board(|walk| walk.name = "Shot_01".into());
    let problems = check(&project, board, "Huhu", crate::Cuts::Bake);
    assert_eq!(problems[0].message, "two shots are called Shot_01: an animation is found by its name");
}

#[test]
fn an_export_is_written_as_its_files() {
    let (project, board) = board(|_| {});
    let made = export(&project, board, "Huhu", "huhu", &AtlasOptions::default()).unwrap();
    assert_eq!(made.package.animations.iter().map(|animation| animation.name.as_str()).collect::<Vec<_>>(), ["Shot_01", "walk"]);
    let folder = tempfile::tempdir().unwrap();
    let written = write_files(&folder.path().join("Game"), "huhu", &made).unwrap();
    let names: Vec<String> = written.iter().map(|path| path.file_name().unwrap().to_string_lossy().into_owned()).collect();
    // Nothing is painted on Huhu: no pages.
    assert_eq!(names, ["huhu.iskrt"]);
    let read = iskra_game_format::read(&std::fs::read(&written[0]).unwrap()).unwrap();
    assert_eq!(read, made.package);
}

/// The grid asked for is the package's `MESH`, the runtime's own where nothing is asked.
#[test]
fn the_grid_asked_for_goes_into_the_package() {
    let (project, board) = board(|_| {});
    let made = export(&project, board, "Huhu", "huhu", &AtlasOptions::default()).unwrap();
    assert_eq!(made.package.mesh, Some(iskra_game_format::Mesh { most: crate::GRID.0, least: crate::GRID.1, slots: Vec::new() }));
    let options = AtlasOptions { grid: 48, grid_cell: 2, ..AtlasOptions::default() };
    let made = export(&project, board, "Huhu", "huhu", &options).unwrap();
    assert_eq!(made.package.mesh, Some(iskra_game_format::Mesh { most: 48, least: 2, slots: Vec::new() }));
}

/// Each shot of `project` with its layer called `name` changed by `change`.
fn each_layer(project: &mut Project, name: &str, change: impl Fn(&mut Shot, LayerId)) {
    for shot in &mut project.shots {
        let shot = Arc::make_mut(shot);
        let id = shot.layers.iter().find(|layer| layer.name == name).unwrap().id;
        change(shot, id);
    }
}

#[test]
fn a_layer_whose_art_is_drawn_in_two_places_is_one_slot_where_it_comes_first() {
    let (mut project, board) = board(|_| {});
    // The head's lines over the body and its fills under it, as Harmony rigs wire a hand.
    each_layer(&mut project, "Head", |shot, head| {
        let main = shot.main_composite().unwrap();
        let composite = Arc::make_mut(shot.composites.iter_mut().find(|composite| composite.id == main).unwrap());
        let at = composite.inputs.iter().position(|input| *input == Source::Layer(head)).unwrap();
        composite.inputs[at] = Source::Art(head, ArtLayerKind::LineArt);
        let body = composite.inputs.iter().position(|input| matches!(input, Source::Layer(_))).unwrap();
        composite.inputs.insert(body + 1, Source::Art(head, ArtLayerKind::ColourArt));
    });
    let made = export(&project, board, "Huhu", "huhu", &AtlasOptions::default()).unwrap();
    let slots: Vec<&str> = made.package.slots.iter().map(|slot| slot.name.as_str()).collect();
    assert_eq!(slots, ["Head", "Body"], "the head where its fills are, under the body");
    let orders = made.package.animations.iter().flat_map(|animation| &animation.timelines).filter(|timeline| matches!(timeline, Timeline::Order { .. }));
    assert_eq!(orders.count(), 0, "drawn as the rig has it");
    let message = "Head's art is drawn in two places in Shot_01: the game draws it whole, in the lower";
    assert!(said(&made.warnings).contains(&(Severity::Warning, message)), "{:?}", made.warnings);
}

#[test]
fn the_packed_check_finds_a_drawing_larger_than_a_page() {
    let (mut project, board) = board(|_| {});
    each_layer(&mut project, "Head", |shot, head| {
        let layer = Arc::make_mut(shot.layers.iter_mut().find(|layer| layer.id == head).unwrap());
        let mut drawing = iskra_drawing::Drawing::default();
        let Some(iskra_drawing::ArtLayer { content: iskra_drawing::ArtContent::Indexed(line), .. }) = drawing.layer_mut(ArtLayerKind::LineArt) else {
            panic!()
        };
        let rect = iskra_drawing::Rect::new(0, 0, 40, 20);
        line.paint(rect, &vec![1.0; 800], iskra_model::SwatchId(1));
        layer.drawings[0].drawing = Arc::new(drawing);
    });
    let mut options = AtlasOptions::default();
    options.pack.max_size = [32, 32];
    assert!(!check(&project, board, "Huhu", crate::Cuts::Bake).iter().any(Problem::is_error), "only packing can tell");
    let problems = check_packed(&project, board, "Huhu", &options);
    assert_eq!(said(&problems)[0], (Severity::Error, "Head's drawing 1 is 40 by 20 pixels, larger than a page of 32 by 32"));
    let message = "if it loops, it does not close: on frame 48, after its last, Head-P is not as on frame 0";
    assert!(said(&problems).contains(&(Severity::Warning, message)), "the warnings are kept: {problems:?}");
    options.pack.max_size = [64, 64];
    assert!(!check_packed(&project, board, "Huhu", &options).iter().any(Problem::is_error));
}

/// A character whose rig its shots share is exported with its rig shot as the rig: its setup
/// pose is the rig shot's first frame, and its animations are the board's other shots, but
/// those left out. A rig shot keyed after it was made one is said to be.
#[test]
fn a_shared_character_s_rig_is_its_rig_shot_and_left_out_shots_are_no_animations() {
    let (mut project, board) = board(|_| {});
    // A title card on the board, with no Huhu in it: left out, it is no error.
    let mut title = project.new_shot("title", 24);
    title.skip = true;
    let title_id = title.id;
    project.shots.push(Arc::new(title));
    Arc::make_mut(&mut project.storyboards[0]).put(Clip { shot: title_id, start: 96, in_point: 0, out_point: 24 }, false).unwrap();
    let first = project.shots[0].id;
    project.make_character(first, "Huhu").unwrap();
    let mut rig = (*project.shots[0]).clone();
    Arc::make_mut(rig.pegs.iter_mut().find(|peg| peg.name == "Body-P").unwrap()).transform.position = [5.0, 0.0];
    project.shots[0] = Arc::new(rig.clone());
    let shots: Vec<&Shot> = crate::game_shots(&project, board).into_iter().filter_map(|id| project.shot(id)).collect();
    assert_eq!(shots.len(), 2, "the title is not taken");
    assert_eq!(rig_shot(&project, &shots, "Huhu").id, first);
    assert_eq!(rig_shot(&project, &shots, "Body-P").id, first, "not a character of its own: the first shot");

    let made = export(&project, board, "Huhu", "huhu", &AtlasOptions::default()).unwrap();
    let body = made.package.bones.iter().find(|bone| bone.name == "Body-P").unwrap();
    assert_eq!(body.setup.position, [5.0, 0.0], "the rig shot's pose");
    let names: Vec<&str> = made.package.animations.iter().map(|animation| animation.name.as_str()).collect();
    assert_eq!(names, ["walk"], "the rig shot, on the board, is no animation");
    assert!(!made.warnings.iter().any(|problem| problem.message.contains("is keyed")));

    Arc::make_mut(rig.pegs.iter_mut().find(|peg| peg.name == "Body-P").unwrap()).animation.rotation.set(3, 10.0);
    project.shots[0] = Arc::new(rig.clone());
    let message = format!("the rig shot {} is keyed: its first frame is the setup pose", rig.name);
    assert!(said(&check(&project, board, "Huhu", crate::Cuts::Bake)).contains(&(Severity::Warning, message.as_str())));
}

/// Only the art layers the rig shot draws are in the atlas: the head's colour art wired alone,
/// its lines are left out of its picture. A shot that draws its lines is told so.
#[test]
fn the_art_layers_the_rig_shot_does_not_draw_are_left_out() {
    let (mut project, board) = board(|_| {});
    each_layer(&mut project, "Head", |shot, head| {
        let layer = Arc::make_mut(shot.layers.iter_mut().find(|layer| layer.id == head).unwrap());
        let mut drawing = iskra_drawing::Drawing::default();
        for (kind, rect) in [(ArtLayerKind::LineArt, iskra_drawing::Rect::new(0, 0, 40, 20)), (ArtLayerKind::ColourArt, iskra_drawing::Rect::new(0, 0, 10, 8))]
        {
            let Some(iskra_drawing::ArtLayer { content: iskra_drawing::ArtContent::Indexed(art), .. }) = drawing.layer_mut(kind) else { panic!() };
            art.paint(rect, &vec![1.0; (rect.width() * rect.height()) as usize], iskra_model::SwatchId(1));
        }
        layer.drawings[0].drawing = Arc::new(drawing);
    });
    let head_size = |project: &Project| {
        let made = export(project, board, "Huhu", "huhu", &AtlasOptions::default()).unwrap();
        let slot = made.package.slots.iter().position(|slot| slot.name == "Head").unwrap() as u32;
        let attachment = made.package.skins[0].attachments.iter().find(|attachment| attachment.slot == slot).unwrap();
        let region = &made.package.atlas.regions[attachment.region as usize];
        ((region.width, region.height), said(&made.warnings).into_iter().map(|(_, message)| message.to_string()).collect::<Vec<_>>())
    };
    let (whole, warnings) = head_size(&project);
    assert_eq!(whole, (40, 20));
    assert!(!warnings.iter().any(|message| message.contains("in the rig shot")), "{warnings:?}");

    // In the rig shot, the first, the head's colour art alone is wired.
    let rig = Arc::make_mut(&mut project.shots[0]);
    let head = rig.layers.iter().find(|layer| layer.name == "Head").unwrap().id;
    Arc::make_mut(rig.layers.iter_mut().find(|layer| layer.id == head).unwrap()).art_ports = true;
    let main = rig.main_composite().unwrap();
    let composite = Arc::make_mut(rig.composites.iter_mut().find(|composite| composite.id == main).unwrap());
    let at = composite.inputs.iter().position(|input| *input == Source::Layer(head)).unwrap();
    composite.inputs[at] = Source::Art(head, ArtLayerKind::ColourArt);
    let (colour, warnings) = head_size(&project);
    assert_eq!(colour, (10, 8), "the lines left out");
    let message = "Head draws its colour art, line art and overart here and its colour art in the rig shot: the game draws its drawings as the rig shot does";
    assert!(warnings.iter().any(|said| said == message), "{warnings:?}");
}
