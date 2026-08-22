//! Stem direction, attachment and length — the port of Verovio's
//! `CalcStemFunctor` (`src/calcstemfunctor.cpp`: `VisitNote` 240–290,
//! `VisitChord` 104–170, `VisitStem` 340–483, `CalcStemDirection` 586–622,
//! `AdjustFlagPlacement` 624–690) with `Note::CalcStemLenInThirdUnits`
//! (`src/note.cpp` 559–597) and the stem anchors of `Note::GetStemUpSE` /
//! `GetStemDownNW` (494–557).
//!
//! The reference does this arithmetic in `int`s at its own scale — the
//! drawing unit is `unit` 9 × `DEFINITION_FACTOR` 10 = 90, the music font
//! size 8 units = 720 — and the truncations are visible in its output
//! (a stem attaches 28 units above a notehead centre, not 28.8). This
//! module computes the same integers in that frame ([`REF_UNIT`]) and the
//! caller scales them to its staff space ([`Engraver::ref_px`]), so the
//! engraving keeps Verovio's proportions at any size.
//!
//! Frame: x relative to the notehead's (unshifted) left edge, y **up**,
//! relative to the staff's top line — Verovio's `GetDrawingY` sense, so
//! the C++ can be followed line by line; `geometry.rs` flips to y-down.

use crate::smufl::metrics::{glyph_anchors, glyph_metrics};

use super::engraver::Engraver;

/// Verovio's drawing unit at the reference scale (`DEFAULT_UNIT` 9 ×
/// `DEFINITION_FACTOR` 10, `include/vrv/vrvdef.h`): half a staff space
/// of 180, the scale the reference harness goldens are in.
pub(super) const REF_UNIT: i64 = 90;
/// Music font size at the reference scale: 8 units
/// (`Doc::CalcMusicFontSize`, `src/doc.cpp` 2413–2416).
const REF_FONT_SIZE: i64 = 720;
/// Font units per em of the Leipzig table (`data/Leipzig.xml`).
const UNITS_PER_EM: i64 = 1000;
/// `STANDARD_STEMLENGTH` 7 units (`include/vrv/vrvdef.h` 747).
const STANDARD_STEMLENGTH: i64 = 7;
/// Staff location of the middle line (`m_verticalCenter` is four units
/// below the top line of a five-line staff).
const CENTER_LOC: i64 = 4;

/// A planned stem, in the reference frame (see the module docs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct StemPlan {
    pub(super) up: bool,
    /// x of the stem line's centre, relative to the notehead's left edge.
    pub(super) x: i64,
    /// y where the stem meets the notehead (the stem's `GetDrawingY`).
    pub(super) y_head: i64,
    /// y of the stem tip (`GetDrawingY - GetDrawingStemLen`; the flag's
    /// origin).
    pub(super) y_tip: i64,
}

/// y (up, relative to the staff top line) of a staff location.
pub(super) fn loc_y(loc: i32) -> i64 {
    (loc as i64 - 8) * REF_UNIT
}

/// `PositionInterface::HasLedgerLines` (`src/positioninterface.cpp`
/// 75–100): ledger lines above and below a five-line staff for a
/// location (C++ integer division, truncating toward zero).
pub(super) fn ledger_lines(loc: i32) -> (i32, i32) {
    let above = ((loc - 5 * 2 + 2) / 2).max(0);
    let below = (-loc / 2).max(0);
    (above, below)
}

/// Stem direction of a single note (`CalcStemFunctor::VisitNote`, 275:
/// `y >= verticalCenter ? down : up` — the middle line goes down).
pub(super) fn note_stem_up(loc: i32) -> bool {
    (loc as i64) < CENTER_LOC
}

/// Stem direction of a chord (`CalcStemFunctor::CalcStemDirection`,
/// 586–622): the notes are split into those above the middle line and the
/// rest, then paired from the extremes inwards; the first pair whose
/// midpoint is not the middle line decides (below it → up); with only
/// notes left below the middle line that are not on it, up; otherwise
/// down. `locs` ascending (Verovio's chord list is sorted by pitch).
pub(super) fn chord_stem_up(locs: &[i32]) -> bool {
    let (top, bottom): (Vec<i64>, Vec<i64>) =
        locs.iter().map(|&l| l as i64).partition(|&l| l > CENTER_LOC);
    let mut bottom_iter = bottom.iter().peekable();
    let mut top_iter = top.iter().rev().peekable();
    while let (Some(&&b), Some(&&t)) = (bottom_iter.peek(), top_iter.peek()) {
        bottom_iter.next();
        top_iter.next();
        // `(topY + bottomY) / 2` compared with the centre: the locations
        // are whole units apart, so doubling both sides loses nothing.
        let twice_middle = t + b;
        if twice_middle == 2 * CENTER_LOC {
            continue;
        }
        return twice_middle < 2 * CENTER_LOC;
    }
    matches!(bottom_iter.next(), Some(&b) if b != CENTER_LOC)
}

/// `Note::CalcStemLenInThirdUnits` (`src/note.cpp` 559–597) for a note of
/// a five-line staff: `STANDARD_STEMLENGTH` in thirds of a unit, shortened
/// as the note approaches the staff edge the stem points to (`unitToLine`
/// < 5), the shortening capped for flagged notes (`dur > DURATION_4`, not
/// beamed): 4 thirds up, 3 down.
pub(super) fn stem_len_thirds(loc: i32, up: bool, flagged: bool) -> i64 {
    let base = STANDARD_STEMLENGTH * 3;
    let unit_to_line = if up { -(loc as i64) + 8 } else { loc as i64 };
    let mut shortening = if unit_to_line < 5 {
        match unit_to_line {
            4 => 1,
            3 => 2,
            2 => 3,
            1 => 4,
            0 => 5,
            _ => 6,
        }
    } else {
        0
    };
    if flagged {
        shortening = shortening.min(if up { 4 } else { 3 });
    }
    base - shortening
}

impl Engraver<'_> {
    /// A reference-frame length (ref units, 90 per half staff space) in
    /// layout px.
    pub(super) fn ref_px(&self, v: i64) -> f64 {
        v as f64 * self.units(1.0) / REF_UNIT as f64
    }

    /// A glyph box measure (1/1000 em) at the reference font size, as the
    /// reference's `int` (`Doc::GetGlyphWidth` / `GetGlyphHeight`,
    /// `src/doc.cpp` 1859–1880: `v * fontSize / unitsPerEm`).
    pub(super) fn ref_glyph_len(v: f64) -> i64 {
        (v as i64) * REF_FONT_SIZE / UNITS_PER_EM
    }

    /// The reference's glyph width as an `int` (`Doc::GetGlyphWidth`).
    pub(super) fn ref_glyph_width(ch: char) -> i64 {
        Self::ref_glyph_len(glyph_metrics(ch).expect("subset glyph").w)
    }

    /// The reference's glyph height as an `int` (`Doc::GetGlyphHeight`).
    pub(super) fn ref_glyph_height(ch: char) -> i64 {
        Self::ref_glyph_len(glyph_metrics(ch).expect("subset glyph").h)
    }

    /// A SMuFL anchor (staff spaces, as in `data/Leipzig.xml`) as the
    /// reference's point at the reference font size: `Glyph::SetAnchor`
    /// (`src/glyph.cpp` 141) stores `x * unitsPerEm / 4` in an `int`
    /// `Point`, from the value pugixml parsed as a **`float`**
    /// (`src/resources.cpp` 405, `as_float()` — `1.26f × 250` is 314, not
    /// 315); `Doc::ConvertFontPoint` (`src/doc.cpp` 1897–1903) then scales
    /// by `fontSize / unitsPerEm` in `int`s.
    pub(super) fn ref_font_point(anchor: (f64, f64)) -> (i64, i64) {
        let to_font_units = |v: f64| ((v as f32) as f64 * UNITS_PER_EM as f64 / 4.0).trunc() as i64;
        let convert = |v: i64| v * REF_FONT_SIZE / UNITS_PER_EM;
        (convert(to_font_units(anchor.0)), convert(to_font_units(anchor.1)))
    }

    /// Where an up stem meets a notehead (`Note::GetStemUpSE`, `src/note.cpp`
    /// 494–525): the glyph's `stemUpSE` anchor, else the glyph width and a
    /// quarter unit.
    pub(super) fn stem_up_se(head: char) -> (i64, i64) {
        glyph_anchors(head)
            .stem_up_se
            .map_or((Self::ref_glyph_width(head), REF_UNIT / 4), Self::ref_font_point)
    }

    /// Where a down stem meets a notehead (`Note::GetStemDownNW`, 527–557):
    /// the glyph's `stemDownNW` anchor, else the left edge and a quarter
    /// unit down.
    pub(super) fn stem_down_nw(head: char) -> (i64, i64) {
        glyph_anchors(head)
            .stem_down_nw
            .map_or((0, -(REF_UNIT / 4)), Self::ref_font_point)
    }

    /// Plan the stem of a note or chord (`locs` ascending, one per note;
    /// `head` the notehead glyph; `flagged` for an eighth): direction,
    /// attachment point and length per `CalcStemFunctor::VisitStem`, then
    /// the middle-line extension and the flag placement adjustment.
    pub(super) fn stem_plan(&self, locs: &[i32], head: char, flagged: bool) -> StemPlan {
        let low = *locs.first().expect("a stemmed event has notes");
        let high = *locs.last().expect("a stemmed event has notes");
        let up = if locs.len() == 1 { note_stem_up(low) } else { chord_stem_up(locs) };
        let (y_low, y_high) = (loc_y(low), loc_y(high));
        // `Chord::GetYExtremes`: `m_chordStemLength = yMin - yMax` (≤ 0);
        // zero for a single note.
        let chord_len = y_low - y_high;
        // `GetDrawingStemWidth / 2`: `stemWidth` × unit as an `int`.
        let stem_shift = ((self.defaults.stem_width * REF_UNIT as f64) as i64) / 2;
        // `Chord::CalcStemLenInThirdUnits`: the top note's length for an up
        // stem, the bottom note's for a down stem.
        let third_unit = REF_UNIT / 3;
        let base_stem = -(stem_len_thirds(if up { high } else { low }, up, flagged) * third_unit);
        // Attachment point of the outer notehead (`Chord::GetStemUpSE` is
        // the bottom note's, `GetStemDownNW` the top note's).
        let (x, y_head, mut stem_len) = if up {
            let (px, py) = Self::stem_up_se(head);
            (px - stem_shift, y_low + py, base_stem + chord_len + py)
        } else {
            let (px, py) = Self::stem_down_nw(head);
            (px + stem_shift, y_high + py, -(base_stem + chord_len - py))
        };
        // Extend a stem that ends short of the middle line to reach it
        // (458–470). The reference adds `flagHeight` there, but in 6.2.1
        // that term is 0 for **every** duration, not just the eighth: the
        // `stemEnd` assignments of `CalcStemFunctor::VisitStem`
        // (`src/calcstemfunctor.cpp` 440–455) are commented out, so the
        // local `Point stemEnd` keeps its default-constructed (0, 0) and
        // `flagHeight` is measured from it as 0. A later 16th/32nd port
        // must keep it 0 — do not "restore" a non-zero value.
        let center = loc_y(CENTER_LOC as i32);
        let end_y = y_head - stem_len;
        if (up && end_y < center) || (!up && end_y > center) {
            stem_len += end_y - center;
        }
        if flagged {
            stem_len = self.adjust_flag_placement(up, y_head, stem_len, high, center);
        }
        StemPlan { up, x, y_head, y_tip: y_head - stem_len }
    }

    /// `CalcStemFunctor::AdjustFlagPlacement` (624–690) for an eighth: the
    /// notehead-overlap rule only applies from the 32nd (`duration >
    /// DURATION_16`); what remains is keeping the flag off the first ledger
    /// line on the stem's side — when the note (a chord's top note) has
    /// ledger lines there, a flag reaching past that line lengthens the
    /// stem to the next unit (C++ integer `/` and `%`, truncating).
    fn adjust_flag_placement(&self, up: bool, y_head: i64, stem_len: i64, top_loc: i32, center: i64) -> i64 {
        let glyph_height = Self::ref_glyph_height(if up {
            crate::smufl::FLAG_8TH_UP
        } else {
            crate::smufl::FLAG_8TH_DOWN
        });
        let (ledger_above, ledger_below) = ledger_lines(top_loc);
        if (up && ledger_below == 0) || (!up && ledger_above == 0) {
            return stem_len;
        }
        let bias: i64 = if up { 1 } else { -1 };
        let position = y_head - stem_len - bias * glyph_height;
        let ledger_position = center - 6 * bias * REF_UNIT;
        let displacement = (position - ledger_position) * bias;
        if displacement >= 0 {
            return stem_len;
        }
        let offset = if !up && displacement % REF_UNIT > -REF_UNIT / 3 { REF_UNIT / 2 } else { 0 };
        let height_to_adjust = (displacement / REF_UNIT - 1) * REF_UNIT * bias - offset;
        stem_len + height_to_adjust
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direction_of_single_notes_breaks_the_middle_line_down() {
        assert!(note_stem_up(3));
        assert!(!note_stem_up(4));
        assert!(!note_stem_up(5));
    }

    #[test]
    fn chord_direction_pairs_from_the_extremes() {
        // Both below the middle line → up; both above → down.
        assert!(chord_stem_up(&[0, 2]));
        assert!(!chord_stem_up(&[6, 8]));
        // Symmetric about the middle line → down (nothing left over).
        assert!(!chord_stem_up(&[2, 6]));
        // A middle-line note with one above → down; with one below → up.
        assert!(!chord_stem_up(&[4, 6]));
        assert!(chord_stem_up(&[2, 4]));
        // The outer pair decides before the inner one.
        assert!(chord_stem_up(&[-2, 4, 5]));
        assert!(!chord_stem_up(&[3, 4, 10]));
    }

    #[test]
    fn stem_length_shortens_toward_the_staff_edge() {
        assert_eq!(stem_len_thirds(0, true, false), 21);
        assert_eq!(stem_len_thirds(4, true, false), 20);
        assert_eq!(stem_len_thirds(6, true, false), 18);
        assert_eq!(stem_len_thirds(10, true, false), 15);
        assert_eq!(stem_len_thirds(10, true, true), 17);
        assert_eq!(stem_len_thirds(-2, false, false), 15);
        assert_eq!(stem_len_thirds(-2, false, true), 18);
        assert_eq!(stem_len_thirds(8, false, false), 21);
    }

    #[test]
    fn ledger_lines_match_the_reference_integer_division() {
        assert_eq!(ledger_lines(9), (0, 0));
        assert_eq!(ledger_lines(10), (1, 0));
        assert_eq!(ledger_lines(-1), (0, 0));
        assert_eq!(ledger_lines(-2), (0, 1));
        assert_eq!(ledger_lines(-5), (0, 2));
    }

    #[test]
    fn anchors_round_like_the_reference() {
        // noteheadBlack stemUpSE (1.26, 0.16): 314 × 720 / 1000 = 226,
        // 39 × 720 / 1000 = 28 — the float parse makes 1.26 × 250 = 314.
        assert_eq!(Engraver::stem_up_se(crate::smufl::NOTEHEAD_BLACK), (226, 28));
        assert_eq!(Engraver::stem_down_nw(crate::smufl::NOTEHEAD_BLACK), (0, -28));
        assert_eq!(Engraver::stem_down_nw(crate::smufl::NOTEHEAD_HALF), (0, -25));
    }
}
