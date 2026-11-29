use iskra_drawing::{ArtContent, ArtLayer, ArtLayerKind, Rect};
use iskra_game_format::{ShowKey, read, write};
use iskra_model::SwatchId;

use super::*;
use crate::animation::animation;
use crate::rig::rig;
use crate::rig::tests::huhu;

/// A drawing with a black box painted on its line art.
fn painted(rect: Rect) -> Arc<Drawing> {
    let mut drawing = Drawing::default();
    let Some(ArtLayer { content: ArtContent::Indexed(line), .. }) = drawing.layer_mut(ArtLayerKind::LineArt) else { panic!("no line art") };
    line.paint(rect, &vec![1.0; rect.width() as usize * rect.height() as usize], SwatchId(1));
    Arc::new(drawing)
}

/// Huhu with its body painted as a box, its head's first drawing and its night variant as the
/// same box, and the head's second drawing left empty.
fn painted_huhu() -> (Project, Shot) {
    let (project, mut shot) = huhu();
    for layer in &mut shot.layers {
        let layer = Arc::make_mut(layer);
        match layer.name.as_str() {
            "Body" => layer.drawings[0].drawing = painted(Rect::new(-20, -30, 20, 10)),
            "Head" => {
                layer.drawings[0].drawing = painted(Rect::new(-10, -10, 10, 10));
                layer.variants[0].drawing.drawing = painted(Rect::new(-10, -10, 10, 10));
            }
            _ => {}
        }
    }
    (project, shot)
}

#[test]
fn each_drawing_is_trimmed_packed_and_placed_in_its_bone() {
    let (project, shot) = painted_huhu();
    let rig = rig(&project, &shot, "Huhu").unwrap();
    let packed = atlas(&project, &shot, &rig, "huhu", &AtlasOptions::default()).unwrap();
    assert_eq!(packed.atlas.pages.iter().map(|page| page.file.as_str()).collect::<Vec<_>>(), ["huhu.png"]);
    // The head and its variant are alike: one region for both.
    assert_eq!(packed.atlas.regions.len(), 2);
    let body = shot.layers.iter().find(|layer| layer.name == "Body").unwrap();
    let head = shot.layers.iter().find(|layer| layer.name == "Head").unwrap();
    assert_eq!(packed.placed[&head.drawings[0].id].region, packed.placed[&head.variants[0].drawing.id].region);
    assert!(!packed.placed.contains_key(&head.drawings[1].id), "nothing is painted on it");

    // Two drawing pixels a unit: the body's box, from -20, -30, is 40 by 40 pixels.
    let place = packed.placed[&body.drawings[0].id];
    assert_eq!((place.position, place.size), ([-10.0, -15.0], [20.0, 20.0]));
    let region = packed.atlas.regions[place.region as usize];
    assert_eq!((region.width, region.height), (40, 40));
    let page = &packed.pages[region.page as usize];
    assert_eq!(page.pixel(region.x + 5, region.y + 5), [0, 0, 0, 255], "black, as swatch 1 is");

    // At half the size the pictures are half as large, and lie where they did.
    let half = atlas(&project, &shot, &rig, "huhu", &AtlasOptions { scale: 0.5, ..AtlasOptions::default() }).unwrap();
    let small = half.placed[&body.drawings[0].id];
    assert_eq!((small.position, small.size), (place.position, place.size));
    assert_eq!(half.atlas.regions[small.region as usize].width, 20);
}

#[test]
fn a_drawing_larger_than_a_page_is_an_error() {
    let (project, shot) = painted_huhu();
    let rig = rig(&project, &shot, "Huhu").unwrap();
    let options = AtlasOptions { pack: PackOptions { max_size: [32, 32], ..PackOptions::default() }, ..AtlasOptions::default() };
    let problems = atlas(&project, &shot, &rig, "huhu", &options).unwrap_err();
    assert_eq!(problems[0].message, "Body's drawing 1 is 40 by 40 pixels, larger than a page of 32 by 32");
}

#[test]
fn the_package_writes_and_reads_back_and_an_empty_drawing_shows_nothing() {
    let (project, shot) = painted_huhu();
    let rig = rig(&project, &shot, "Huhu").unwrap();
    let (walk, _) = animation(&project, &shot, &rig, "Huhu").unwrap();
    let packed = atlas(&project, &shot, &rig, "huhu", &AtlasOptions::default()).unwrap();
    let package = package(&project, &rig, vec![walk], &packed);
    assert_eq!(package.frame_rate, 24.0);
    assert_eq!(package.skins[0].attachments.iter().map(|a| (a.slot, a.name.as_str())).collect::<Vec<_>>(), [(0, "1"), (1, "1")]);

    // The head's second drawing, empty, shows nothing: its key is gone into the one after.
    let shows = package.animations[0].timelines.iter().find_map(|line| match line {
        Timeline::Show { slot: 1, keys } => Some(keys.clone()),
        _ => None,
    });
    assert_eq!(shows.unwrap(), [ShowKey { time: 0.0, attachment: Some("1".into()) }, ShowKey { time: 4.0 / 24.0, attachment: None }]);

    let bytes = write(&package).unwrap();
    assert_eq!(read(&bytes).unwrap(), package);
    let file = png(&packed.pages[0]);
    assert_eq!(&file[1..4], b"PNG");
}
