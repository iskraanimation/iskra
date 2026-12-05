//! A package made back into an Iskra shot, posed as one of its animations has it at a time,
//! so that Iskra's own deformers say what a runtime's port of them must make of the package
//! (ISKRA-RUNTIME §5, way 1): `fixtures/warp.txt` of `iskra-game-format`.
//!
//! Each bone is a peg, each slot a layer of one unit a pixel under its bone's peg, each chain
//! and curve a deformer, every value as the package has it at that time ([`value_at`]) and
//! held on frame 0, which is the frame the shot is asked about.

use std::sync::Arc;

use iskra_game_format::{ChainProperty, CurveProperty, IkProperty, Key, Package, Property, Timeline, value_at};
use iskra_model::{Affine, Bend, Deformer, DeformerId, Follow, Ik, Inherit, Knot, PegId, Point, Project, Role, Shot, Transform};

/// The id of the peg of bone `bone`, of chain `chain`'s deformer, of curve `curve`'s.
fn peg(bone: u32) -> PegId {
    PegId(1_000 + u64::from(bone))
}

fn chain(chain: usize) -> DeformerId {
    DeformerId(2_000 + chain as u64)
}

fn curve(curve: usize) -> DeformerId {
    DeformerId(3_000 + curve as u64)
}

/// Where the shot is posed: the setup, or an animation at a time in seconds.
#[derive(Clone, Copy, Debug)]
pub(crate) enum At {
    Setup,
    Animation(usize, f32),
}

/// `package` as an Iskra shot posed `at`; with `ik` false its IKs off whatever it says.
pub(crate) fn posed(package: &Package, at: At, ik: bool) -> Shot {
    let (timelines, time) = match at {
        At::Setup => (&[][..], 0.0),
        At::Animation(animation, time) => (&package.animations[animation].timelines[..], time),
    };
    let value = |keys: Option<&Vec<Key>>, setup: f32| f64::from(keys.and_then(|keys| value_at(keys, time)).unwrap_or(setup));
    let pair = |[x, y]: [f32; 2]| [f64::from(x), f64::from(y)];

    let mut project = Project::default();
    let mut shot = project.new_shot("posed", 1);
    for (index, bone) in package.bones.iter().enumerate() {
        let index = index as u32;
        let of = |property| {
            timelines.iter().find_map(|timeline| match timeline {
                Timeline::Bone { bone, property: p, keys } if *bone == index && *p == property => Some(keys),
                _ => None,
            })
        };
        let setup = bone.setup;
        let transform = Transform {
            position: [value(of(Property::X), setup.position[0]), value(of(Property::Y), setup.position[1])],
            rotation: value(of(Property::Rotation), setup.rotation),
            scale: [value(of(Property::ScaleX), setup.scale[0]), value(of(Property::ScaleY), setup.scale[1])],
            skew: value(of(Property::Skew), setup.skew),
            pivot: pair(setup.pivot),
            ..Transform::default()
        };
        let inherit = Inherit { position: bone.inherit.position, rotation: bone.inherit.rotation, scale: bone.inherit.scale };
        let follows = package
            .chains
            .iter()
            .enumerate()
            .flat_map(|(at, made)| made.followers.iter().map(move |follower| (chain(at), follower)))
            .chain(package.curves.iter().enumerate().flat_map(|(at, made)| made.followers.iter().map(move |follower| (curve(at), follower))))
            .find(|(_, follower)| follower.bone == index)
            .map(|(deformer, follower)| Follow { deformer, point: follower.point.map(|point| point as usize), bends: follower.bends });
        shot.pegs.push(Arc::new(iskra_model::Peg {
            id: peg(index),
            name: bone.name.clone(),
            parent: bone.parent.map(peg),
            transform,
            animation: Default::default(),
            template: None,
            follows,
            inherit,
            matches: Default::default(),
        }));
    }

    for (index, slot) in package.slots.iter().enumerate() {
        let index = index as u32;
        let mut layer = project.new_layer(&slot.name, Role::Animation);
        layer.parent = Some(peg(slot.bone));
        layer.density = 1.0;
        let chained = package.chains.iter().position(|made| made.slots.contains(&index)).map(chain);
        layer.deformer = chained.or(package.curves.iter().position(|made| made.slots.contains(&index)).map(curve));
        shot.layers.push(Arc::new(layer));
    }

    for (index, made) in package.chains.iter().enumerate() {
        let of = |property, bone: u32| {
            timelines.iter().find_map(|timeline| match timeline {
                Timeline::Chain { chain, property: p, bone: b, keys } if *chain == index as u32 && *p == property && *b == bone => Some(keys),
                _ => None,
            })
        };
        let bones = made
            .bones
            .iter()
            .enumerate()
            .map(|(at, bone)| iskra_model::Bone {
                turn: value(of(ChainProperty::Turn, at as u32), bone.turn),
                stretch: value(of(ChainProperty::Stretch, at as u32), bone.stretch),
                hold: f64::from(bone.hold),
                round: f64::from(bone.round),
                fade: f64::from(bone.fade),
                pull: f64::from(bone.pull),
                crease: f64::from(bone.crease),
                ..iskra_model::Bone::at_rest(f64::from(bone.rest_angle), f64::from(bone.length))
            })
            .collect();
        let mut deformer = Deformer::new(chain(index), made.name.clone(), pair(made.origin), bones);
        deformer.offset = [value(of(ChainProperty::OffsetX, 0), made.offset[0]), value(of(ChainProperty::OffsetY, 0), made.offset[1])];
        deformer.stiffness = f64::from(made.stiffness);
        deformer.start_on_top = made.start_on_top;
        (deformer.start_peg, deformer.start_bind) = start(made.start);
        deformer.ik = package.iks.iter().enumerate().find(|(_, reach)| reach.chain == index as u32).map(|(at, reach)| {
            let of = |property| {
                timelines.iter().find_map(|timeline| match timeline {
                    Timeline::Ik { ik, property: p, keys } if *ik == at as u32 && *p == property => Some(keys),
                    _ => None,
                })
            };
            Ik {
                on: ik && value(of(IkProperty::On), if reach.on { 1.0 } else { 0.0 }) >= 0.5,
                point: reach.point.map(|point| point as usize),
                goal: [value(of(IkProperty::GoalX), reach.goal[0]), value(of(IkProperty::GoalY), reach.goal[1])],
                peg: reach.goal_bone.map(peg),
                flip: reach.flip,
                stretch: reach.stretch,
                ..Ik::default()
            }
        });
        shot.deformers.push(Arc::new(deformer));
    }

    for (index, made) in package.curves.iter().enumerate() {
        let of = |property, point: u32| {
            timelines.iter().find_map(|timeline| match timeline {
                Timeline::Curve { curve, property: p, point: n, keys } if *curve == index as u32 && *p == property && *n == point => Some(keys),
                _ => None,
            })
        };
        let spine = made
            .points
            .iter()
            .enumerate()
            .map(|(at, point)| {
                let n = at as u32;
                let bent = Bend {
                    into: [value(of(CurveProperty::IntoX, n), point.bent.into[0]), value(of(CurveProperty::IntoY, n), point.bent.into[1])],
                    out: [value(of(CurveProperty::OutX, n), point.bent.out[0]), value(of(CurveProperty::OutY, n), point.bent.out[1])],
                };
                let mut knot = Knot {
                    moved: [value(of(CurveProperty::PointX, n), point.moved[0]), value(of(CurveProperty::PointY, n), point.moved[1])],
                    reach: f64::from(point.reach),
                    fade: f64::from(point.fade),
                    bend: point.handles.map(|handles| Bend { into: pair(handles.into), out: pair(handles.out) }),
                    bent,
                    ..Knot::at_rest(pair(point.at))
                };
                // Posed handles are posed though they are at their rest now: a key says so.
                if point.posed {
                    knot.bends_into.set(0, bent.into);
                    knot.bends_out.set(0, bent.out);
                }
                knot
            })
            .collect();
        let mut deformer = Deformer {
            spine,
            closed: made.closed,
            folds: made.folds,
            start_on_top: made.start_on_top,
            ..Deformer::curve(curve(index), made.name.clone(), &[])
        };
        deformer.offset = [value(of(CurveProperty::OffsetX, 0), made.offset[0]), value(of(CurveProperty::OffsetY, 0), made.offset[1])];
        deformer.stiffness = f64::from(made.stiffness);
        deformer.ends = pair(made.ends);
        (deformer.start_peg, deformer.start_bind) = start(made.start);
        deformer.end_peg = made.end.map(peg);
        shot.deformers.push(Arc::new(deformer));
    }
    shot
}

fn start(start: Option<iskra_game_format::ChainStart>) -> (Option<PegId>, Option<Affine>) {
    match start {
        Some(start) => (Some(peg(start.bone)), Some(Affine { m: start.bind.map(f64::from) })),
        None => (None, None),
    }
}

/// What a runtime's port must make of `package` `at`, as text: each bone's world; each
/// chain's turns and stretches (after its IK) and joints, each curve's points and its line,
/// in the deformer's space; a grid of 5 by 5 points over each bent slot's setup attachment,
/// in the slot's bone's space, and where the warp puts them; each follower's carry (what
/// comes between its parent's world and its own transform) and world. Values printed by
/// `{:?}`, so each is the f64 Iskra has.
pub(crate) fn describe(package: &Package, at: At, ik: bool) -> String {
    let shot = posed(package, at, ik);
    let mut text = String::new();
    let point = |at: Point| format!("[{:?}, {:?}]", at.x, at.y);
    let points = |all: &[Point]| all.iter().map(|at| point(*at)).collect::<Vec<_>>().join(" ");
    for (index, bone) in package.bones.iter().enumerate() {
        text += &format!("bone {index} {} world {:?}\n", bone.name, shot.world(Some(peg(index as u32)), 0).m);
    }
    for (index, made) in package.chains.iter().enumerate() {
        let posed = shot.chain(chain(index), 0).unwrap();
        let turns = posed.posed(0).iter().map(|(turn, stretch)| format!("[{turn:?}, {stretch:?}]")).collect::<Vec<_>>().join(" ");
        text += &format!("chain {index} {} turn and stretch {turns}\n", made.name);
        text += &format!("chain {index} {} joints {}\n", made.name, points(&posed.joints(Some(0))));
    }
    for (index, made) in package.curves.iter().enumerate() {
        let posed = shot.chain(curve(index), 0).unwrap();
        text += &format!("curve {index} {} points {}\n", made.name, points(&posed.joints(Some(0))));
        text += &format!("curve {index} {} line at rest {}\n", made.name, points(&posed.line(None)));
        text += &format!("curve {index} {} line {}\n", made.name, points(&posed.line(Some(0))));
    }
    for (index, layer) in shot.layers.iter().enumerate() {
        let Some(warp) = shot.warp_of(layer, 0) else { continue };
        let slot = &package.slots[index];
        let Some(attachment) =
            slot.attachment.as_ref().and_then(|name| package.skins.first()?.attachments.iter().find(|found| found.slot == index as u32 && found.name == *name))
        else {
            continue;
        };
        let grid = |[x, y]: [f64; 2], [width, height]: [f64; 2]| {
            let mut text = String::new();
            for row in 0..5 {
                for column in 0..5 {
                    let from = Point::new(x + width * f64::from(column) / 4.0, y + height * f64::from(row) / 4.0);
                    text += &format!("  {} -> {}\n", point(from), point(warp.apply(from)));
                }
            }
            text
        };
        text += &format!("slot {index} {} attachment {} world {:?}\n", slot.name, attachment.name, shot.layer_world(layer, 0).m);
        text += &grid(attachment.position.map(f64::from), attachment.size.map(f64::from));
        // And about the deformer, where it bends what lies there: its line at rest, or its
        // joints, with 10 units about them.
        if let Some(deformer) = layer.deformer.and_then(|id| shot.deformer(id)) {
            let rest = if deformer.is_curve() { deformer.line(None) } else { deformer.joints(None) };
            let (low, high) = rest.iter().fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |(low, high), at| {
                ([low[0].min(at.x), low[1].min(at.y)], [high[0].max(at.x), high[1].max(at.y)])
            });
            let (from, size) = ([low[0] - 10.0, low[1] - 10.0], [high[0] - low[0] + 20.0, high[1] - low[1] + 20.0]);
            text += &format!("slot {index} {} about {} at rest, from {from:?} by {size:?}\n", slot.name, deformer.name);
            text += &grid(from, size);
        }
    }
    for (index, bone) in package.bones.iter().enumerate() {
        let peg = shot.pegs[index].clone();
        if peg.follows.is_none() {
            continue;
        }
        text += &format!("follower bone {index} {} carried {:?} world {:?}\n", bone.name, shot.followed(&peg, 0).m, shot.world(Some(peg.id), 0).m);
    }
    text
}

/// Which part of what `package`'s chains and curves bend is on top where it folds, as text:
/// for each bent slot, the 5 by 5 grid of [`describe`] over its setup attachment, and the
/// other over its deformer at rest, with `Warp::order` at each point, less for the one on
/// top. It is of the rest alone, the same in every pose.
pub(crate) fn describe_folds(package: &Package) -> String {
    let shot = posed(package, At::Setup, true);
    let mut text = String::new();
    for (index, layer) in shot.layers.iter().enumerate() {
        let (Some(warp), Some(deformer)) = (shot.warp_of(layer, 0), layer.deformer.and_then(|id| shot.deformer(id))) else { continue };
        let slot = &package.slots[index];
        let on_top = if deformer.start_on_top { "start" } else { "end" };
        text += &format!(
            "slot {index} {} bent by {}, its {on_top} on top
",
            slot.name, deformer.name
        );
        let grid = |[x, y]: [f64; 2], [width, height]: [f64; 2]| {
            let mut text = String::new();
            for row in 0..5 {
                for column in 0..5 {
                    let at = Point::new(x + width * f64::from(column) / 4.0, y + height * f64::from(row) / 4.0);
                    text += &format!("  [{:?}, {:?}] order {:?}\n", at.x, at.y, warp.order(at));
                }
            }
            text
        };
        let attachment =
            slot.attachment.as_ref().and_then(|name| package.skins.first()?.attachments.iter().find(|found| found.slot == index as u32 && found.name == *name));
        if let Some(attachment) = attachment {
            text += &format!("  attachment {}\n", attachment.name);
            text += &grid(attachment.position.map(f64::from), attachment.size.map(f64::from));
        }
        let rest = if deformer.is_curve() { deformer.line(None) } else { deformer.joints(None) };
        let (low, high) = rest.iter().fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |(low, high), at| {
            ([low[0].min(at.x), low[1].min(at.y)], [high[0].max(at.x), high[1].max(at.y)])
        });
        let (from, size) = ([low[0] - 10.0, low[1] - 10.0], [high[0] - low[0] + 20.0, high[1] - low[1] + 20.0]);
        text += &format!("  about {} at rest, from {from:?} by {size:?}\n", deformer.name);
        text += &grid(from, size);
    }
    text
}

#[cfg(test)]
mod tests;
