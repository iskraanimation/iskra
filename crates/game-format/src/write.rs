//! A package into bytes.

use std::collections::HashMap;

use crate::wire::{put_f32, put_opt, put_varint};
use crate::{Curve, Error, Key, MAGIC, Package, Timeline, VERSION, check};

/// The package as a file. It is checked first, as the reader checks it, so what is written
/// reads back.
pub fn write(package: &Package) -> Result<Vec<u8>, Error> {
    check::check(package)?;
    let mut strings = Strings::default();
    let mut sections: Vec<([u8; 4], Vec<u8>)> = Vec::new();

    let mut body = Vec::new();
    put_varint(&mut body, count(package.bones.len())?);
    for bone in &package.bones {
        put_varint(&mut body, strings.index(&bone.name));
        put_opt(&mut body, bone.parent);
        let inherit = bone.inherit;
        body.push(u8::from(inherit.position) | u8::from(inherit.rotation) << 1 | u8::from(inherit.scale) << 2);
        let setup = &bone.setup;
        for value in [setup.position[0], setup.position[1], setup.rotation, setup.scale[0], setup.scale[1], setup.skew, setup.pivot[0], setup.pivot[1]] {
            put_f32(&mut body, value);
        }
    }
    sections.push((*b"BONE", body));

    let mut body = Vec::new();
    put_varint(&mut body, count(package.slots.len())?);
    for slot in &package.slots {
        put_varint(&mut body, strings.index(&slot.name));
        put_varint(&mut body, slot.bone);
        put_opt(&mut body, slot.attachment.as_deref().map(|name| strings.index(name)));
        for value in slot.colour {
            put_f32(&mut body, value);
        }
    }
    sections.push((*b"SLOT", body));

    let mut body = Vec::new();
    put_varint(&mut body, count(package.skins.len())?);
    for skin in &package.skins {
        put_varint(&mut body, strings.index(&skin.name));
        put_varint(&mut body, count(skin.attachments.len())?);
        for attachment in &skin.attachments {
            put_varint(&mut body, attachment.slot);
            put_varint(&mut body, strings.index(&attachment.name));
            put_varint(&mut body, attachment.region);
            for value in [attachment.position[0], attachment.position[1], attachment.size[0], attachment.size[1]] {
                put_f32(&mut body, value);
            }
        }
    }
    sections.push((*b"SKIN", body));

    let mut body = Vec::new();
    let atlas = &package.atlas;
    put_varint(&mut body, count(atlas.pages.len())?);
    for page in &atlas.pages {
        put_varint(&mut body, strings.index(&page.file));
        put_varint(&mut body, page.width);
        put_varint(&mut body, page.height);
        body.push(u8::from(page.premultiplied) | u8::from(page.linear) << 1 | u8::from(page.mipmaps) << 2);
    }
    put_varint(&mut body, count(atlas.regions.len())?);
    for region in &atlas.regions {
        for value in [region.page, region.x, region.y, region.width, region.height] {
            put_varint(&mut body, value);
        }
        body.push(u8::from(region.rotated));
    }
    sections.push((*b"ATLS", body));

    if !package.chains.is_empty() {
        let mut body = Vec::new();
        put_varint(&mut body, count(package.chains.len())?);
        for chain in &package.chains {
            put_varint(&mut body, strings.index(&chain.name));
            put_varint(&mut body, chain.bone);
            put_opt(&mut body, chain.start.map(|start| start.bone));
            if let Some(start) = chain.start {
                for value in start.bind {
                    put_f32(&mut body, value);
                }
            }
            for value in [chain.origin[0], chain.origin[1], chain.offset[0], chain.offset[1], chain.stiffness] {
                put_f32(&mut body, value);
            }
            body.push(u8::from(chain.start_on_top));
            put_varint(&mut body, count(chain.bones.len())?);
            for bone in &chain.bones {
                for value in [bone.rest_angle, bone.length, bone.turn, bone.stretch, bone.hold, bone.round, bone.fade, bone.pull, bone.crease] {
                    put_f32(&mut body, value);
                }
            }
            put_varint(&mut body, count(chain.slots.len())?);
            for &slot in &chain.slots {
                put_varint(&mut body, slot);
            }
            put_varint(&mut body, count(chain.followers.len())?);
            for follower in &chain.followers {
                put_varint(&mut body, follower.bone);
                put_opt(&mut body, follower.point);
                body.push(u8::from(follower.bends));
            }
        }
        sections.push((*b"WARP", body));
    }

    if !package.iks.is_empty() {
        let mut body = Vec::new();
        put_varint(&mut body, count(package.iks.len())?);
        for ik in &package.iks {
            put_varint(&mut body, ik.chain);
            body.push(u8::from(ik.on) | u8::from(ik.flip) << 1 | u8::from(ik.stretch) << 2);
            put_opt(&mut body, ik.point);
            put_opt(&mut body, ik.goal_bone);
            put_f32(&mut body, ik.goal[0]);
            put_f32(&mut body, ik.goal[1]);
        }
        sections.push((*b"IKCN", body));
    }

    if !package.events.is_empty() {
        let mut body = Vec::new();
        put_varint(&mut body, count(package.events.len())?);
        for event in &package.events {
            put_varint(&mut body, strings.index(&event.name));
            body.extend_from_slice(&event.int.to_le_bytes());
            put_f32(&mut body, event.float);
            put_varint(&mut body, strings.index(&event.string));
        }
        sections.push((*b"EVNT", body));
    }

    if !package.curves.is_empty() {
        let mut body = Vec::new();
        put_varint(&mut body, count(package.curves.len())?);
        for curve in &package.curves {
            put_varint(&mut body, strings.index(&curve.name));
            put_varint(&mut body, curve.bone);
            put_opt(&mut body, curve.start.map(|start| start.bone));
            if let Some(start) = curve.start {
                for value in start.bind {
                    put_f32(&mut body, value);
                }
            }
            put_opt(&mut body, curve.end);
            body.push(u8::from(curve.closed) | u8::from(curve.folds) << 1 | u8::from(curve.start_on_top) << 2);
            for value in [curve.offset[0], curve.offset[1], curve.stiffness, curve.ends[0], curve.ends[1]] {
                put_f32(&mut body, value);
            }
            put_varint(&mut body, count(curve.points.len())?);
            for point in &curve.points {
                for value in [point.at[0], point.at[1], point.moved[0], point.moved[1], point.reach, point.fade] {
                    put_f32(&mut body, value);
                }
                body.push(u8::from(point.handles.is_some()) | u8::from(point.posed) << 1);
                for handles in point.handles.iter().chain([&point.bent]) {
                    for value in [handles.into[0], handles.into[1], handles.out[0], handles.out[1]] {
                        put_f32(&mut body, value);
                    }
                }
            }
            put_varint(&mut body, count(curve.slots.len())?);
            for &slot in &curve.slots {
                put_varint(&mut body, slot);
            }
            put_varint(&mut body, count(curve.followers.len())?);
            for follower in &curve.followers {
                put_varint(&mut body, follower.bone);
                put_opt(&mut body, follower.point);
                body.push(u8::from(follower.bends));
            }
        }
        sections.push((*b"CURV", body));
    }

    if !package.clips.is_empty() {
        let mut body = Vec::new();
        put_varint(&mut body, count(package.clips.len())?);
        for clip in &package.clips {
            put_varint(&mut body, strings.index(&clip.name));
            body.push(u8::from(clip.inverted) | u8::from(clip.on) << 1);
            for slots in [&clip.cut, &clip.matte] {
                put_varint(&mut body, count(slots.len())?);
                for &slot in slots {
                    put_varint(&mut body, slot);
                }
            }
        }
        sections.push((*b"CLIP", body));
    }

    if let Some(mesh) = &package.mesh {
        let mut body = Vec::new();
        put_varint(&mut body, mesh.most);
        put_varint(&mut body, mesh.least);
        put_varint(&mut body, count(mesh.slots.len())?);
        for own in &mesh.slots {
            put_varint(&mut body, own.slot);
            put_varint(&mut body, own.most);
            put_varint(&mut body, own.least);
        }
        sections.push((*b"MESH", body));
    }

    if !package.mattes.is_empty() {
        let mut body = Vec::new();
        put_varint(&mut body, count(package.mattes.len())?);
        for matte in &package.mattes {
            put_varint(&mut body, matte.region);
            put_varint(&mut body, count(matte.points.len())?);
            for [x, y] in &matte.points {
                put_f32(&mut body, *x);
                put_f32(&mut body, *y);
            }
            put_varint(&mut body, count(matte.triangles.len())?);
            for triangle in &matte.triangles {
                for &point in triangle {
                    put_varint(&mut body, point);
                }
            }
        }
        sections.push((*b"MATT", body));
    }

    for animation in &package.animations {
        let mut body = Vec::new();
        put_varint(&mut body, strings.index(&animation.name));
        put_f32(&mut body, animation.duration);
        put_varint(&mut body, count(animation.timelines.len())?);
        for timeline in &animation.timelines {
            let mut line = Vec::new();
            let kind = match timeline {
                Timeline::Bone { bone, property, keys } => {
                    put_varint(&mut line, *bone);
                    line.push(*property as u8);
                    put_keys(&mut line, keys)?;
                    1
                }
                Timeline::Show { slot, keys } => {
                    put_varint(&mut line, *slot);
                    put_varint(&mut line, count(keys.len())?);
                    for key in keys {
                        put_f32(&mut line, key.time);
                        put_opt(&mut line, key.attachment.as_deref().map(|name| strings.index(name)));
                    }
                    2
                }
                Timeline::Order { keys } => {
                    put_varint(&mut line, count(keys.len())?);
                    for key in keys {
                        put_f32(&mut line, key.time);
                        match &key.order {
                            None => line.push(0),
                            Some(order) => {
                                line.push(1);
                                put_varint(&mut line, count(order.len())?);
                                for &slot in order {
                                    put_varint(&mut line, slot);
                                }
                            }
                        }
                    }
                    3
                }
                Timeline::Chain { chain, property, bone, keys } => {
                    put_varint(&mut line, *chain);
                    line.push(*property as u8);
                    put_varint(&mut line, *bone);
                    put_keys(&mut line, keys)?;
                    4
                }
                Timeline::Ik { ik, property, keys } => {
                    put_varint(&mut line, *ik);
                    line.push(*property as u8);
                    put_keys(&mut line, keys)?;
                    5
                }
                Timeline::Event { keys } => {
                    put_varint(&mut line, count(keys.len())?);
                    for key in keys {
                        put_f32(&mut line, key.time);
                        put_varint(&mut line, key.event);
                        line.push(u8::from(key.int.is_some()) | u8::from(key.float.is_some()) << 1 | u8::from(key.string.is_some()) << 2);
                        if let Some(int) = key.int {
                            line.extend_from_slice(&int.to_le_bytes());
                        }
                        if let Some(float) = key.float {
                            put_f32(&mut line, float);
                        }
                        if let Some(string) = &key.string {
                            put_varint(&mut line, strings.index(string));
                        }
                    }
                    6
                }
                Timeline::Curve { curve, property, point, keys } => {
                    put_varint(&mut line, *curve);
                    line.push(*property as u8);
                    put_varint(&mut line, *point);
                    put_keys(&mut line, keys)?;
                    7
                }
                Timeline::Clip { clip, keys } => {
                    put_varint(&mut line, *clip);
                    put_varint(&mut line, count(keys.len())?);
                    for key in keys {
                        put_f32(&mut line, key.time);
                        line.push(u8::from(key.on));
                    }
                    8
                }
            };
            body.push(kind);
            put_varint(&mut body, count(line.len())?);
            body.extend_from_slice(&line);
        }
        sections.push((*b"ANIM", body));
    }

    let mut table = Vec::new();
    put_varint(&mut table, count(strings.list.len())?);
    for string in &strings.list {
        put_varint(&mut table, count(string.len())?);
        table.extend_from_slice(string.as_bytes());
    }

    let mut out = Vec::new();
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&package.flags.to_le_bytes());
    put_f32(&mut out, package.frame_rate);
    for (tag, body) in std::iter::once((*b"STRS", table)).chain(sections) {
        out.extend_from_slice(&tag);
        out.extend_from_slice(&count(body.len())?.to_le_bytes());
        out.extend_from_slice(&body);
    }
    Ok(out)
}

fn put_keys(out: &mut Vec<u8>, keys: &[Key]) -> Result<(), Error> {
    put_varint(out, count(keys.len())?);
    for key in keys {
        put_f32(out, key.time);
        put_f32(out, key.value);
        put_curve(out, key.curve);
    }
    Ok(())
}

fn put_curve(out: &mut Vec<u8>, curve: Curve) {
    match curve {
        Curve::Linear => out.push(0),
        Curve::Held => out.push(1),
        Curve::Bezier(one, two) => {
            out.push(2);
            for value in [one[0], one[1], two[0], two[1]] {
                put_f32(out, value);
            }
        }
    }
}

fn count(len: usize) -> Result<u32, Error> {
    u32::try_from(len).map_err(|_| Error::Invalid(format!("{len} is more than a package can hold")))
}

/// Every string once, in the order first met.
#[derive(Default)]
struct Strings {
    list: Vec<String>,
    index: HashMap<String, u32>,
}

impl Strings {
    fn index(&mut self, string: &str) -> u32 {
        if let Some(&index) = self.index.get(string) {
            return index;
        }
        let index = self.list.len() as u32;
        self.list.push(string.to_owned());
        self.index.insert(string.to_owned(), index);
        index
    }
}
