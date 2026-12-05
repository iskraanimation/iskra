//! Round trips, and the files a reader refuses.

use crate::*;

/// A character with something in every section: a body and a head, two drawings of the head
/// and a night skin of one, a walk.
fn huhu() -> Package {
    let bone = |name: &str, parent, y| Bone {
        name: name.into(),
        parent,
        inherit: Inherit::default(),
        setup: Transform { position: [0.0, y], pivot: [0.0, 10.0], ..Transform::default() },
    };
    let slot = |name: &str, bone, attachment: &str| Slot { name: name.into(), bone, attachment: Some(attachment.into()), colour: [1.0; 4] };
    let attachment = |slot, name: &str, region| Attachment { slot, name: name.into(), region, position: [-20.0, -40.0], size: [40.0, 40.0] };
    let walk = Animation {
        name: "walk".into(),
        duration: 1.0,
        timelines: vec![
            Timeline::Bone {
                bone: 1,
                property: Property::Rotation,
                keys: vec![
                    Key { time: 0.0, value: -5.0, curve: Curve::Bezier([0.2, -5.0], [0.3, 5.0]) },
                    Key { time: 0.5, value: 5.0, curve: Curve::Linear },
                    Key { time: 1.0, value: -5.0, curve: Curve::Held },
                ],
            },
            Timeline::Show { slot: 1, keys: vec![ShowKey { time: 0.0, attachment: Some("head open".into()) }, ShowKey { time: 0.25, attachment: None }] },
            Timeline::Order { keys: vec![OrderKey { time: 0.0, order: Some(vec![1, 0]) }, OrderKey { time: 0.5, order: None }] },
        ],
    };
    Package {
        frame_rate: 24.0,
        flags: 0,
        bones: vec![bone("root", None, 0.0), Bone { inherit: Inherit { position: true, rotation: false, scale: true }, ..bone("head", Some(0), -60.0) }],
        slots: vec![slot("body", 0, "body"), slot("head", 1, "head")],
        skins: vec![
            Skin { name: "default".into(), attachments: vec![attachment(0, "body", 0), attachment(1, "head", 1), attachment(1, "head open", 2)] },
            Skin { name: "night".into(), attachments: vec![attachment(1, "head", 3)] },
        ],
        atlas: Atlas {
            pages: vec![
                Page { file: "huhu.png".into(), width: 128, height: 64, premultiplied: false, linear: true, mipmaps: false },
                Page { file: "huhu_2.png".into(), width: 64, height: 64, premultiplied: true, linear: false, mipmaps: true },
            ],
            regions: vec![
                Region { page: 0, x: 0, y: 0, width: 40, height: 40, rotated: false },
                Region { page: 0, x: 42, y: 0, width: 60, height: 40, rotated: true },
                Region { page: 1, x: 0, y: 0, width: 40, height: 40, rotated: false },
                Region { page: 1, x: 0, y: 24, width: 40, height: 40, rotated: false },
            ],
        },
        animations: vec![walk, Animation { name: "idle".into(), duration: 0.0, timelines: vec![] }],
        ..Package::default()
    }
}

/// An arm bent by a chain of two bones, which an IK turns to reach a hand bone, a bone riding
/// the elbow, a hand riding the end that bends the drawing on it, and a wave that keys all of
/// it and fires two events.
fn arm() -> Package {
    let mut package = huhu();
    let bone = |name: &str, parent| Bone { name: name.into(), parent, inherit: Inherit::default(), setup: Transform::default() };
    let hand = Bone { setup: Transform { position: [2.0, -3.0], rotation: 15.0, ..Transform::default() }, ..bone("hand", Some(0)) };
    package.bones.extend([hand, bone("elbow", Some(0))]);
    // Over the forearm's end, on the hand bone, which is turned and moved from the chain's
    // space: the chain bends it through the hand, taken into the chain's space and back.
    package.slots.push(Slot { name: "hand".into(), bone: 2, attachment: Some("hand".into()), colour: [1.0; 4] });
    package.skins[0].attachments.push(Attachment { slot: 2, name: "hand".into(), region: 0, position: [5.0, 35.0], size: [30.0, 40.0] });
    package.animations[0].timelines[2] =
        Timeline::Order { keys: vec![OrderKey { time: 0.0, order: Some(vec![1, 0, 2]) }, OrderKey { time: 0.5, order: None }] };
    let key = |time, value, curve| Key { time, value, curve };
    package.chains = vec![Chain {
        name: "arm".into(),
        bone: 0,
        start: Some(ChainStart { bone: 1, bind: [1.0, 0.0, 0.0, 1.0, 0.0, -60.0] }),
        origin: [10.0, 20.0],
        offset: [0.0, 0.0],
        stiffness: 4.0,
        start_on_top: false,
        bones: vec![
            ChainBone { rest_angle: 90.0, length: 30.0, ..ChainBone::default() },
            ChainBone { rest_angle: -10.0, length: 25.0, turn: 5.0, round: 6.0, fade: 12.0, pull: 0.4, crease: 0.5, ..ChainBone::default() },
        ],
        slots: vec![0],
        followers: vec![Follower { bone: 3, point: Some(1), bends: false }, Follower { bone: 2, point: None, bends: true }],
    }];
    package.iks = vec![Ik { chain: 0, on: true, flip: true, stretch: false, point: None, goal_bone: None, goal: [40.0, 60.0] }];
    package.events = vec![
        Event { name: "footstep".into(), int: 1, float: 0.5, string: "dust".into() },
        Event { name: "hit".into(), int: -3, float: 0.0, string: String::new() },
    ];
    package.animations[0].timelines.extend([
        Timeline::Chain { chain: 0, property: ChainProperty::Turn, bone: 1, keys: vec![key(0.0, 5.0, Curve::Linear), key(0.5, 40.0, Curve::Linear)] },
        Timeline::Chain {
            chain: 0,
            property: ChainProperty::OffsetY,
            bone: 0,
            keys: vec![key(0.0, 0.0, Curve::Bezier([0.1, 0.0], [0.2, 3.0])), key(0.5, 3.0, Curve::Linear)],
        },
        Timeline::Ik { ik: 0, property: IkProperty::On, keys: vec![key(0.0, 1.0, Curve::Held), key(0.75, 0.0, Curve::Held)] },
        Timeline::Ik { ik: 0, property: IkProperty::GoalX, keys: vec![key(0.0, 40.0, Curve::Linear), key(0.75, 20.0, Curve::Linear)] },
        Timeline::Event {
            keys: vec![
                EventKey { time: 0.25, event: 0, int: None, float: None, string: None },
                EventKey { time: 0.5, event: 1, int: Some(7), float: Some(-1.5), string: Some("left".into()) },
            ],
        },
    ]);
    package
}

/// A leg bent by a curve of three points whose first goes with the head bone, its middle one
/// with handles of its own that a kick poses, and a foot riding its last point.
fn curve() -> Package {
    let mut package = huhu();
    package.bones.push(Bone { name: "foot".into(), parent: Some(0), inherit: Inherit::default(), setup: Transform::default() });
    let key = |time, value, curve| Key { time, value, curve };
    let point = |x, y| CurvePoint { at: [x, y], ..CurvePoint::default() };
    package.curves = vec![CurveDeformer {
        name: "leg".into(),
        bone: 0,
        start: Some(ChainStart { bone: 1, bind: [1.0, 0.0, 0.0, 1.0, 0.0, -60.0] }),
        end: None,
        closed: false,
        folds: false,
        start_on_top: true,
        offset: [0.0, 2.0],
        stiffness: 4.0,
        ends: [3.0, 5.0],
        points: vec![
            CurvePoint { reach: 8.0, fade: 16.0, ..point(0.0, 0.0) },
            CurvePoint {
                moved: [1.0, 0.0],
                handles: Some(Handles { into: [-4.0, -6.0], out: [4.0, 6.0] }),
                posed: true,
                bent: Handles { into: [0.0, -1.0], out: [0.0, 1.0] },
                ..point(5.0, 20.0)
            },
            point(0.0, 40.0),
        ],
        slots: vec![0],
        followers: vec![Follower { bone: 2, point: None, bends: false }],
    }];
    package.animations[0].timelines.extend([
        Timeline::Curve { curve: 0, property: CurveProperty::PointX, point: 1, keys: vec![key(0.0, 1.0, Curve::Linear), key(0.5, 12.0, Curve::Linear)] },
        Timeline::Curve { curve: 0, property: CurveProperty::OffsetY, point: 0, keys: vec![key(0.0, 2.0, Curve::Held)] },
        Timeline::Curve {
            curve: 0,
            property: CurveProperty::IntoX,
            point: 1,
            keys: vec![key(0.0, 0.0, Curve::Bezier([0.1, 0.0], [0.2, 2.0])), key(0.5, 2.0, Curve::Linear)],
        },
    ]);
    package
}

/// Three chains an IK each, for the runtime's IK as Iskra solves it: a leg of three bones
/// reaching for a target bone that the walk takes out of its reach, which it stretches to;
/// a tail of three whose IK reaches its second joint, the bones after going as their own
/// turns say, its goal keyed; and an antenna of one bone reaching a goal of its own. A foot
/// rides the leg's end.
fn ik() -> Package {
    let mut package = huhu();
    let bone =
        |name: &str, position| Bone { name: name.into(), parent: Some(0), inherit: Inherit::default(), setup: Transform { position, ..Transform::default() } };
    package.bones.extend([bone("target", [10.0, 40.0]), bone("foot", [0.0, 0.0])]);
    let key = |time, value, curve| Key { time, value, curve };
    let link = |rest_angle, length| ChainBone { rest_angle, length, ..ChainBone::default() };
    let chain = |name: &str, bone, origin, bones, slots| Chain {
        name: String::from(name),
        bone,
        start: None,
        origin,
        offset: [0.0, 0.0],
        stiffness: 4.0,
        start_on_top: false,
        bones,
        slots,
        followers: vec![],
    };
    package.chains = vec![
        Chain {
            followers: vec![Follower { bone: 3, point: None, bends: false }],
            ..chain("leg", 0, [0.0, 0.0], vec![link(90.0, 20.0), link(0.0, 20.0), ChainBone { turn: -10.0, ..link(0.0, 20.0) }], vec![0])
        },
        Chain {
            start_on_top: true,
            ..chain("tail", 1, [-10.0, -10.0], vec![link(0.0, 15.0), link(20.0, 15.0), ChainBone { turn: 30.0, ..link(20.0, 10.0) }], vec![1])
        },
        chain("antenna", 0, [0.0, -50.0], vec![link(-90.0, 20.0)], vec![]),
    ];
    package.iks = vec![
        Ik { chain: 0, on: true, flip: false, stretch: true, point: None, goal_bone: Some(2), goal: [0.0, 0.0] },
        Ik { chain: 1, on: true, flip: true, stretch: false, point: Some(2), goal_bone: None, goal: [5.0, -25.0] },
        Ik { chain: 2, on: true, flip: false, stretch: false, point: None, goal_bone: None, goal: [15.0, -60.0] },
    ];
    package.animations[0].timelines.extend([
        Timeline::Bone { bone: 2, property: Property::X, keys: vec![key(0.0, 10.0, Curve::Linear), key(0.5, 70.0, Curve::Linear)] },
        Timeline::Ik { ik: 1, property: IkProperty::GoalY, keys: vec![key(0.0, -25.0, Curve::Linear), key(0.5, -5.0, Curve::Linear)] },
    ]);
    package
}

/// The head drawn only where the body is, the cutter switched off half way through the walk.
fn clip() -> Package {
    let mut package = huhu();
    package.clips = vec![Clip { name: "head-matte".into(), inverted: true, on: true, cut: vec![1], matte: vec![0] }];
    package.animations[0].timelines.push(Timeline::Clip { clip: 0, keys: vec![ClipKey { time: 0.0, on: true }, ClipKey { time: 0.5, on: false }] });
    package.mattes = vec![ring()];
    // Grids of at most 12 cells of at least 6 pixels, but the head's of 32 of 2.
    package.mesh = Some(Mesh { most: 12, least: 6, slots: vec![SlotMesh { slot: 1, most: 32, least: 2 }] });
    package
}

/// The matte shape of region 0, which slot 0 (the cutter's matte) shows: a square of 16
/// pixels from (8, 8) with a hole of 4 in its middle, in eight triangles round it.
fn ring() -> Matte {
    let points = vec![[8.0, 8.0], [24.0, 8.0], [24.0, 24.0], [8.0, 24.0], [14.0, 14.0], [18.0, 14.0], [18.0, 18.0], [14.0, 18.0]];
    let mut triangles = Vec::new();
    for side in 0..4u32 {
        let (outer, inner) = ([side, (side + 1) % 4], [4 + side, 4 + (side + 1) % 4]);
        triangles.push([outer[0], inner[1], outer[1]]);
        triangles.push([outer[0], inner[0], inner[1]]);
    }
    Matte { region: 0, points, triangles }
}

/// A grid with no cells or cells of no size, or of a slot that is not there or twice, is
/// refused; without one there is no `MESH`.
#[test]
fn grids_that_are_not_whole_are_refused() {
    let whole = clip();
    let broken = |change: &dyn Fn(&mut Mesh), why: &str| {
        let mut package = whole.clone();
        change(package.mesh.as_mut().unwrap());
        let said = check(&package).unwrap_err().to_string();
        assert!(said.contains(why), "{said} for {why}");
    };
    broken(&|mesh| mesh.most = 0, "neither may be 0");
    broken(&|mesh| mesh.least = 0, "neither may be 0");
    broken(&|mesh| mesh.slots[0].slot = 9, "no such slot");
    broken(&|mesh| mesh.slots.push(mesh.slots[0]), "two grids of slot 1");
    broken(&|mesh| mesh.slots[0].least = 0, "nor their size");
    let bytes = write(&whole).unwrap();
    assert!(sections(&bytes).iter().any(|(tag, ..)| tag == b"MESH"));
    let mut none = whole.clone();
    none.mesh = None;
    assert!(!sections(&write(&none).unwrap()).iter().any(|(tag, ..)| tag == b"MESH"));
    assert_eq!(read(&write(&none).unwrap()).unwrap(), none);
}

/// What makes the matte shapes whole, each broken in turn.
#[test]
fn matte_shapes_that_are_not_whole_are_refused() {
    let whole = clip();
    check(&whole).unwrap();
    let broken = |change: &dyn Fn(&mut Package), why: &str| {
        let mut package = whole.clone();
        change(&mut package);
        let said = check(&package).unwrap_err().to_string();
        assert!(said.contains(why), "{said} for {why}");
        assert!(write(&package).is_err());
    };
    broken(&|p| p.mattes[0].region = 9, "no region 9");
    broken(&|p| p.mattes.push(ring()), "two of matte shape");
    broken(&|p| p.mattes[0].region = 1, "no matte slot shows it");
    broken(&|p| p.mattes[0].points[0] = [-1.0, 8.0], "is not in it");
    broken(&|p| p.mattes[0].points[0] = [f32::NAN, 8.0], "is not in it");
    broken(&|p| p.mattes[0].triangles[0][2] = 8, "has a point it does not have");
    broken(&|p| p.mattes[0].triangles[0].swap(1, 2), "turns clockwise");
    broken(&|p| p.mattes[0].triangles[0] = [0, 0, 1], "is flat");
    broken(&|p| p.mattes[0].points[1] = [26.0, 8.0], "longer than 16");
    broken(&|p| p.clips.clear(), "no cutter");
    // Region 0 is attached to slot 2 too in the curve's package; a second region of the
    // matte slot, without its shape.
    broken(&|p| p.skins[1].attachments.push(Attachment { slot: 0, name: "body".into(), region: 2, position: [0.0; 2], size: [1.0; 2] }), "region 2 is a matte");
    // No triangles is a matte of nothing; and no shapes at all is the stencil's package.
    let mut empty = whole.clone();
    empty.mattes[0].triangles.clear();
    assert_eq!(read(&write(&empty).unwrap()).unwrap(), empty);
    let mut stencil = whole.clone();
    stencil.mattes.clear();
    assert!(!sections(&write(&stencil).unwrap()).iter().any(|(tag, ..)| tag == b"MATT"));
}

#[test]
fn curves_and_cutters_read_back() {
    for (package, tag) in [(curve(), b"CURV"), (clip(), b"CLIP"), (clip(), b"MATT")] {
        let bytes = write(&package).unwrap();
        assert_eq!(read(&bytes).unwrap(), package);
        assert!(sections(&bytes).iter().any(|(found, ..)| found == tag));
    }
}

/// A curve that folds its tight bends, its start on top: its flags read back as written. So
/// does a chain's start on top.
#[test]
fn a_curve_that_folds_reads_back() {
    let mut curved = curve();
    curved.curves[0].folds = true;
    curved.curves[0].start_on_top = false;
    assert_eq!(read(&write(&curved).unwrap()).unwrap(), curved);
    let mut armed = arm();
    armed.chains[0].start_on_top = true;
    assert_eq!(read(&write(&armed).unwrap()).unwrap(), armed);
}

#[test]
fn a_package_reads_back_as_written() {
    let package = huhu();
    let bytes = write(&package).unwrap();
    assert_eq!(&bytes[..4], b"ISKR");
    assert_eq!(read(&bytes).unwrap(), package);
}

#[test]
fn iks_of_every_kind_read_back() {
    let package = ik();
    assert_eq!(read(&write(&package).unwrap()).unwrap(), package);
}

#[test]
fn chains_iks_and_events_read_back() {
    let package = arm();
    let bytes = write(&package).unwrap();
    assert_eq!(read(&bytes).unwrap(), package);
    let tags: Vec<[u8; 4]> = sections(&bytes).iter().map(|(tag, ..)| *tag).collect();
    assert!([b"WARP", b"IKCN", b"EVNT"].iter().all(|tag| tags.contains(tag)));
}

#[test]
fn a_package_with_no_chains_iks_or_events_has_no_sections_of_them() {
    let tags: Vec<[u8; 4]> = sections(&write(&huhu()).unwrap()).iter().map(|(tag, ..)| *tag).collect();
    assert_eq!(tags, [*b"STRS", *b"BONE", *b"SLOT", *b"SKIN", *b"ATLS", *b"ANIM", *b"ANIM"]);
}

#[test]
fn an_empty_package_reads_back() {
    let package = Package { frame_rate: 30.0, ..Package::default() };
    assert_eq!(read(&write(&package).unwrap()).unwrap(), package);
}

#[test]
fn each_name_is_written_once() {
    let bytes = write(&huhu()).unwrap();
    let count = |needle: &[u8]| bytes.windows(needle.len()).filter(|window| *window == needle).count();
    // "head" is a bone's, a slot's and an attachment's name.
    assert_eq!(count(b"head"), 2, "\"head\" and \"head open\"");
}

/// The bytes of the header and of each section: (tag, start of body, end of body).
fn sections(bytes: &[u8]) -> Vec<([u8; 4], usize, usize)> {
    let mut at = 12;
    let mut out = Vec::new();
    while at < bytes.len() {
        let tag = bytes[at..at + 4].try_into().unwrap();
        let length = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().unwrap()) as usize;
        out.push((tag, at + 8, at + 8 + length));
        at += 8 + length;
    }
    out
}

#[test]
fn a_section_not_known_is_skipped() {
    let package = huhu();
    let mut bytes = write(&package).unwrap();
    let (_, _, strings_end) = sections(&bytes)[0];
    let unknown = [b"XTRA".as_slice(), &3u32.to_le_bytes(), &[1, 2, 3]].concat();
    bytes.splice(strings_end..strings_end, unknown);
    assert_eq!(read(&bytes).unwrap(), package);
}

#[test]
fn a_timeline_not_known_is_skipped() {
    let mut package = huhu();
    package.animations[0].timelines.truncate(1);
    let mut bytes = write(&package).unwrap();
    let (tag, start, end) = *sections(&bytes).iter().find(|(tag, ..)| tag == b"ANIM").unwrap();
    assert_eq!(&tag, b"ANIM");
    // Name, duration, then the count of timelines: one, made two by a kind 9 of two bytes.
    let count = start + 1 + 4;
    assert_eq!(bytes[count], 1);
    bytes[count] = 2;
    bytes.splice(end..end, [9, 2, 0xaa, 0xbb]);
    let length = (end - start + 4) as u32;
    bytes[start - 4..start].copy_from_slice(&length.to_le_bytes());
    assert_eq!(read(&bytes).unwrap(), package);
}

#[test]
fn another_version_is_refused() {
    let mut bytes = write(&huhu()).unwrap();
    bytes[4..6].copy_from_slice(&(VERSION + 1).to_le_bytes());
    assert_eq!(read(&bytes), Err(Error::Version(VERSION + 1)));
    assert_eq!(read(b"PNG\x0d"), Err(Error::NotAPackage));
    assert_eq!(read(b""), Err(Error::NotAPackage));
}

#[test]
fn a_file_cut_inside_a_section_is_refused() {
    for package in [huhu(), arm(), curve(), clip(), ik()] {
        let bytes = write(&package).unwrap();
        // Cut between two sections, the file is a smaller package, and may well be whole.
        let between: Vec<usize> = sections(&bytes).iter().map(|&(_, start, _)| start - 8).collect();
        for len in (4..bytes.len()).filter(|len| !between.contains(len)) {
            assert!(read(&bytes[..len]).is_err(), "cut at {len} of {}", bytes.len());
        }
    }
}

#[test]
fn bytes_changed_at_random_never_panic() {
    for bytes in [huhu(), arm(), curve(), clip(), ik()].iter().map(|package| write(package).unwrap()) {
        let mut seed: u32 = 1;
        for _ in 0..20_000 {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let mut broken = bytes.clone();
            let at = 6 + seed as usize % (broken.len() - 6);
            broken[at] = (seed >> 24) as u8;
            let _ = read(&broken);
        }
    }
}

#[test]
fn a_broken_package_is_not_written() {
    let refused = |change: fn(&mut Package)| {
        let mut package = huhu();
        change(&mut package);
        assert!(matches!(write(&package), Err(Error::Invalid(_))));
    };
    refused(|p| p.bones[0].parent = Some(1));
    refused(|p| p.bones[1].name = "root".into());
    refused(|p| p.slots[0].bone = 2);
    refused(|p| p.slots[0].attachment = Some("head".into()));
    refused(|p| p.skins[1].attachments[0].name = "hat".into());
    refused(|p| p.skins[0].attachments[0].region = 9);
    refused(|p| p.atlas.regions[1].x = 100);
    refused(|p| p.atlas.regions[0].page = 2);
    refused(|p| p.animations[1].name = "walk".into());
    refused(|p| p.animations[1].duration = f32::NAN);
    refused(|p| {
        let Timeline::Bone { keys, .. } = &mut p.animations[0].timelines[0] else { unreachable!() };
        keys[2].time = 0.25;
    });
    refused(|p| p.animations[0].timelines[2] = Timeline::Order { keys: vec![OrderKey { time: 0.0, order: Some(vec![0, 0]) }] });
    refused(|p| {
        let line = p.animations[0].timelines[0].clone();
        p.animations[0].timelines.push(line);
    });
    refused(|p| p.animations[0].timelines[1] = Timeline::Show { slot: 0, keys: vec![ShowKey { time: 0.0, attachment: Some("head".into()) }] });

    let refused = |change: fn(&mut Package)| {
        let mut package = arm();
        change(&mut package);
        assert!(matches!(write(&package), Err(Error::Invalid(_))));
    };
    refused(|p| p.chains[0].bone = 9);
    refused(|p| p.chains[0].start = Some(ChainStart { bone: 9, bind: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] }));
    refused(|p| p.chains[0].bones.clear());
    refused(|p| p.chains[0].slots = vec![5]);
    refused(|p| p.chains[0].slots = vec![0, 0]);
    refused(|p| p.chains[0].followers[0].point = Some(3));
    refused(|p| p.chains[0].followers[1].bone = 3);
    refused(|p| {
        let mut other = p.chains[0].clone();
        other.slots.clear();
        other.followers.clear();
        p.chains.push(other);
    });
    refused(|p| p.iks[0].chain = 1);
    refused(|p| p.iks.push(p.iks[0]));
    refused(|p| p.iks[0].point = Some(3));
    refused(|p| p.iks[0].goal_bone = Some(4));
    refused(|p| p.events[1].name = "footstep".into());
    refused(|p| p.animations[0].timelines[3] = Timeline::Chain { chain: 0, property: ChainProperty::Turn, bone: 2, keys: vec![] });
    refused(|p| p.animations[0].timelines[4] = Timeline::Chain { chain: 0, property: ChainProperty::OffsetY, bone: 1, keys: vec![] });
    refused(|p| p.animations[0].timelines[4] = Timeline::Chain { chain: 1, property: ChainProperty::OffsetY, bone: 0, keys: vec![] });
    refused(|p| {
        let line = p.animations[0].timelines[3].clone();
        p.animations[0].timelines.push(line);
    });
    refused(|p| {
        let Timeline::Ik { keys, .. } = &mut p.animations[0].timelines[5] else { unreachable!() };
        keys[0].curve = Curve::Linear;
    });
    refused(|p| {
        let Timeline::Ik { keys, .. } = &mut p.animations[0].timelines[5] else { unreachable!() };
        keys[1].value = 0.5;
    });
    refused(|p| p.animations[0].timelines[6] = Timeline::Ik { ik: 1, property: IkProperty::GoalX, keys: vec![] });
    refused(|p| {
        let Timeline::Event { keys } = &mut p.animations[0].timelines[7] else { unreachable!() };
        keys[1].event = 2;
    });
    refused(|p| {
        let Timeline::Event { keys } = &mut p.animations[0].timelines[7] else { unreachable!() };
        keys[1].time = 0.1;
    });
    refused(|p| p.animations[1].timelines = vec![Timeline::Event { keys: vec![] }, Timeline::Event { keys: vec![] }]);

    let refused = |change: fn(&mut Package)| {
        let mut package = curve();
        change(&mut package);
        assert!(matches!(write(&package), Err(Error::Invalid(_))));
    };
    refused(|p| p.curves[0].bone = 9);
    refused(|p| p.curves[0].end = Some(9));
    refused(|p| p.curves[0].points.truncate(1));
    refused(|p| {
        p.curves[0].points.truncate(2);
        p.curves[0].closed = true;
    });
    refused(|p| p.curves[0].slots = vec![5]);
    refused(|p| p.curves[0].followers[0].point = Some(3));
    refused(|p| p.curves[0].followers[0].bone = 9);
    refused(|p| {
        let mut other = p.curves[0].clone();
        other.name = "arm".into();
        other.followers.clear();
        p.curves.push(other);
    });
    refused(|p| p.curves.push(p.curves[0].clone()));
    refused(|p| p.animations[0].timelines[3] = Timeline::Curve { curve: 0, property: CurveProperty::PointY, point: 3, keys: vec![] });
    refused(|p| p.animations[0].timelines[4] = Timeline::Curve { curve: 0, property: CurveProperty::OffsetY, point: 1, keys: vec![] });
    refused(|p| p.animations[0].timelines[4] = Timeline::Curve { curve: 1, property: CurveProperty::OffsetY, point: 0, keys: vec![] });
    refused(|p| {
        let line = p.animations[0].timelines[3].clone();
        p.animations[0].timelines.push(line);
    });

    let refused = |change: fn(&mut Package)| {
        let mut package = clip();
        change(&mut package);
        assert!(matches!(write(&package), Err(Error::Invalid(_))));
    };
    refused(|p| p.clips[0].cut.clear());
    refused(|p| p.clips[0].matte = vec![2]);
    refused(|p| p.clips[0].matte = vec![1]);
    refused(|p| p.clips[0].cut = vec![1, 1]);
    refused(|p| p.clips.push(p.clips[0].clone()));
    refused(|p| p.animations[0].timelines[3] = Timeline::Clip { clip: 1, keys: vec![] });
    refused(|p| {
        let Timeline::Clip { keys, .. } = &mut p.animations[0].timelines[3] else { unreachable!() };
        keys[1].time = -1.0;
    });
    refused(|p| {
        let line = p.animations[0].timelines[3].clone();
        p.animations[0].timelines.push(line);
    });
}

/// The files in `fixtures/`, which the runtimes' readers are held to: `huhu.iskrt`, the
/// package of [`huhu`] as written; `huhu.txt`, what it holds; `huhu-curve.txt`, what
/// [`value_at`] makes of the walk's rotation at times along it; `arm.iskrt` and `arm.txt`,
/// the same of [`arm`], with chains, an IK and events; `curve.iskrt`, `curve.txt`,
/// `clip.iskrt`, `clip.txt`, `ik.iskrt` and `ik.txt` the same of [`curve`], [`clip`] and
/// [`ik`]. They must be what this
/// version writes: `ISKRA_WRITE_FIXTURES=1 cargo test -p iskra-game-format` writes them anew,
/// as the format changes. `warp.txt` beside them, what Iskra's deformers make of `arm.iskrt`
/// and `curve.iskrt`, is `iskra-game-export`'s, which writes it the same way.
#[test]
fn the_fixtures_are_what_this_version_writes() {
    let package = huhu();
    let Timeline::Bone { keys, .. } = &package.animations[0].timelines[0] else { unreachable!() };
    let mut curve = String::from("# time value: value_at of the walk's rotation (bone 1), times in seconds\n");
    for step in -2..=42 {
        let time = step as f32 / 40.0;
        curve += &format!("{time} {}\n", value_at(keys, time).unwrap());
    }
    let (arm, bent, clip, reach) = (arm(), self::curve(), clip(), ik());
    let files = [
        ("huhu.iskrt", write(&package).unwrap()),
        ("huhu.txt", format!("{package:#?}\n").into_bytes()),
        ("huhu-curve.txt", curve.into_bytes()),
        ("arm.iskrt", write(&arm).unwrap()),
        ("arm.txt", format!("{arm:#?}\n").into_bytes()),
        ("curve.iskrt", write(&bent).unwrap()),
        ("curve.txt", format!("{bent:#?}\n").into_bytes()),
        ("clip.iskrt", write(&clip).unwrap()),
        ("clip.txt", format!("{clip:#?}\n").into_bytes()),
        ("ik.iskrt", write(&reach).unwrap()),
        ("ik.txt", format!("{reach:#?}\n").into_bytes()),
    ];
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    for (name, bytes) in files {
        let path = folder.join(name);
        if std::env::var_os("ISKRA_WRITE_FIXTURES").is_some() {
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(&path, &bytes).unwrap();
        }
        let kept = std::fs::read(&path).unwrap_or_default();
        assert!(kept == bytes, "fixtures/{name} is not what this version writes: ISKRA_WRITE_FIXTURES=1 writes it anew");
    }
}
