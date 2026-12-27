//! The timeline's ruler: the frames' numbers, those that are kept ready, and where there are
//! keyframes. Its markers and the shot's end are in `timeline.rs`.

use std::collections::BTreeSet;

use egui::{Align2, Rect, Stroke, pos2};

use super::cells::Cells;
use super::{Keyed, RULER_HEIGHT, Timeline, put_away};
use crate::theme::{self, Role};

/// A tick per frame and a number on the first and every fifth.
pub(super) fn paint_numbers(cells: Cells) {
    let Cells { painter, theme, reach, .. } = cells;
    let (top, faint) = (cells.top(), theme.text_muted);
    for f in 0..reach {
        let numbered = f == 0 || (f + 1) % 5 == 0;
        painter.vline(cells.column(f), top + if numbered { 0.0 } else { RULER_HEIGHT * 0.6 }..=top + RULER_HEIGHT, Stroke::new(1.0, faint));
        if numbered {
            painter.text(pos2(cells.column(f) + 3.0, top), Align2::LEFT_TOP, f + 1, theme::mono(10.0), faint);
        }
    }
}

impl Timeline {
    /// A thin line along the foot of the ruler over the frames that are made and kept on
    /// the card: those play at once, the others are made as the playhead comes to them.
    pub(super) fn paint_cached(&mut self, cells: Cells) {
        let Cells { shot, painter, theme, .. } = cells;
        let top = cells.top();
        #[cfg(test)]
        self.cache_marks.clear();
        let mut cached = self.cached.iter().copied().filter(|frame| *frame < shot.duration).peekable();
        while let Some(first) = cached.next() {
            let mut after = first + 1;
            while cached.next_if_eq(&after).is_some() {
                after += 1;
            }
            painter.hline(cells.column(first)..=cells.column(after), top + RULER_HEIGHT - 1.5, Stroke::new(2.0, theme.colour(Role::Cached)));
            #[cfg(test)]
            self.cache_marks.push((first, after));
        }
    }

    /// Every frame where anything in the shot has a keyframe, under the numbers; those of
    /// keyframes that are picked in the accent.
    pub(super) fn paint_ruler_keys(&mut self, cells: Cells) {
        let Cells { shot, painter, theme, cw, reach, .. } = cells;
        let top = cells.top();
        #[cfg(test)]
        self.ruler_key_marks.clear();
        if self.ruler_keys {
            let picked: BTreeSet<u32> = self.picked_keys.iter().map(|(_, frame)| *frame).collect();
            let all = put_away(shot, |_| true).into_iter().chain(Keyed::Lens(shot.id).frames(shot));
            for frame in all.collect::<BTreeSet<u32>>().into_iter().filter(|frame| *frame < reach) {
                let middle = cells.column(frame) + cw / 2.0;
                let colour = if picked.contains(&frame) { theme.accent } else { theme.colour(Role::PutAway) };
                let y = top + RULER_HEIGHT - 6.0;
                painter.rect_filled(Rect::from_min_max(pos2(middle - 2.5, y), pos2(middle + 2.5, y + 3.0)), 1.0, colour);
                #[cfg(test)]
                self.ruler_key_marks.push(frame);
            }
        }
    }
}
