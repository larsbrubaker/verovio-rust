//! The engraving pass: positions every element of the score in **y-down
//! logical pixels** from the top-left of the score box. Rendering converts
//! to agg-gui's y-up world at draw time (`render.rs`).
//!
//! Ports the v0 slice of Verovio's layout (`src/view_element.cpp`,
//! `src/note.cpp`, `src/keysig.cpp` for signature positions, `src/horizontalaligner.cpp` for duration spacing,
//! `src/castofffunctor.cpp` for system breaks). Simplifications are marked
//! `// v0:`.
//!
//! Module layout: this file holds the public types and options;
//! [`defaults`] the reference's engraving constants, [`engraver`] runs
//! systems (cast-off, staff furniture), [`scoredef`] opens each system
//! (brace, clefs, signatures), [`vertical`] spaces the staves,
//! [`geometry`] places the parts of an event and their ink boxes,
//! [`spacing`] places the onset columns of a measure, [`justify`]
//! stretches them to the system width, [`stems`] lengths and directs
//! stems, [`elements`] engraves notes/rests, [`ties`] resolves and draws
//! ties over the finished systems.

mod defaults;
mod elements;
mod engraver;
mod geometry;
mod justify;
mod scoredef;
mod spacing;
mod stems;
mod ties;
mod vertical;

pub use defaults::{EngravingDefaults, VEROVIO as ENGRAVING_DEFAULTS};

use std::collections::HashMap;
use std::ops::Range;

use crate::score::{Clef, Pitch, Score};

/// What an element is (feedback code keys off this).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementKind {
    StaffLine,
    LedgerLine,
    Barline,
    Brace,
    Clef,
    KeySignature,
    TimeSignature,
    Notehead,
    Stem,
    Flag,
    Dot,
    Accidental,
    Rest,
    Tie,
    Tuplet,
}

/// A positioned drawable.
#[derive(Debug, Clone)]
pub enum Primitive {
    /// Stroked segment with the given thickness.
    Line { x1: f64, y1: f64, x2: f64, y2: f64, thickness: f64 },
    /// A SMuFL glyph drawn at a baseline point.
    Glyph { ch: char, x: f64, y: f64, size: f64 },
    /// Filled tie/slur: a cubic arc from (x1,y1) to (x2,y2) bulging toward
    /// `bulge` pixels (positive = downward in y-down space), drawn as two
    /// stacked cubics for the classic tapered look.
    Tie { x1: f64, y1: f64, x2: f64, y2: f64, bulge: f64 },
}

/// One laid-out element. `id` is present for addressable elements
/// (noteheads, rests) and shared by a note's stem/flag/dot/accidental so a
/// recolor covers the whole note.
#[derive(Debug, Clone)]
pub struct LaidOutElement {
    pub kind: ElementKind,
    pub id: Option<String>,
    pub primitive: Primitive,
    /// Axis-aligned bounds in y-down layout space.
    pub bounds: (f64, f64, f64, f64),
}

/// A timemap moment: every note id sounding at an onset (document order —
/// treble voice then bass), mirroring Verovio's timemap API.
#[derive(Debug, Clone, PartialEq)]
pub struct TimemapEntry {
    pub onset_units: i32,
    pub note_ids: Vec<String>,
}

/// How measures are cast off into systems — Verovio's `--breaks` option
/// reduced to the two modes the subset needs (`src/options.cpp`
/// `s_breaks`, `src/doc.cpp` `CastOffDoc` / `CastOffEncodingDoc`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Breaks {
    /// Greedy width cast-off against [`LayoutOptions::system_width`]
    /// (`CastOffDoc`); `system_width: None` keeps one endless system.
    #[default]
    Auto,
    /// Break exactly where the score encodes a system break
    /// (`Measure::system_break_before`, from `<print new-system="yes"/>`),
    /// ignoring `system_width` (`CastOffEncodingDoc`). A break flagged on
    /// the first measure never opens an empty system
    /// (`CastOffEncodingFunctor::VisitSb`).
    Encoded,
}

#[derive(Debug, Clone)]
pub struct LayoutOptions {
    /// Distance between adjacent staff lines, px. Everything scales off this.
    pub staff_space: f64,
    /// Left/right/top margins around the system, px.
    pub margin: f64,
    /// The full system width, margins included (Verovio's page content
    /// width plus the system margins). With [`Breaks::Auto`] measures wrap
    /// into a new system (row) when the next one would cross it —
    /// Verovio's page-width line breaking (`src/castofffunctor.cpp`
    /// `CastOffSystemsFunctor`) reduced to the greedy measure fill. With
    /// either breaks mode every system is then **justified** to it
    /// (Verovio `JustifyX`, `src/justifyfunctor.cpp`): the onset columns
    /// stretch or compress so the system's right edge
    /// ([`SystemInfo::right`]) lands on `width - margin` and
    /// [`Layout::width`] equals `width` — except the last system, see
    /// [`Self::min_last_justification`], and except that ink is never
    /// compressed below its minimum spacing (then the system overflows).
    /// `None` engraves one endless, unjustified system.
    pub system_width: Option<f64>,
    /// Verovio `--min-last-justification` (default 0.8): the last system is
    /// only justified when its unjustified width is at least this fraction
    /// of the justified one, i.e. when it would stretch by at most
    /// `1 / min_last_justification` (1.25). `0.0` disables the rule and
    /// justifies every system including the last
    /// (`JustifyXFunctor::VisitSystem`). Compression always applies.
    pub min_last_justification: f64,
    /// System-break policy (Verovio `--breaks`).
    pub breaks: Breaks,
    /// Verovio `--spacing-linear` (default 0.25): the linear factor of the
    /// duration → distance law.
    pub spacing_linear: f64,
    /// Verovio `--spacing-non-linear` (default 0.6): the exponent of the
    /// duration → distance law; 1.0 makes spacing proportional to time.
    pub spacing_non_linear: f64,
}

impl Default for LayoutOptions {
    fn default() -> Self {
        Self {
            staff_space: 10.0,
            margin: 24.0,
            system_width: None,
            min_last_justification: 0.8,
            breaks: Breaks::Auto,
            // Verovio `src/options.cpp`: m_spacingLinear.Init(0.25, …),
            // m_spacingNonLinear.Init(0.6, …).
            spacing_linear: 0.25,
            spacing_non_linear: 0.6,
        }
    }
}

/// Geometry of one engraved system (row), in y-down layout space.
#[derive(Debug, Clone, PartialEq)]
pub struct SystemInfo {
    /// 0-based system index, top to bottom.
    pub index: usize,
    /// Number of measures on this system.
    pub measure_count: usize,
    /// Score measure indices (`Score::measures`) placed on this system.
    pub measures: Range<usize>,
    /// x of the staff lines' left edge (the opening barline).
    pub left: f64,
    /// x of the staff lines' right edge (just past the last measure's
    /// barline, which is `barline_x.last()`). A justified system's right
    /// edge is `system_width - margin`.
    pub right: f64,
    /// y of the top staff's top line.
    pub staff_top: f64,
    /// Every barline x on the system, left → right: the opening barline
    /// first, then one per measure.
    pub barline_x: Vec<f64>,
}

/// The engraved result.
#[derive(Debug, Clone, Default)]
pub struct Layout {
    pub elements: Vec<LaidOutElement>,
    pub timemap: Vec<TimemapEntry>,
    pub width: f64,
    pub height: f64,
    /// Notehead bounds by id (cursor placement, hit tests).
    pub bounds_by_id: HashMap<String, (f64, f64, f64, f64)>,
    /// Per-system geometry, top to bottom.
    pub systems: Vec<SystemInfo>,
}

/// Staff-position bookkeeping for one staff of the system.
pub(crate) struct StaffGeometry {
    /// y of the top line.
    pub(crate) top: f64,
    pub(crate) space: f64,
    pub(crate) clef: Clef,
}

impl StaffGeometry {
    pub(crate) fn line_y(&self, line_from_top: i32) -> f64 {
        self.top + line_from_top as f64 * self.space
    }

    pub(crate) fn bottom(&self) -> f64 {
        self.line_y(4)
    }

    pub(crate) fn middle(&self) -> f64 {
        self.line_y(2)
    }

    /// Verovio's staff location of a pitch (`Note::GetDrawingLoc`): half
    /// spaces from the bottom line, 0 = bottom line, 8 = top line, from the
    /// clef's bottom-line reference pitch (treble bottom line = E4, bass =
    /// G2 — see Verovio `src/clef.cpp` line positions).
    pub(crate) fn loc(&self, pitch: Pitch) -> i32 {
        let bottom_ref = match self.clef {
            Clef::Treble => Pitch { step: 2, alter: 0, octave: 4 }, // E4
            Clef::Bass => Pitch { step: 4, alter: 0, octave: 2 },   // G2
        };
        pitch.diatonic_index() - bottom_ref.diatonic_index()
    }

    /// y of a staff location (`loc`, see [`Self::loc`]).
    pub(crate) fn loc_y(&self, loc: i32) -> f64 {
        self.bottom() - loc as f64 * self.space * 0.5
    }

    /// y of a pitch: half a space per diatonic step from the bottom line.
    pub(crate) fn note_y(&self, pitch: Pitch) -> f64 {
        self.loc_y(self.loc(pitch))
    }

    /// Whether a pitch sits on a staff (or ledger) line rather than in a
    /// space — Verovio's even `loc`.
    pub(crate) fn on_line(&self, pitch: Pitch) -> bool {
        self.loc(pitch) % 2 == 0
    }
}

/// Per-key accidental columns: (letter step 0=C…6=B, staff line position)
/// for sharps and flats in signature order, per clef. Values are
/// "half-space steps below the top line" (Verovio `src/keysig.cpp`).
pub(crate) fn signature_positions(clef: Clef, sharp: bool) -> [(u8, i32); 7] {
    match (clef, sharp) {
        // F# C# G# D# A# E# B#
        (Clef::Treble, true) => [(3, 0), (0, 3), (4, -1), (1, 2), (5, 5), (2, 1), (6, 4)],
        (Clef::Bass, true) => [(3, 2), (0, 5), (4, 1), (1, 4), (5, 7), (2, 3), (6, 6)],
        // Bb Eb Ab Db Gb Cb Fb
        (Clef::Treble, false) => [(6, 4), (2, 1), (5, 5), (1, 2), (4, 6), (0, 3), (3, 7)],
        (Clef::Bass, false) => [(6, 6), (2, 3), (5, 7), (1, 4), (4, 8), (0, 5), (3, 9)],
    }
}

pub fn layout_score(score: &Score, options: &LayoutOptions) -> Layout {
    engraver::Engraver::new(score, options).run()
}
