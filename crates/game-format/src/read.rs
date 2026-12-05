//! Bytes into a package.

use crate::wire::Cursor;
use crate::{
    Animation, Atlas, Attachment, Bone, Chain, ChainBone, ChainProperty, ChainStart, Clip, ClipKey, Curve, CurveDeformer, CurvePoint, CurveProperty, Error,
    Event, EventKey, Follower, Handles, Ik, IkProperty, Inherit, Key, MAGIC, Matte, Mesh, OrderKey, Package, Page, Property, Region, ShowKey, Skin, Slot,
    SlotMesh, Timeline, Transform, VERSION, check,
};

/// A package from its file's bytes. What is read is checked, as the writer checks it: indices
/// in range, names once, keys in time order.
pub fn read(bytes: &[u8]) -> Result<Package, Error> {
    let mut file = Cursor::new(bytes, "the header");
    if file.take(4).map_err(|_| Error::NotAPackage)? != MAGIC {
        return Err(Error::NotAPackage);
    }
    let version = file.u16()?;
    if version != VERSION {
        return Err(Error::Version(version));
    }
    let mut package = Package { flags: file.u16()?, frame_rate: file.f32()?, ..Package::default() };

    let mut strings: Option<Vec<String>> = None;
    let mut seen: Vec<[u8; 4]> = Vec::new();
    while !file.is_empty() {
        file.what = "a section's header";
        let tag: [u8; 4] = file.take(4)?.try_into().unwrap();
        let length = file.u32()? as usize;
        file.what = "a section";
        let body = file.take(length)?;
        let known = [*b"STRS", *b"BONE", *b"SLOT", *b"SKIN", *b"ATLS", *b"WARP", *b"IKCN", *b"EVNT", *b"CURV", *b"CLIP", *b"MATT", *b"MESH"];
        if known.contains(&tag) {
            if seen.contains(&tag) {
                return Err(Error::Invalid(format!("two {} sections", String::from_utf8_lossy(&tag))));
            }
            seen.push(tag);
        }
        if tag == *b"STRS" {
            strings = Some(read_strings(&mut Cursor::new(body, "STRS"))?);
            continue;
        }
        if !known.contains(&tag) && tag != *b"ANIM" {
            continue;
        }
        let strings = strings.as_deref().ok_or_else(|| Error::Invalid("a section before the string table".into()))?;
        let what = match &tag {
            b"BONE" => "BONE",
            b"SLOT" => "SLOT",
            b"SKIN" => "SKIN",
            b"ATLS" => "ATLS",
            b"WARP" => "WARP",
            b"IKCN" => "IKCN",
            b"EVNT" => "EVNT",
            b"CURV" => "CURV",
            b"CLIP" => "CLIP",
            b"MATT" => "MATT",
            b"MESH" => "MESH",
            _ => "ANIM",
        };
        let mut section = Section { cursor: Cursor::new(body, what), strings };
        match &tag {
            b"BONE" => package.bones = section.bones()?,
            b"SLOT" => package.slots = section.slots()?,
            b"SKIN" => package.skins = section.skins()?,
            b"ATLS" => package.atlas = section.atlas()?,
            b"WARP" => package.chains = section.chains()?,
            b"IKCN" => package.iks = section.iks()?,
            b"EVNT" => package.events = section.events()?,
            b"CURV" => package.curves = section.curves()?,
            b"CLIP" => package.clips = section.clips()?,
            b"MATT" => package.mattes = section.mattes()?,
            b"MESH" => package.mesh = Some(section.mesh()?),
            _ => package.animations.push(section.animation()?),
        }
        if !section.cursor.is_empty() {
            return Err(section.cursor.invalid("bytes left over at its end"));
        }
    }
    check::check(&package)?;
    Ok(package)
}

fn read_strings(cursor: &mut Cursor) -> Result<Vec<String>, Error> {
    let count = cursor.count(1)?;
    let mut strings = Vec::with_capacity(count);
    for _ in 0..count {
        let len = cursor.count(1)?;
        let bytes = cursor.take(len)?;
        strings.push(String::from_utf8(bytes.to_vec()).map_err(|_| cursor.invalid("a string not in UTF-8"))?);
    }
    if !cursor.is_empty() {
        return Err(cursor.invalid("bytes left over at its end"));
    }
    Ok(strings)
}

struct Section<'a> {
    cursor: Cursor<'a>,
    strings: &'a [String],
}

impl Section<'_> {
    fn string(&mut self) -> Result<String, Error> {
        let index = self.cursor.varint()? as usize;
        self.strings.get(index).cloned().ok_or_else(|| self.cursor.invalid("a string not in the table"))
    }

    fn opt_string(&mut self) -> Result<Option<String>, Error> {
        match self.cursor.opt()? {
            None => Ok(None),
            Some(index) => self.strings.get(index as usize).cloned().map(Some).ok_or_else(|| self.cursor.invalid("a string not in the table")),
        }
    }

    fn f32s<const N: usize>(&mut self) -> Result<[f32; N], Error> {
        let mut values = [0.0; N];
        for value in &mut values {
            *value = self.cursor.f32()?;
        }
        Ok(values)
    }

    fn bones(&mut self) -> Result<Vec<Bone>, Error> {
        let count = self.cursor.count(35)?;
        (0..count)
            .map(|_| {
                let name = self.string()?;
                let parent = self.cursor.opt()?;
                let bits = self.cursor.u8()?;
                let inherit = Inherit { position: bits & 1 != 0, rotation: bits & 2 != 0, scale: bits & 4 != 0 };
                let [x, y, rotation, sx, sy, skew, px, py] = self.f32s()?;
                let setup = Transform { position: [x, y], rotation, scale: [sx, sy], skew, pivot: [px, py] };
                Ok(Bone { name, parent, inherit, setup })
            })
            .collect()
    }

    fn slots(&mut self) -> Result<Vec<Slot>, Error> {
        let count = self.cursor.count(19)?;
        (0..count)
            .map(|_| {
                let name = self.string()?;
                let bone = self.cursor.varint()?;
                let attachment = self.opt_string()?;
                Ok(Slot { name, bone, attachment, colour: self.f32s()? })
            })
            .collect()
    }

    fn skins(&mut self) -> Result<Vec<Skin>, Error> {
        let count = self.cursor.count(2)?;
        (0..count)
            .map(|_| {
                let name = self.string()?;
                let count = self.cursor.count(19)?;
                let attachments = (0..count)
                    .map(|_| {
                        let slot = self.cursor.varint()?;
                        let name = self.string()?;
                        let region = self.cursor.varint()?;
                        let [x, y, width, height] = self.f32s()?;
                        Ok(Attachment { slot, name, region, position: [x, y], size: [width, height] })
                    })
                    .collect::<Result<_, Error>>()?;
                Ok(Skin { name, attachments })
            })
            .collect()
    }

    fn atlas(&mut self) -> Result<Atlas, Error> {
        let count = self.cursor.count(4)?;
        let pages = (0..count)
            .map(|_| {
                let file = self.string()?;
                let width = self.cursor.varint()?;
                let height = self.cursor.varint()?;
                let bits = self.cursor.u8()?;
                Ok(Page { file, width, height, premultiplied: bits & 1 != 0, linear: bits & 2 != 0, mipmaps: bits & 4 != 0 })
            })
            .collect::<Result<_, Error>>()?;
        let count = self.cursor.count(6)?;
        let regions = (0..count)
            .map(|_| {
                let c = &mut self.cursor;
                let (page, x, y, width, height) = (c.varint()?, c.varint()?, c.varint()?, c.varint()?, c.varint()?);
                let rotated = match c.u8()? {
                    0 => false,
                    1 => true,
                    _ => return Err(c.invalid("a region turned neither 0 nor 1")),
                };
                Ok(Region { page, x, y, width, height, rotated })
            })
            .collect::<Result<_, Error>>()?;
        Ok(Atlas { pages, regions })
    }

    fn animation(&mut self) -> Result<Animation, Error> {
        let name = self.string()?;
        let duration = self.cursor.f32()?;
        let count = self.cursor.count(2)?;
        let mut timelines = Vec::with_capacity(count);
        for _ in 0..count {
            let kind = self.cursor.u8()?;
            let length = self.cursor.varint()? as usize;
            let body = self.cursor.take(length)?;
            let mut line = Section { cursor: Cursor::new(body, "a timeline"), strings: self.strings };
            let timeline = match kind {
                1 => line.bone_timeline()?,
                2 => line.show_timeline()?,
                3 => line.order_timeline()?,
                4 => line.chain_timeline()?,
                5 => line.ik_timeline()?,
                6 => line.event_timeline()?,
                7 => line.curve_timeline()?,
                8 => line.clip_timeline()?,
                _ => continue,
            };
            if !line.cursor.is_empty() {
                return Err(line.cursor.invalid("bytes left over at its end"));
            }
            timelines.push(timeline);
        }
        Ok(Animation { name, duration, timelines })
    }

    fn bone_timeline(&mut self) -> Result<Timeline, Error> {
        let bone = self.cursor.varint()?;
        let property = Property::from_u8(self.cursor.u8()?).ok_or_else(|| self.cursor.invalid("a property not known"))?;
        Ok(Timeline::Bone { bone, property, keys: self.keys()? })
    }

    fn chain_timeline(&mut self) -> Result<Timeline, Error> {
        let chain = self.cursor.varint()?;
        let property = ChainProperty::from_u8(self.cursor.u8()?).ok_or_else(|| self.cursor.invalid("a property not known"))?;
        let bone = self.cursor.varint()?;
        Ok(Timeline::Chain { chain, property, bone, keys: self.keys()? })
    }

    fn ik_timeline(&mut self) -> Result<Timeline, Error> {
        let ik = self.cursor.varint()?;
        let property = IkProperty::from_u8(self.cursor.u8()?).ok_or_else(|| self.cursor.invalid("a property not known"))?;
        Ok(Timeline::Ik { ik, property, keys: self.keys()? })
    }

    fn event_timeline(&mut self) -> Result<Timeline, Error> {
        let count = self.cursor.count(6)?;
        let keys = (0..count)
            .map(|_| {
                let time = self.cursor.f32()?;
                let event = self.cursor.varint()?;
                let set = self.cursor.u8()?;
                if set & !7 != 0 {
                    return Err(self.cursor.invalid("an event key setting what is not known"));
                }
                let int = if set & 1 != 0 { Some(self.cursor.u32()? as i32) } else { None };
                let float = if set & 2 != 0 { Some(self.cursor.f32()?) } else { None };
                let string = if set & 4 != 0 { Some(self.string()?) } else { None };
                Ok(EventKey { time, event, int, float, string })
            })
            .collect::<Result<_, Error>>()?;
        Ok(Timeline::Event { keys })
    }

    fn chains(&mut self) -> Result<Vec<Chain>, Error> {
        let count = self.cursor.count(60)?;
        (0..count)
            .map(|_| {
                let name = self.string()?;
                let bone = self.cursor.varint()?;
                let start = match self.cursor.opt()? {
                    None => None,
                    Some(bone) => Some(ChainStart { bone, bind: self.f32s()? }),
                };
                let [ox, oy, dx, dy, stiffness] = self.f32s()?;
                let flags = self.cursor.u8()?;
                if flags & !1 != 0 {
                    return Err(self.cursor.invalid("a chain's flags not known"));
                }
                let count = self.cursor.count(36)?;
                let bones = (0..count)
                    .map(|_| {
                        let [rest_angle, length, turn, stretch, hold, round, fade, pull, crease] = self.f32s()?;
                        Ok(ChainBone { rest_angle, length, turn, stretch, hold, round, fade, pull, crease })
                    })
                    .collect::<Result<_, Error>>()?;
                let slots = self.slot_list()?;
                let followers = self.followers()?;
                Ok(Chain { name, bone, start, origin: [ox, oy], offset: [dx, dy], stiffness, start_on_top: flags & 1 != 0, bones, slots, followers })
            })
            .collect()
    }

    fn followers(&mut self) -> Result<Vec<Follower>, Error> {
        let count = self.cursor.count(3)?;
        (0..count)
            .map(|_| {
                let bone = self.cursor.varint()?;
                let point = self.cursor.opt()?;
                let bends = match self.cursor.u8()? {
                    0 => false,
                    1 => true,
                    _ => return Err(self.cursor.invalid("a follower bending neither 0 nor 1")),
                };
                Ok(Follower { bone, point, bends })
            })
            .collect()
    }

    fn slot_list(&mut self) -> Result<Vec<u32>, Error> {
        let count = self.cursor.count(1)?;
        (0..count).map(|_| self.cursor.varint()).collect()
    }

    fn curves(&mut self) -> Result<Vec<CurveDeformer>, Error> {
        let count = self.cursor.count(27)?;
        (0..count)
            .map(|_| {
                let name = self.string()?;
                let bone = self.cursor.varint()?;
                let start = match self.cursor.opt()? {
                    None => None,
                    Some(bone) => Some(ChainStart { bone, bind: self.f32s()? }),
                };
                let end = self.cursor.opt()?;
                let flags = self.cursor.u8()?;
                if flags & !7 != 0 {
                    return Err(self.cursor.invalid("a curve's flags not known"));
                }
                let [ox, oy, stiffness, first, last] = self.f32s()?;
                let count = self.cursor.count(41)?;
                let points = (0..count)
                    .map(|_| {
                        let [x, y, mx, my, reach, fade] = self.f32s()?;
                        let bits = self.cursor.u8()?;
                        if bits & !3 != 0 {
                            return Err(self.cursor.invalid("a curve point's flags not known"));
                        }
                        let mut handles = || -> Result<Handles, Error> {
                            let [ix, iy, ox, oy] = self.f32s()?;
                            Ok(Handles { into: [ix, iy], out: [ox, oy] })
                        };
                        let own = if bits & 1 != 0 { Some(handles()?) } else { None };
                        let bent = handles()?;
                        Ok(CurvePoint { at: [x, y], moved: [mx, my], reach, fade, handles: own, posed: bits & 2 != 0, bent })
                    })
                    .collect::<Result<_, Error>>()?;
                let slots = self.slot_list()?;
                let followers = self.followers()?;
                Ok(CurveDeformer {
                    name,
                    bone,
                    start,
                    end,
                    closed: flags & 1 != 0,
                    folds: flags & 2 != 0,
                    start_on_top: flags & 4 != 0,
                    offset: [ox, oy],
                    stiffness,
                    ends: [first, last],
                    points,
                    slots,
                    followers,
                })
            })
            .collect()
    }

    fn clips(&mut self) -> Result<Vec<Clip>, Error> {
        let count = self.cursor.count(4)?;
        (0..count)
            .map(|_| {
                let name = self.string()?;
                let flags = self.cursor.u8()?;
                if flags & !3 != 0 {
                    return Err(self.cursor.invalid("a cutter's flags not known"));
                }
                let cut = self.slot_list()?;
                let matte = self.slot_list()?;
                Ok(Clip { name, inverted: flags & 1 != 0, on: flags & 2 != 0, cut, matte })
            })
            .collect()
    }

    fn mesh(&mut self) -> Result<Mesh, Error> {
        let (most, least) = (self.cursor.varint()?, self.cursor.varint()?);
        let count = self.cursor.count(3)?;
        let slots = (0..count)
            .map(|_| Ok(SlotMesh { slot: self.cursor.varint()?, most: self.cursor.varint()?, least: self.cursor.varint()? }))
            .collect::<Result<_, Error>>()?;
        Ok(Mesh { most, least, slots })
    }

    fn mattes(&mut self) -> Result<Vec<Matte>, Error> {
        let count = self.cursor.count(3)?;
        (0..count)
            .map(|_| {
                let region = self.cursor.varint()?;
                let points = self.cursor.count(8)?;
                let points = (0..points).map(|_| Ok([self.cursor.f32()?, self.cursor.f32()?])).collect::<Result<_, Error>>()?;
                let triangles = self.cursor.count(3)?;
                let triangles =
                    (0..triangles).map(|_| Ok([self.cursor.varint()?, self.cursor.varint()?, self.cursor.varint()?])).collect::<Result<_, Error>>()?;
                Ok(Matte { region, points, triangles })
            })
            .collect()
    }

    fn curve_timeline(&mut self) -> Result<Timeline, Error> {
        let curve = self.cursor.varint()?;
        let property = CurveProperty::from_u8(self.cursor.u8()?).ok_or_else(|| self.cursor.invalid("a property not known"))?;
        let point = self.cursor.varint()?;
        Ok(Timeline::Curve { curve, property, point, keys: self.keys()? })
    }

    fn clip_timeline(&mut self) -> Result<Timeline, Error> {
        let clip = self.cursor.varint()?;
        let count = self.cursor.count(5)?;
        let keys = (0..count)
            .map(|_| {
                let time = self.cursor.f32()?;
                let on = match self.cursor.u8()? {
                    0 => false,
                    1 => true,
                    _ => return Err(self.cursor.invalid("a cutter's key neither 0 nor 1")),
                };
                Ok(ClipKey { time, on })
            })
            .collect::<Result<_, Error>>()?;
        Ok(Timeline::Clip { clip, keys })
    }

    fn iks(&mut self) -> Result<Vec<Ik>, Error> {
        let count = self.cursor.count(12)?;
        (0..count)
            .map(|_| {
                let chain = self.cursor.varint()?;
                let flags = self.cursor.u8()?;
                if flags & !7 != 0 {
                    return Err(self.cursor.invalid("an IK's flags not known"));
                }
                let point = self.cursor.opt()?;
                let goal_bone = self.cursor.opt()?;
                let goal = self.f32s()?;
                Ok(Ik { chain, on: flags & 1 != 0, flip: flags & 2 != 0, stretch: flags & 4 != 0, point, goal_bone, goal })
            })
            .collect()
    }

    fn events(&mut self) -> Result<Vec<Event>, Error> {
        let count = self.cursor.count(10)?;
        (0..count)
            .map(|_| {
                let name = self.string()?;
                let int = self.cursor.u32()? as i32;
                let float = self.cursor.f32()?;
                Ok(Event { name, int, float, string: self.string()? })
            })
            .collect()
    }

    fn keys(&mut self) -> Result<Vec<Key>, Error> {
        let count = self.cursor.count(9)?;
        (0..count)
            .map(|_| {
                let [time, value] = self.f32s()?;
                let curve = match self.cursor.u8()? {
                    0 => Curve::Linear,
                    1 => Curve::Held,
                    2 => {
                        let [x1, y1, x2, y2] = self.f32s()?;
                        Curve::Bezier([x1, y1], [x2, y2])
                    }
                    _ => return Err(self.cursor.invalid("a curve not known")),
                };
                Ok(Key { time, value, curve })
            })
            .collect()
    }

    fn show_timeline(&mut self) -> Result<Timeline, Error> {
        let slot = self.cursor.varint()?;
        let count = self.cursor.count(5)?;
        let keys = (0..count).map(|_| Ok(ShowKey { time: self.cursor.f32()?, attachment: self.opt_string()? })).collect::<Result<_, Error>>()?;
        Ok(Timeline::Show { slot, keys })
    }

    fn order_timeline(&mut self) -> Result<Timeline, Error> {
        let count = self.cursor.count(5)?;
        let keys = (0..count)
            .map(|_| {
                let time = self.cursor.f32()?;
                let order = match self.cursor.u8()? {
                    0 => None,
                    1 => {
                        let count = self.cursor.count(1)?;
                        Some((0..count).map(|_| self.cursor.varint()).collect::<Result<_, Error>>()?)
                    }
                    _ => return Err(self.cursor.invalid("a draw order key neither 0 nor 1")),
                };
                Ok(OrderKey { time, order })
            })
            .collect::<Result<_, Error>>()?;
        Ok(Timeline::Order { keys })
    }
}
