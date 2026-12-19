//! The deformers of a character (ISKRA-RUNTIME §3, §3.5, §5, phase 2 steps m and q): those
//! that bend its layers or that its pegs follow, a chain of bones as a chain of the package
//! with its IK, a curve or an envelope as a curve of the package. Each keeps the deformer's
//! own values, as a bone keeps its peg's: the runtime repeats Iskra's warp and IK.

use iskra_game_format::{Chain, ChainBone, ChainStart, CurveDeformer, CurvePoint, Follower, Handles, Ik};
use iskra_model::{Deformer, DeformerId, GroupId, Layer, Peg, PegId, Shot};

use crate::Problem;

/// The chains and curves of the rig, the deformer of each, and the chains' IKs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RigChains {
    pub chains: Vec<Chain>,
    pub deformers: Vec<DeformerId>,
    pub iks: Vec<Ik>,
    pub curves: Vec<CurveDeformer>,
    /// The deformer of each curve.
    pub curve_deformers: Vec<DeformerId>,
}

/// The rig's curves with a point's handles posed wherever one of the board's `shots` poses
/// them, its curves found by name. Unmoved, posed handles pass a point as the smooth way does
/// (they are its rest handles, turned and grown with it), so one flag serves every animation.
pub(crate) fn pose_handles(shots: &[&Shot], chains: &mut RigChains) {
    for curve in &mut chains.curves {
        for shot in shots {
            let Some(deformer) = shot.deformers.iter().find(|deformer| deformer.is_curve() && deformer.name == curve.name) else { continue };
            for (point, knot) in curve.points.iter_mut().zip(&deformer.spine) {
                point.posed |= posed(knot);
            }
        }
    }
}

/// Whether a curve's point has its handles posed: moved from their rest on any frame
/// (`Knot::is_bent`).
pub(crate) fn posed(knot: &iskra_model::Knot) -> bool {
    knot.bent != iskra_model::Bend::default() || !knot.bends_into.is_empty()
}

/// What the chains are made of: the rig's bones and slots, and what each came from.
pub(crate) struct Parts<'a> {
    pub shot: &'a Shot,
    /// The peg of each bone; `None` for a group's root.
    pub pegs: &'a [Option<PegId>],
    /// The layer of each slot.
    pub layers: &'a [&'a Layer],
    /// The character's pegs, and its group if it is one (whose root bone stands for the scene).
    pub members: &'a [&'a Peg],
    pub group: Option<GroupId>,
}

impl Parts<'_> {
    /// The bone of the character's peg that carries what is under `parent`.
    fn carrier(&self, parent: Option<PegId>) -> Option<u32> {
        let peg = self.shot.ancestors(parent).find(|above| self.members.iter().any(|peg| peg.id == above.id));
        match peg {
            Some(peg) => self.bone_of(peg.id),
            None => self.group.map(|_| 0),
        }
    }

    /// The bone of the peg `peg` names, through a port: none if it is not the character's.
    fn bone_of(&self, peg: PegId) -> Option<u32> {
        let peg = self.shot.peg_above(Some(peg))?.id;
        self.pegs.iter().position(|bone| *bone == Some(peg)).map(|at| at as u32)
    }

    /// The deformers of the character, in the shot's order: those that bend its slots, those
    /// its pegs follow, and in a group those of the group.
    pub fn deformers(&self) -> Vec<&Deformer> {
        let nodes = self.group.map(|group| self.shot.group_nodes(group)).unwrap_or_default();
        self.shot
            .deformers
            .iter()
            .map(|deformer| &**deformer)
            .filter(|deformer| {
                let id = deformer.id;
                self.layers.iter().any(|layer| layer.deformer == Some(id))
                    || self.members.iter().any(|peg| peg.follows.is_some_and(|follow| follow.deformer == id))
                    || nodes.contains(&id.0)
            })
            .collect()
    }
}

/// The chains of the rig, with what was left out said.
pub(crate) fn chains(parts: &Parts, warnings: &mut Vec<Problem>) -> RigChains {
    let shot = parts.shot;
    let mut made = RigChains::default();
    for deformer in parts.deformers() {
        let id = deformer.id;
        let node = Some(id.0);
        let curve = deformer.is_curve();
        if !curve && deformer.bones.is_empty() {
            continue;
        }
        // The space it lies in: that of the first layer it bends, as Iskra has it.
        let home = shot.layers.iter().find(|layer| layer.deformer == Some(id));
        let Some(bone) = (match home {
            Some(layer) => parts.carrier(layer.parent),
            None => parts.group.map(|_| 0),
        }) else {
            let message =
                format!("{} bends none of the character's layers and lies in the scene, which a peg's character has no bone for: left out", deformer.name);
            warnings.push(Problem::warning(shot.id, node, message));
            continue;
        };

        let wired = |peg: Option<PegId>| peg.filter(|peg| !shot.ik_loops(id, *peg));
        let start = wired(deformer.start_peg).and_then(|peg| match parts.bone_of(peg) {
            Some(bone) => {
                let bind = deformer.start_bind.unwrap_or(iskra_model::Affine::IDENTITY).m.map(|value| value as f32);
                Some(ChainStart { bone, bind })
            }
            None => {
                let message = format!("{}'s start goes with a peg that is not in the character: it stands still", deformer.name);
                warnings.push(Problem::warning(shot.id, node, message));
                None
            }
        });
        let pair = |[x, y]: [f64; 2]| [x as f32, y as f32];
        let slots = parts.layers.iter().enumerate().filter(|(_, layer)| layer.deformer == Some(id)).map(|(slot, _)| slot as u32).collect();
        let followers = parts
            .pegs
            .iter()
            .enumerate()
            .filter_map(|(bone, peg)| {
                let peg = parts.members.iter().find(|member| Some(member.id) == *peg)?;
                let follow = peg.follows.filter(|follow| follow.deformer == id)?;
                Some(Follower { bone: bone as u32, point: follow.point.map(|point| point as u32), bends: follow.bends })
            })
            .collect();
        if curve {
            // An envelope's points have no ends, and no pegs in its ports.
            let end = (!deformer.closed).then_some(()).and(wired(deformer.end_peg)).and_then(|peg| {
                let bone = parts.bone_of(peg);
                if bone.is_none() {
                    let message = format!("{}'s end goes with a peg that is not in the character: it stays as its own values put it", deformer.name);
                    warnings.push(Problem::warning(shot.id, node, message));
                }
                bone
            });
            let handles = |bend: iskra_model::Bend| Handles { into: pair(bend.into), out: pair(bend.out) };
            let points = deformer
                .spine
                .iter()
                .map(|knot| CurvePoint {
                    at: pair(knot.at),
                    moved: pair(knot.moved_at(0)),
                    reach: knot.reach as f32,
                    fade: knot.fade as f32,
                    handles: knot.bend.map(handles),
                    posed: posed(knot),
                    bent: handles(knot.bent_at(0)),
                })
                .collect();
            made.curves.push(CurveDeformer {
                name: deformer.name.clone(),
                bone,
                start: start.filter(|_| !deformer.closed),
                end,
                closed: deformer.closed,
                folds: deformer.folds,
                start_on_top: deformer.start_on_top,
                offset: pair(deformer.offset_at(0)),
                stiffness: deformer.stiffness as f32,
                ends: pair(deformer.ends),
                points,
                slots,
                followers,
            });
            made.curve_deformers.push(id);
            continue;
        }
        let bones = deformer
            .bones
            .iter()
            .map(|bone| ChainBone {
                rest_angle: bone.rest_angle as f32,
                length: bone.length as f32,
                turn: bone.turn_at(0) as f32,
                stretch: bone.stretch_at(0) as f32,
                hold: bone.hold as f32,
                round: bone.round as f32,
                fade: bone.fade as f32,
                pull: bone.pull as f32,
                crease: bone.crease as f32,
            })
            .collect();
        let index = made.chains.len() as u32;
        if let Some(ik) = &deformer.ik {
            let goal_bone = wired(ik.peg).and_then(|peg| {
                let bone = parts.bone_of(peg);
                if bone.is_none() {
                    let message = format!("{}'s IK reaches for a peg that is not in the character: its own goal is used", deformer.name);
                    warnings.push(Problem::warning(shot.id, node, message));
                }
                bone
            });
            made.iks.push(Ik {
                chain: index,
                on: ik.on_at(0),
                flip: ik.flip_at(0),
                stretch: ik.stretch,
                point: ik.point.map(|point| point as u32),
                goal_bone,
                goal: pair(ik.goal_at(0)),
            });
        }
        made.chains.push(Chain {
            name: deformer.name.clone(),
            bone,
            start,
            origin: pair(deformer.origin),
            offset: pair(deformer.offset_at(0)),
            stiffness: deformer.stiffness as f32,
            start_on_top: deformer.start_on_top,
            bones,
            slots,
            followers,
        });
        made.deformers.push(id);
    }

    // A peg that follows what is not exported stands where its own values put it.
    for peg in parts.members {
        if let Some(follow) = peg.follows
            && !made.deformers.contains(&follow.deformer)
            && !made.curve_deformers.contains(&follow.deformer)
            && parts.pegs.contains(&Some(peg.id))
        {
            let message = format!("{} follows a deformer the game export leaves out: it stands where its own values put it", peg.name);
            warnings.push(Problem::warning(shot.id, Some(peg.id.0), message));
        }
    }
    made
}

#[cfg(test)]
pub(crate) mod tests;
