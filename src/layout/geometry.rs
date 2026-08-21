//! Per-event geometry and ink boxes: where a note/chord or rest event puts
//! its noteheads, stem, flag, dots and accidentals relative to its onset
//! column, and the bounding boxes of those parts. `elements.rs` draws from
//! this; `spacing.rs` keeps the boxes of neighbouring columns apart the way
//! Verovio's `AdjustXPosFunctor` does (`src/adjustxposfunctor.cpp`).
//!
//! Boxes are in layout px, y-down; `left`/`right` are relative to the
//! column's alignment x (so an accidental has a negative `left`), `top`/
//! `bottom` absolute for the staff the event sits on (only the relative
//! vertical position matters, and both columns of a pair use the same
//! staff).

use crate::score::{Duration, Event, Note};
use crate::smufl;

use super::engraver::Engraver;

/// What a box is — the element class Verovio margins apply to
/// (`Doc::GetLeftMargin` / `GetRightMargin`, `src/doc.cpp` 2141–2198).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BoxKind {
    /// Notehead — `leftMarginNote` / `rightMarginNote`.
    Note,
    /// Stem — shares the note margins (`src/doc.cpp` 2157, 2194).
    Stem,
    /// Flag — the default margins (0, 0).
    Flag,
    /// Augmentation dot — the default margins (0, 0).
    Dot,
    /// Accidental — `leftMarginAccid` / `rightMarginAccid`.
    Accid,
    /// Rest — `leftMarginRest` / `rightMarginRest`.
    Rest,
}

/// An ink box of one part of an event.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct InkBox {
    pub(super) kind: BoxKind,
    pub(super) left: f64,
    pub(super) right: f64,
    pub(super) top: f64,
    pub(super) bottom: f64,
}

impl InkBox {
    /// Whether two boxes overlap vertically (`BoundingBox::RectRightOverlap`,
    /// `src/boundingbox.cpp` 1176–1180, with the rectangles' vertical test
    /// and no vertical margin).
    pub(super) fn overlaps_vertically(&self, other: &InkBox) -> bool {
        !(self.bottom < other.top || self.top > other.bottom)
    }
}

/// One notehead of an event.
pub(super) struct HeadGeometry<'a> {
    pub(super) note: &'a Note,
    pub(super) y: f64,
    /// Centre x (relative to the column) and y of the augmentation dot.
    pub(super) dot: Option<(f64, f64)>,
    /// Accidental glyph and its origin x (relative to the column).
    pub(super) accidental: Option<(char, f64)>,
}

/// The stem of an event: x (relative to the column), y at the notehead,
/// y at the tip (the direction is the sign of `y_tip - y_head`).
pub(super) struct StemGeometry {
    pub(super) x: f64,
    pub(super) y_head: f64,
    pub(super) y_tip: f64,
}

/// Everything a note/chord event draws, relative to its column x.
pub(super) struct EventGeometry<'a> {
    pub(super) head: char,
    pub(super) head_w: f64,
    pub(super) heads: Vec<HeadGeometry<'a>>,
    pub(super) stem: Option<StemGeometry>,
    /// Flag glyph, drawn with its origin at the stem tip, x at the stem's
    /// left edge (`View::DrawFlag`, `src/view_element.cpp` 925:
    /// `flag->GetDrawingX() - stemWidth / 2`).
    pub(super) flag: Option<char>,
}

/// A rest event: glyph, its y, and the dot centre (relative x, y).
pub(super) struct RestGeometry {
    pub(super) glyph: char,
    pub(super) y: f64,
    pub(super) dot: Option<(f64, f64)>,
}

impl Engraver<'_> {
    /// Left margin of a box kind, in units (`Doc::GetLeftMargin`).
    pub(super) fn left_margin(&self, kind: BoxKind) -> f64 {
        let d = self.defaults;
        self.units(match kind {
            BoxKind::Note | BoxKind::Stem => d.left_margin_note,
            BoxKind::Accid => d.left_margin_accid,
            BoxKind::Rest => d.left_margin_rest,
            BoxKind::Flag | BoxKind::Dot => 0.0,
        })
    }

    /// Right margin of a box kind, in units (`Doc::GetRightMargin`).
    pub(super) fn right_margin(&self, kind: BoxKind) -> f64 {
        let d = self.defaults;
        self.units(match kind {
            BoxKind::Note | BoxKind::Stem => d.right_margin_note,
            BoxKind::Accid => d.right_margin_accid,
            BoxKind::Rest => d.right_margin_rest,
            BoxKind::Flag | BoxKind::Dot => 0.0,
        })
    }

    /// Notehead glyph for a duration.
    pub(super) fn notehead_char(duration: Duration) -> char {
        match duration.base_units {
            8 => smufl::NOTEHEAD_WHOLE,
            4 => smufl::NOTEHEAD_HALF,
            _ => smufl::NOTEHEAD_BLACK,
        }
    }

    /// Rest glyph for a duration.
    pub(super) fn rest_char(duration: Duration) -> char {
        match duration.base_units {
            1 => smufl::REST_8TH,
            2 => smufl::REST_QUARTER,
            4 => smufl::REST_HALF,
            _ => smufl::REST_WHOLE,
        }
    }

    /// The accidental glyph a note prints, if any: only an explicit
    /// `<accidental>` draws one. Verovio's importer writes `@accid` only
    /// from `<accidental>`; a note without it carries `@accid.ges` alone
    /// (from the key signature / measure carry) and `DrawAccid` returns
    /// early without `@accid` (`src/iomusxml.cpp` 3120–3190,
    /// `src/view_element.cpp` 255–259; `docs/porting.md` fact 2). The
    /// glyph follows the spelled `<alter>` — v0 simplification of reading
    /// the `<accidental>` text, identical for well-formed input.
    pub(super) fn accidental_glyph(&self, note: &Note) -> Option<char> {
        if !note.explicit_accidental {
            return None;
        }
        Some(match note.pitch.alter {
            -1 => smufl::ACCIDENTAL_FLAT,
            0 => smufl::ACCIDENTAL_NATURAL,
            _ => smufl::ACCIDENTAL_SHARP,
        })
    }

    /// Centre x of a rest's augmentation dot relative to the rest's x
    /// (`CalcDotsFunctor::VisitRest`, `src/calcdotsfunctor.cpp`: 2.5 units
    /// for whole and half rests, the glyph width for shorter ones; then
    /// `View::DrawDots`, `src/view_element.cpp` 874: plus one unit).
    pub(super) fn rest_dot_center(&self, duration: Duration) -> f64 {
        let offset = if duration.base_units >= 4 {
            self.units(self.defaults.rest_dot_offset)
        } else {
            self.glyph_width(Self::rest_char(duration))
        };
        offset + self.units(1.0)
    }

    /// Geometry of a rest event on `staff_index`.
    pub(super) fn rest_geometry(&self, event: &Event, staff_index: usize) -> RestGeometry {
        let glyph = Self::rest_char(event.duration);
        // Whole rests hang under the 2nd line; half rests sit on the middle
        // line; others center on the middle line.
        let y = match glyph {
            smufl::REST_WHOLE => self.staves[staff_index].line_y(1),
            _ => self.staves[staff_index].middle(),
        };
        // Rests sit on a line (middle line; the whole rest hangs from the
        // line above), so the dot moves up into the space above
        // (`CalcDotsFunctor::VisitRest`, `src/calcdotsfunctor.cpp` 147–150:
        // an even loc gets +1).
        let dot = event
            .duration
            .dotted
            .then(|| (self.rest_dot_center(event.duration), y - 0.5 * self.sp));
        RestGeometry { glyph, y, dot }
    }

    /// Geometry of a note/chord event on `staff_index`, relative to its
    /// column x.
    pub(super) fn event_geometry<'e>(&self, event: &'e Event, staff_index: usize) -> EventGeometry<'e> {
        let staff = &self.staves[staff_index];
        let staff_middle = staff.middle();
        let head = Self::notehead_char(event.duration);
        let head_w = self.glyph_width(head);

        let heads: Vec<HeadGeometry<'e>> = event
            .notes
            .iter()
            .map(|note| {
                let y = staff.note_y(note.pitch);
                // `Note::CalcDotLocations` (`src/note.cpp` 1012–1025): the
                // dot takes the note's staff location, shifted into the
                // space above when the note sits on a line (one layer →
                // always upward); in a space it stays at the note's y. Its
                // centre is `2 * radius` plus one unit past the note's x
                // (`CalcDotsFunctor::VisitNote`, `src/calcdotsfunctor.cpp`
                // 117; `View::DrawDots`, `src/view_element.cpp` 874).
                // v0: chord dots are placed per note by the same rule
                // (Verovio's chord-wide collision pass is a later step).
                let dot = event.duration.dotted.then(|| {
                    let dot_y = if staff.on_line(note.pitch) { y - 0.5 * self.sp } else { y };
                    (head_w + self.units(1.0), dot_y)
                });
                // The accidental sits `rightMarginAccid` (0.5 unit) left of
                // the notehead (`Accid::AdjustX`, `src/accid.cpp` 148–149).
                let accidental = self.accidental_glyph(note).map(|ch| {
                    let glyph = self.glyph_box(ch);
                    (ch, -self.units(self.defaults.right_margin_accid) - glyph.right)
                });
                HeadGeometry { note, y, dot, accidental }
            })
            .collect();

        // Stem direction from the note farthest from the middle line
        // (Verovio `src/note.cpp::CalcStemDirection`); whole notes have no
        // stem.
        let (stem, flag) = if event.duration.base_units < 8 {
            let farthest = heads
                .iter()
                .map(|h| h.y)
                .max_by(|a, b| {
                    (a - staff_middle)
                        .abs()
                        .partial_cmp(&(b - staff_middle).abs())
                        .unwrap()
                })
                .unwrap_or(staff_middle);
            let up = farthest > staff_middle;
            let top_y = heads.iter().map(|h| h.y).fold(f64::INFINITY, f64::min);
            let bottom_y = heads.iter().map(|h| h.y).fold(f64::NEG_INFINITY, f64::max);
            // v0: fixed stem length (Verovio's `CalcStemLen` rules are a
            // later step).
            let stem_len = 3.5 * self.sp;
            let thickness = self.stem_thickness();
            let stem = if up {
                StemGeometry { x: head_w - thickness / 2.0, y_head: bottom_y, y_tip: top_y - stem_len }
            } else {
                StemGeometry { x: thickness / 2.0, y_head: top_y, y_tip: bottom_y + stem_len }
            };
            let flag = (event.duration.base_units == 1)
                .then_some(if up { smufl::FLAG_8TH_UP } else { smufl::FLAG_8TH_DOWN });
            (Some(stem), flag)
        } else {
            (None, None)
        };

        EventGeometry { head, head_w, heads, stem, flag }
    }

    /// `stemWidth` 0.20 unit (`src/options.cpp` 1529), never under one
    /// device pixel.
    pub(super) fn stem_thickness(&self) -> f64 {
        self.units(self.defaults.stem_width).max(1.0)
    }

    /// The ink boxes of every event at `onset` on `staff_index`, relative
    /// to the column x — what `AdjustXPosFunctor` compares between
    /// neighbouring columns of one staff.
    pub(super) fn column_boxes(&self, events: &[&Event], staff_index: usize) -> Vec<InkBox> {
        let mut boxes = Vec::new();
        let dot_radius = self.units(self.defaults.dot_radius);
        for event in events {
            if event.is_rest() {
                let rest = self.rest_geometry(event, staff_index);
                let glyph = self.glyph_box(rest.glyph);
                boxes.push(InkBox {
                    kind: BoxKind::Rest,
                    left: glyph.left,
                    right: glyph.right,
                    top: rest.y - glyph.above,
                    bottom: rest.y + glyph.below,
                });
                if let Some((cx, cy)) = rest.dot {
                    boxes.push(InkBox {
                        kind: BoxKind::Dot,
                        left: cx - dot_radius,
                        right: cx + dot_radius,
                        top: cy - dot_radius,
                        bottom: cy + dot_radius,
                    });
                }
                continue;
            }
            let geometry = self.event_geometry(event, staff_index);
            let head_box = self.glyph_box(geometry.head);
            for head in &geometry.heads {
                boxes.push(InkBox {
                    kind: BoxKind::Note,
                    left: head_box.left,
                    right: head_box.right,
                    top: head.y - head_box.above,
                    bottom: head.y + head_box.below,
                });
                if let Some((cx, cy)) = head.dot {
                    boxes.push(InkBox {
                        kind: BoxKind::Dot,
                        left: cx - dot_radius,
                        right: cx + dot_radius,
                        top: cy - dot_radius,
                        bottom: cy + dot_radius,
                    });
                }
                if let Some((ch, x)) = head.accidental {
                    let glyph = self.glyph_box(ch);
                    boxes.push(InkBox {
                        kind: BoxKind::Accid,
                        left: x + glyph.left,
                        right: x + glyph.right,
                        top: head.y - glyph.above,
                        bottom: head.y + glyph.below,
                    });
                }
            }
            if let Some(stem) = &geometry.stem {
                let half = self.stem_thickness() / 2.0;
                boxes.push(InkBox {
                    kind: BoxKind::Stem,
                    left: stem.x - half,
                    right: stem.x + half,
                    top: stem.y_head.min(stem.y_tip),
                    bottom: stem.y_head.max(stem.y_tip),
                });
                if let Some(flag) = geometry.flag {
                    let glyph = self.glyph_box(flag);
                    let flag_x = stem.x - half;
                    boxes.push(InkBox {
                        kind: BoxKind::Flag,
                        left: flag_x + glyph.left,
                        right: flag_x + glyph.right,
                        top: stem.y_tip - glyph.above,
                        bottom: stem.y_tip + glyph.below,
                    });
                }
            }
        }
        boxes
    }
}
