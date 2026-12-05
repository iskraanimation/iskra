//! What makes a package whole, checked by the writer before it writes and by the reader after
//! it reads, so a runtime can index without checking again.

use std::collections::HashSet;

use crate::{Curve, Error, IkProperty, Package, Timeline};

/// Whether `package` is whole, as the writer and the reader have it: an [`Error::Invalid`]
/// naming the first thing that is not.
pub fn check(package: &Package) -> Result<(), Error> {
    let fail = |what: String| Err(Error::Invalid(what));

    once("bone", package.bones.iter().map(|bone| bone.name.as_str()))?;
    for (index, bone) in package.bones.iter().enumerate() {
        if bone.parent.is_some_and(|parent| parent as usize >= index) {
            return fail(format!("bone {}: its parent is not an earlier bone", bone.name));
        }
    }

    once("slot", package.slots.iter().map(|slot| slot.name.as_str()))?;
    for slot in &package.slots {
        if slot.bone as usize >= package.bones.len() {
            return fail(format!("slot {}: no bone {}", slot.name, slot.bone));
        }
    }

    once("skin", package.skins.iter().map(|skin| skin.name.as_str()))?;
    let mut default = HashSet::new();
    for (index, skin) in package.skins.iter().enumerate() {
        let mut mine = HashSet::new();
        for attachment in &skin.attachments {
            let place = format!("skin {}, attachment {}", skin.name, attachment.name);
            if attachment.slot as usize >= package.slots.len() {
                return fail(format!("{place}: no slot {}", attachment.slot));
            }
            if attachment.region as usize >= package.atlas.regions.len() {
                return fail(format!("{place}: no region {}", attachment.region));
            }
            let key = (attachment.slot, attachment.name.as_str());
            if !mine.insert(key) {
                return fail(format!("{place}: twice in one slot"));
            }
            if index > 0 && !default.contains(&key) {
                return fail(format!("{place}: not in the default skin"));
            }
        }
        if index == 0 {
            default = mine;
        }
    }
    let shown = |slot: u32, name: &Option<String>| name.as_deref().is_none_or(|name| default.contains(&(slot, name)));
    for (index, slot) in package.slots.iter().enumerate() {
        if !shown(index as u32, &slot.attachment) {
            return fail(format!("slot {}: its attachment is not in the default skin", slot.name));
        }
    }

    let atlas = &package.atlas;
    for (index, region) in atlas.regions.iter().enumerate() {
        let Some(page) = atlas.pages.get(region.page as usize) else {
            return fail(format!("region {index}: no page {}", region.page));
        };
        let (width, height) = if region.rotated { (region.height, region.width) } else { (region.width, region.height) };
        let right = u64::from(region.x) + u64::from(width);
        let bottom = u64::from(region.y) + u64::from(height);
        if right > u64::from(page.width) || bottom > u64::from(page.height) {
            return fail(format!("region {index}: off its page"));
        }
    }

    once("chain", package.chains.iter().map(|chain| chain.name.as_str()))?;
    let mut bent = HashSet::new();
    let mut riding = HashSet::new();
    for chain in &package.chains {
        let name = &chain.name;
        let bones = package.bones.len();
        if chain.bone as usize >= bones || chain.start.is_some_and(|start| start.bone as usize >= bones) {
            return fail(format!("chain {name}: a bone that is not in the package"));
        }
        if chain.bones.is_empty() {
            return fail(format!("chain {name}: no bones"));
        }
        for &slot in &chain.slots {
            if slot as usize >= package.slots.len() {
                return fail(format!("chain {name}: no slot {slot}"));
            }
            if !bent.insert(slot) {
                return fail(format!("chain {name}: slot {slot} bent by two chains"));
            }
        }
        for follower in &chain.followers {
            if follower.bone as usize >= bones {
                return fail(format!("chain {name}: no bone {} to follow it", follower.bone));
            }
            if follower.point.is_some_and(|point| point as usize > chain.bones.len()) {
                return fail(format!("chain {name}: no joint {:?}", follower.point));
            }
            if !riding.insert(follower.bone) {
                return fail(format!("chain {name}: bone {} follows two joints", follower.bone));
            }
        }
    }
    once("curve", package.curves.iter().map(|curve| curve.name.as_str()))?;
    for curve in &package.curves {
        let name = &curve.name;
        let bones = package.bones.len();
        let outside = |bone: Option<u32>| bone.is_some_and(|bone| bone as usize >= bones);
        if curve.bone as usize >= bones || outside(curve.start.map(|start| start.bone)) || outside(curve.end) {
            return fail(format!("curve {name}: a bone that is not in the package"));
        }
        if curve.points.len() < if curve.closed { 3 } else { 2 } {
            return fail(format!("curve {name}: too few points"));
        }
        for &slot in &curve.slots {
            if slot as usize >= package.slots.len() {
                return fail(format!("curve {name}: no slot {slot}"));
            }
            if !bent.insert(slot) {
                return fail(format!("curve {name}: slot {slot} bent by two deformers"));
            }
        }
        for follower in &curve.followers {
            if follower.bone as usize >= bones {
                return fail(format!("curve {name}: no bone {} to follow it", follower.bone));
            }
            if follower.point.is_some_and(|point| point as usize >= curve.points.len()) {
                return fail(format!("curve {name}: no point {:?}", follower.point));
            }
            if !riding.insert(follower.bone) {
                return fail(format!("curve {name}: bone {} follows two points", follower.bone));
            }
        }
    }
    once("cutter", package.clips.iter().map(|clip| clip.name.as_str()))?;
    for clip in &package.clips {
        let name = &clip.name;
        if clip.cut.is_empty() || clip.matte.is_empty() {
            return fail(format!("cutter {name}: nothing to cut, or nothing to cut by"));
        }
        if let Some(slot) = clip.cut.iter().chain(&clip.matte).find(|slot| **slot as usize >= package.slots.len()) {
            return fail(format!("cutter {name}: no slot {slot}"));
        }
        if let Some(slot) = clip.cut.iter().find(|slot| clip.matte.contains(slot)) {
            return fail(format!("cutter {name}: slot {slot} cut by itself"));
        }
        let mut seen = HashSet::new();
        if clip.cut.iter().chain(&clip.matte).any(|slot| !seen.insert(*slot)) {
            return fail(format!("cutter {name}: a slot twice"));
        }
    }
    if !package.mattes.is_empty() {
        mattes(package)?;
    }
    if let Some(mesh) = &package.mesh {
        if mesh.most == 0 || mesh.least == 0 {
            return fail(format!("the grid of {} cells of {} pixels: neither may be 0", mesh.most, mesh.least));
        }
        let mut seen = HashSet::new();
        for own in &mesh.slots {
            if own.slot as usize >= package.slots.len() {
                return fail(format!("the grid of slot {}: no such slot", own.slot));
            }
            if !seen.insert(own.slot) {
                return fail(format!("two grids of slot {}", own.slot));
            }
            if own.most == 0 || own.least == 0 {
                return fail(format!("the grid of slot {}: neither its cells nor their size may be 0", own.slot));
            }
        }
    }
    let mut reaching = HashSet::new();
    for (index, ik) in package.iks.iter().enumerate() {
        let Some(chain) = package.chains.get(ik.chain as usize) else {
            return fail(format!("IK {index}: no chain {}", ik.chain));
        };
        if !reaching.insert(ik.chain) {
            return fail(format!("chain {}: two IKs", chain.name));
        }
        if ik.point.is_some_and(|point| point as usize > chain.bones.len()) {
            return fail(format!("IK {index}: no joint {:?} of chain {}", ik.point, chain.name));
        }
        if ik.goal_bone.is_some_and(|bone| bone as usize >= package.bones.len()) {
            return fail(format!("IK {index}: a goal bone that is not in the package"));
        }
    }
    once("event", package.events.iter().map(|event| event.name.as_str()))?;

    once("animation", package.animations.iter().map(|animation| animation.name.as_str()))?;
    for animation in &package.animations {
        let name = &animation.name;
        if !(animation.duration.is_finite() && animation.duration >= 0.0) {
            return fail(format!("animation {name}: a duration of {}", animation.duration));
        }
        let mut orders = 0;
        let mut fired = 0;
        let mut animated = HashSet::new();
        for timeline in &animation.timelines {
            let times: Vec<f32> = match timeline {
                Timeline::Bone { bone, property, keys } => {
                    if *bone as usize >= package.bones.len() {
                        return fail(format!("animation {name}: no bone {bone}"));
                    }
                    if !animated.insert((0, *bone, *property as u32)) {
                        return fail(format!("animation {name}: two timelines of bone {bone}'s {property:?}"));
                    }
                    keys.iter().map(|key| key.time).collect()
                }
                Timeline::Show { slot, keys } => {
                    if *slot as usize >= package.slots.len() {
                        return fail(format!("animation {name}: no slot {slot}"));
                    }
                    if !animated.insert((1, *slot, 0)) {
                        return fail(format!("animation {name}: two timelines of slot {slot}'s drawings"));
                    }
                    if let Some(key) = keys.iter().find(|key| !shown(*slot, &key.attachment)) {
                        return fail(format!("animation {name}: slot {slot} shows {:?}, not in the default skin", key.attachment));
                    }
                    keys.iter().map(|key| key.time).collect()
                }
                Timeline::Order { keys } => {
                    orders += 1;
                    for order in keys.iter().filter_map(|key| key.order.as_ref()) {
                        let mut sorted = order.clone();
                        sorted.sort_unstable();
                        if !sorted.iter().copied().eq(0..package.slots.len() as u32) {
                            return fail(format!("animation {name}: a draw order that is not every slot once"));
                        }
                    }
                    keys.iter().map(|key| key.time).collect()
                }
                Timeline::Chain { chain, property, bone, keys } => {
                    let Some(of) = package.chains.get(*chain as usize) else {
                        return fail(format!("animation {name}: no chain {chain}"));
                    };
                    let fits = if property.of_a_bone() { (*bone as usize) < of.bones.len() } else { *bone == 0 };
                    if !fits {
                        return fail(format!("animation {name}: chain {}'s {property:?} of bone {bone}", of.name));
                    }
                    if !animated.insert((2, *chain, *bone * 4 + *property as u32)) {
                        return fail(format!("animation {name}: two timelines of chain {}'s {property:?} of bone {bone}", of.name));
                    }
                    keys.iter().map(|key| key.time).collect()
                }
                Timeline::Ik { ik, property, keys } => {
                    if *ik as usize >= package.iks.len() {
                        return fail(format!("animation {name}: no IK {ik}"));
                    }
                    if !animated.insert((3, *ik, *property as u32)) {
                        return fail(format!("animation {name}: two timelines of IK {ik}'s {property:?}"));
                    }
                    if *property == IkProperty::On && keys.iter().any(|key| !(key.value == 0.0 || key.value == 1.0) || key.curve != Curve::Held) {
                        return fail(format!("animation {name}: IK {ik} switched by a key not held at 0 or 1"));
                    }
                    keys.iter().map(|key| key.time).collect()
                }
                Timeline::Curve { curve, property, point, keys } => {
                    let Some(of) = package.curves.get(*curve as usize) else {
                        return fail(format!("animation {name}: no curve {curve}"));
                    };
                    let fits = if property.of_a_point() { (*point as usize) < of.points.len() } else { *point == 0 };
                    if !fits {
                        return fail(format!("animation {name}: curve {}'s {property:?} of point {point}", of.name));
                    }
                    if !animated.insert((4, *curve, *point * 8 + *property as u32)) {
                        return fail(format!("animation {name}: two timelines of curve {}'s {property:?} of point {point}", of.name));
                    }
                    keys.iter().map(|key| key.time).collect()
                }
                Timeline::Clip { clip, keys } => {
                    if *clip as usize >= package.clips.len() {
                        return fail(format!("animation {name}: no cutter {clip}"));
                    }
                    if !animated.insert((5, *clip, 0)) {
                        return fail(format!("animation {name}: two timelines of cutter {clip}"));
                    }
                    keys.iter().map(|key| key.time).collect()
                }
                Timeline::Event { keys } => {
                    fired += 1;
                    if let Some(key) = keys.iter().find(|key| key.event as usize >= package.events.len()) {
                        return fail(format!("animation {name}: no event {}", key.event));
                    }
                    keys.iter().map(|key| key.time).collect()
                }
            };
            if times.iter().any(|time| !time.is_finite()) || times.windows(2).any(|pair| pair[1] < pair[0]) {
                return fail(format!("animation {name}: keys out of time order"));
            }
        }
        if orders > 1 {
            return fail(format!("animation {name}: two draw order timelines"));
        }
        if fired > 1 {
            return fail(format!("animation {name}: two event timelines"));
        }
    }
    Ok(())
}

/// The matte shapes: one for each region a matte slot shows, and none of another, each whole
/// and in its region, its triangles turning counter-clockwise on screen and none flat.
fn mattes(package: &Package) -> Result<(), Error> {
    let fail = |what: String| Err(Error::Invalid(what));
    if package.clips.is_empty() {
        return fail("matte shapes and no cutter".into());
    }
    let matte_slots: HashSet<u32> = package.clips.iter().flat_map(|clip| clip.matte.iter().copied()).collect();
    let needed: HashSet<u32> =
        package.skins.iter().flat_map(|skin| &skin.attachments).filter(|attachment| matte_slots.contains(&attachment.slot)).map(|a| a.region).collect();
    let mut shaped = HashSet::new();
    for matte in &package.mattes {
        let Some(region) = package.atlas.regions.get(matte.region as usize) else {
            return fail(format!("matte shape: no region {}", matte.region));
        };
        let place = format!("matte shape of region {}", matte.region);
        if !shaped.insert(matte.region) {
            return fail(format!("two of {place}"));
        }
        if !needed.contains(&matte.region) {
            return fail(format!("{place}: no matte slot shows it"));
        }
        let (width, height) = (region.width as f32, region.height as f32);
        let inside = |[x, y]: [f32; 2]| x.is_finite() && y.is_finite() && (0.0..=width).contains(&x) && (0.0..=height).contains(&y);
        if let Some(point) = matte.points.iter().find(|point| !inside(**point)) {
            return fail(format!("{place}: the point {point:?} is not in it"));
        }
        for triangle in &matte.triangles {
            let Some([a, b, c]) =
                triangle.iter().map(|at| matte.points.get(*at as usize).copied()).collect::<Option<Vec<_>>>().map(|got| [got[0], got[1], got[2]])
            else {
                return fail(format!("{place}: the triangle {triangle:?} has a point it does not have"));
            };
            let turn = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            if turn.is_nan() || turn >= 0.0 {
                return fail(format!("{place}: the triangle {triangle:?} is flat or turns clockwise"));
            }
            // A little past the longest, for what rounding to f32 leaves.
            let long = |p: [f32; 2], q: [f32; 2]| (p[0] - q[0]).hypot(p[1] - q[1]) > crate::MATTE_EDGE + 1e-3;
            if long(a, b) || long(b, c) || long(c, a) {
                return fail(format!("{place}: the triangle {triangle:?} has an edge longer than {}", crate::MATTE_EDGE));
            }
        }
    }
    let mut missing: Vec<u32> = needed.difference(&shaped).copied().collect();
    missing.sort_unstable();
    if let Some(region) = missing.first() {
        return fail(format!("region {region} is a matte and has no shape"));
    }
    Ok(())
}

/// Every name of a kind once: the runtime finds them by name.
fn once<'a>(kind: &str, names: impl Iterator<Item = &'a str>) -> Result<(), Error> {
    let mut seen = HashSet::new();
    for name in names {
        if !seen.insert(name) {
            return Err(Error::Invalid(format!("two of {kind} {name}")));
        }
    }
    Ok(())
}
