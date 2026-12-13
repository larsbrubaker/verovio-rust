//! Real glyph metrics for the engraving subset — advance width and
//! bounding box per SMuFL glyph of the bundled Leipzig font.
//!
//! # Source of the numbers
//!
//! The values are Verovio's own per-glyph bounding-box table for Leipzig,
//! `data/Leipzig.xml` in the reference submodule (`<g c="E0A4" x="0.0"
//! y="-133.0" w="314.0" h="266.0" h-a-x="314" n="noteheadBlack"/>`,
//! `units-per-em="1000"`), which the C++ loads in `Resources::LoadFont`
//! (`src/resources.cpp` 368–396: `glyph.SetBoundingBox(x, y, w, h)`,
//! `SetHorizAdvX(h-a-x)`) and scales by the music font size in
//! `Doc::GetGlyphWidth` / `GetGlyphLeft` / `GetGlyphBottom`
//! (`src/doc.cpp` 1872–1948: `w * fontSize / unitsPerEm`). Every
//! horizontal-spacing decision in the reference (`AdjustXPosFunctor`,
//! `CalcDotsFunctor`, ledger lines, the scoreDef layout) reads *these*
//! numbers, so the port derives its metrics from the same table rather
//! than from the TrueType outlines: the two agree (the XML was generated
//! from the font, and `tests/glyph_metrics_tests.rs` cross-checks the
//! vertical extents and advances against the TTF through agg-gui's
//! parser), but the table is the engraving contract — if the font and the
//! table ever disagreed, Verovio would still space by the table.
//!
//! Units: 1/1000 em, y-up, relative to the glyph origin (baseline point).
//! `x`/`y` are the bottom-left corner of the box, `w`/`h` its size,
//! `advance` the horizontal advance (`h-a-x`).
//!
//! # Scale
//!
//! The music font size is 8 MEI units = 4 staff spaces
//! (`Doc::CalcMusicFontSize`, `src/doc.cpp` 2413–2416: `unit * 8`), so one
//! em spans the five-line staff: a value `v` in 1/1000 em is
//! `v / 1000 * 4 * staff_space` layout px. [`ScaledMetrics`] caches the
//! whole table at a given staff space.

use std::collections::HashMap;

use super::{
    ACCIDENTAL_FLAT, ACCIDENTAL_NATURAL, ACCIDENTAL_SHARP, AUGMENTATION_DOT, BRACE, FLAG_8TH_DOWN,
    FLAG_8TH_UP, F_CLEF, G_CLEF, NOTEHEAD_BLACK, NOTEHEAD_HALF, NOTEHEAD_WHOLE, REST_8TH,
    REST_HALF, REST_QUARTER, REST_WHOLE,
};

/// Bounding box + advance of one glyph in 1/1000 em, y-up, origin at the
/// baseline point (`data/Leipzig.xml` attributes `x y w h h-a-x`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlyphMetrics {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub advance: f64,
}

/// Font units per em of the table (`data/Leipzig.xml` `units-per-em`).
pub const UNITS_PER_EM: f64 = 1000.0;

/// Music font size in staff spaces: 8 MEI units (`Doc::CalcMusicFontSize`,
/// `src/doc.cpp` 2413–2416).
pub const EM_IN_STAFF_SPACES: f64 = 4.0;

const fn g(x: f64, y: f64, w: f64, h: f64, advance: f64) -> GlyphMetrics {
    GlyphMetrics { x, y, w, h, advance }
}

/// The subset's glyph table, transcribed from `data/Leipzig.xml`
/// (reference submodule, Verovio 6.2.1). Line numbers refer to that file.
pub const TABLE: &[(char, GlyphMetrics)] = &[
    (BRACE, g(0.11, 1.15, 92.63, 997.71, 1000.0)), // 389 brace
    (G_CLEF, g(-1.0, -655.0, 647.0, 1738.0, 646.0)), // 32 gClef
    (F_CLEF, g(4.0, -581.0, 694.0, 832.0, 698.0)),   // 36 fClef
    ('\u{E080}', g(20.0, -250.0, 414.0, 501.0, 454.0)), // 9 timeSig0
    ('\u{E081}', g(20.0, -250.0, 296.0, 500.0, 336.0)), // 10 timeSig1
    ('\u{E082}', g(20.0, -251.0, 402.0, 502.0, 442.0)), // 11 timeSig2
    ('\u{E083}', g(20.0, -252.0, 372.0, 502.0, 412.0)), // 12 timeSig3
    ('\u{E084}', g(20.0, -250.0, 387.0, 501.0, 427.0)), // 13 timeSig4
    ('\u{E085}', g(20.0, -250.0, 357.0, 500.0, 397.0)), // 14 timeSig5
    ('\u{E086}', g(20.0, -250.0, 382.0, 500.0, 422.0)), // 15 timeSig6
    ('\u{E087}', g(20.0, -250.0, 404.0, 501.0, 444.0)), // 16 timeSig7
    ('\u{E088}', g(10.0, -250.0, 374.0, 499.25, 404.0)), // 17 timeSig8
    ('\u{E089}', g(20.0, -250.0, 385.0, 500.0, 425.0)), // 18 timeSig9
    (NOTEHEAD_WHOLE, g(0.0, -133.0, 405.0, 266.0, 405.0)), // 19 noteheadWhole
    (NOTEHEAD_HALF, g(0.0, -132.0, 314.0, 270.0, 314.0)),  // 3 noteheadHalf
    (NOTEHEAD_BLACK, g(0.0, -133.0, 314.0, 266.0, 314.0)), // 23 noteheadBlack
    (ACCIDENTAL_FLAT, g(0.0, -175.0, 198.0, 644.0, 200.0)), // 51 accidentalFlat
    (ACCIDENTAL_NATURAL, g(0.0, -351.0, 157.0, 702.0, 157.0)), // 47 accidentalNatural
    (ACCIDENTAL_SHARP, g(0.0, -339.0, 197.0, 694.0, 197.0)), // 41 accidentalSharp
    (FLAG_8TH_UP, g(0.0, -694.0, 276.0, 694.0, 277.0)), // 94 flag8thUp
    (FLAG_8TH_DOWN, g(0.0, 0.0, 276.0, 694.0, 277.0)), // 95 flag8thDown
    (super::FLAG_16TH_UP, g(0.0, -779.0, 276.0, 779.0, 274.0)),
    (super::FLAG_16TH_DOWN, g(0.0, 0.0, 276.0, 761.0, 274.0)),
    (super::REST_16TH, g(1.0, -492.0, 324.0, 666.0, 324.0)),
    (super::TUPLET_3, g(0.0, 0.0, 255.0, 326.0, 255.0)),
    (REST_WHOLE, g(0.0, -125.0, 300.0, 125.0, 300.0)), // 467 restWhole
    (REST_HALF, g(0.0, 0.0, 300.0, 125.0, 300.0)),     // 466 restHalf
    (REST_QUARTER, g(0.0, -388.0, 305.0, 760.0, 304.0)), // 98 restQuarter
    (REST_8TH, g(0.0, -250.0, 276.0, 433.0, 277.0)),   // 99 rest8th
    (AUGMENTATION_DOT, g(0.0, -65.0, 129.0, 131.0, 185.0)), // 659 augmentationDot
];

/// Metrics of a subset glyph in 1/1000 em; `None` for glyphs outside the
/// table.
pub fn glyph_metrics(ch: char) -> Option<GlyphMetrics> {
    TABLE.iter().find(|(c, _)| *c == ch).map(|(_, m)| *m)
}

/// The SMuFL anchors of a glyph, in **staff spaces** relative to the
/// glyph origin (y-up) — the `<a n=… x=… y=…/>` children of
/// `data/Leipzig.xml`, which `Glyph::SetAnchor` (`src/glyph.cpp` 111–141)
/// stores as `x * unitsPerEm / 4` font units. Stem anchors place the stem
/// on a notehead (`Note::GetStemUpSE` / `GetStemDownNW`, `src/note.cpp`
/// 494–557); the cut-out anchors carve the corners off a glyph's box for
/// collision tests (`BoundingBox::GetRectangles`, `src/boundingbox.cpp`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GlyphAnchors {
    pub stem_up_se: Option<(f64, f64)>,
    pub stem_down_nw: Option<(f64, f64)>,
    pub cut_out_nw: Option<(f64, f64)>,
    pub cut_out_ne: Option<(f64, f64)>,
    pub cut_out_sw: Option<(f64, f64)>,
    pub cut_out_se: Option<(f64, f64)>,
}

const NO_ANCHORS: GlyphAnchors = GlyphAnchors {
    stem_up_se: None,
    stem_down_nw: None,
    cut_out_nw: None,
    cut_out_ne: None,
    cut_out_sw: None,
    cut_out_se: None,
};

/// The anchors of the subset glyphs that carry any (`data/Leipzig.xml`,
/// same line numbers as [`TABLE`]); every other glyph has none.
pub const ANCHORS: &[(char, GlyphAnchors)] = &[
    (
        NOTEHEAD_HALF, // 3–8
        GlyphAnchors {
            cut_out_nw: Some((0.14, 0.24)),
            cut_out_se: Some((1.08, -0.24)),
            stem_down_nw: Some((0.0, -0.14)),
            stem_up_se: Some((1.26, 0.16)),
            ..NO_ANCHORS
        },
    ),
    (
        NOTEHEAD_WHOLE, // 19–22
        GlyphAnchors {
            cut_out_nw: Some((0.06, 0.24)),
            cut_out_se: Some((1.57, -0.23)),
            ..NO_ANCHORS
        },
    ),
    (
        NOTEHEAD_BLACK, // 23–28
        GlyphAnchors {
            cut_out_nw: Some((0.14, 0.24)),
            cut_out_se: Some((1.09, -0.24)),
            stem_down_nw: Some((0.0, -0.16)),
            stem_up_se: Some((1.26, 0.16)),
            ..NO_ANCHORS
        },
    ),
    (
        ACCIDENTAL_SHARP, // 41–46
        GlyphAnchors {
            cut_out_ne: Some((0.62, 0.84)),
            cut_out_nw: Some((0.16, 0.64)),
            cut_out_se: Some((0.62, -0.64)),
            cut_out_sw: Some((0.16, -0.82)),
            ..NO_ANCHORS
        },
    ),
    (
        ACCIDENTAL_NATURAL, // 47–50
        GlyphAnchors { cut_out_ne: Some((0.08, 0.74)), cut_out_sw: Some((0.55, -0.76)), ..NO_ANCHORS },
    ),
    (
        ACCIDENTAL_FLAT, // 51–54
        GlyphAnchors { cut_out_ne: Some((0.1, 0.56)), cut_out_se: Some((0.43, -0.34)), ..NO_ANCHORS },
    ),
];

/// The anchors of a glyph (none for glyphs without any).
pub fn glyph_anchors(ch: char) -> GlyphAnchors {
    ANCHORS.iter().find(|(c, _)| *c == ch).map_or(NO_ANCHORS, |(_, a)| *a)
}

/// A glyph's box at a concrete staff space, in layout px: `left`/`right`
/// are x offsets from the origin, `above`/`below` the extents above and
/// below the baseline (both positive, y-up sense), `advance` the advance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlyphBox {
    pub left: f64,
    pub right: f64,
    pub above: f64,
    pub below: f64,
    pub advance: f64,
}

impl GlyphBox {
    /// Scale `metrics` to a staff space.
    pub fn at(metrics: GlyphMetrics, staff_space: f64) -> Self {
        let k = staff_space * EM_IN_STAFF_SPACES / UNITS_PER_EM;
        Self {
            left: metrics.x * k,
            right: (metrics.x + metrics.w) * k,
            above: (metrics.y + metrics.h) * k,
            below: -metrics.y * k,
            advance: metrics.advance * k,
        }
    }

    pub fn width(&self) -> f64 {
        self.right - self.left
    }

    pub fn height(&self) -> f64 {
        self.above + self.below
    }

    /// Axis-aligned bounds `(x, y_top, w, h)` in y-down layout space for
    /// the glyph drawn with its origin at `(x, y)`.
    pub fn bounds_at(&self, x: f64, y: f64) -> (f64, f64, f64, f64) {
        (x + self.left, y - self.above, self.width(), self.height())
    }
}

/// The whole subset table scaled to one staff space — built once per
/// layout (`Engraver::new`) and looked up per glyph.
#[derive(Debug, Clone)]
pub struct ScaledMetrics {
    staff_space: f64,
    boxes: HashMap<char, GlyphBox>,
}

impl ScaledMetrics {
    pub fn new(staff_space: f64) -> Self {
        let boxes = TABLE
            .iter()
            .map(|(ch, m)| (*ch, GlyphBox::at(*m, staff_space)))
            .collect();
        Self { staff_space, boxes }
    }

    pub fn staff_space(&self) -> f64 {
        self.staff_space
    }

    /// Font size (one em) in px: four staff spaces.
    pub fn em(&self) -> f64 {
        self.staff_space * EM_IN_STAFF_SPACES
    }

    /// The scaled box of a subset glyph.
    ///
    /// # Panics
    /// Panics for a glyph outside [`TABLE`] — the engraver only draws
    /// table glyphs, so this is a programming error.
    pub fn get(&self, ch: char) -> GlyphBox {
        *self.boxes.get(&ch).unwrap_or_else(|| {
            panic!("glyph U+{:04X} is not in the Leipzig metrics table", ch as u32)
        })
    }

    /// Bounding-box width (Verovio `Doc::GetGlyphWidth`).
    pub fn width(&self, ch: char) -> f64 {
        self.get(ch).width()
    }
}
