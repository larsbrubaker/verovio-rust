//! Verovio's engraving defaults — the option values and hard-coded
//! constants the reference engraves with (release 6.2.1, submodule
//! `verovio-cpp-reference/`), in **MEI units**: one unit is half a staff
//! space (`DEFAULT_UNIT` 9.0 px at scale 100, `include/vrv/vrvdef.h` 455;
//! `Doc::GetDrawingUnit`). Every line cited is a `m_<option>.Init(default,
//! min, max)` call in `src/options.cpp` unless another file is named.
//!
//! This port scales everything by the caller's staff space, so a value `v`
//! here is `v * staff_space / 2` layout px ([`EngravingDefaults::px`]).

/// The reference's defaults. `VEROVIO` is the only instance; the struct is
/// public so tests can snapshot it and consumers can read the numbers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EngravingDefaults {
    /// Thickness of a staff line — `staffLineWidth` 0.15 (1525).
    pub staff_line_width: f64,
    /// Thickness of a thin barline — `barLineWidth` 0.30 (1236).
    pub bar_line_width: f64,
    /// Thickness of the thick line of an end barline —
    /// `thickBarlineThickness` 1.0 (1549).
    pub thick_barline_thickness: f64,
    /// Gap between the lines of a compound barline — `barLineSeparation`
    /// 0.8 (1232).
    pub bar_line_separation: f64,
    /// Stem thickness — `stemWidth` 0.20 (1529).
    pub stem_width: f64,
    /// Ledger line thickness — `ledgerLineThickness` 0.25 (1375).
    pub ledger_line_thickness: f64,
    /// Ledger line extension past the notehead on each side —
    /// `ledgerLineExtension` 0.54 (1380).
    pub ledger_line_extension: f64,
    /// Minimum distance from one staff's bottom line to the next staff's
    /// top line within a system — `spacingStaff` 12 (1517). Half of it is
    /// the room above the first staff and below the last
    /// (`StaffAlignment::GetMinimumSpacing`, `src/verticalaligner.cpp`
    /// 607–653: `SpacingType::System` and the bottom aligner take
    /// `GetMinimumStaffSpacing / 2`); a brace group without
    /// `spacingBraceGroup` set takes the same value (629–633).
    pub spacing_staff: f64,
    /// Minimum distance between the bottom aligner of one system and the
    /// top of the next — `spacingSystem` 4 (1521), applied in
    /// `AlignSystemsFunctor::VisitSystem` (`src/alignfunctor.cpp` 830–835,
    /// never less than 2 units).
    pub spacing_system: f64,
    /// Margin added under a staff's overflow when it pushes the next staff
    /// down — `defaultBottomMargin` 0.5 (1657), used by
    /// `StaffAlignment::CalcMinimumRequiredSpacing`
    /// (`src/verticalaligner.cpp` 684–688) via `Doc::GetBottomMargin(STAFF)`.
    pub default_bottom_margin: f64,
    /// `leftMarginClef` 1.0 (1709) / `rightMarginClef` 1.0 (1779).
    pub left_margin_clef: f64,
    pub right_margin_clef: f64,
    /// `leftMarginKeySig` 1.0 (1713) / `rightMarginKeySig` 1.0 (1783).
    pub left_margin_key_sig: f64,
    pub right_margin_key_sig: f64,
    /// `leftMarginMeterSig` 1.0 (1725) / `rightMarginMeterSig` 1.0 (1795).
    pub left_margin_meter_sig: f64,
    pub right_margin_meter_sig: f64,
    /// `leftMarginLeftBarLine` 1.0 (1717) / `rightMarginLeftBarLine` 1.0
    /// (1787): the (invisible) left barline of a measure.
    pub left_margin_left_bar_line: f64,
    pub right_margin_left_bar_line: f64,
    /// `leftMarginRightBarLine` 1.0 (1753) / `rightMarginRightBarLine` 0.0
    /// (1823).
    pub left_margin_right_bar_line: f64,
    pub right_margin_right_bar_line: f64,
    /// `leftMarginNote` 1.0 (1745) / `rightMarginNote` 0.0 (1815); stems
    /// share them (`Doc::GetLeftMargin`, `src/doc.cpp` 2156–2157).
    pub left_margin_note: f64,
    pub right_margin_note: f64,
    /// `leftMarginRest` 1.0 (1749) / `rightMarginRest` 0.0 (1819).
    pub left_margin_rest: f64,
    pub right_margin_rest: f64,
    /// `leftMarginAccid` 1.0 (1693) / `rightMarginAccid` 0.5 (1763): the
    /// gap between an accidental and its notehead (`Accid::AdjustX`,
    /// `src/accid.cpp` 148–149).
    pub left_margin_accid: f64,
    pub right_margin_accid: f64,
    /// Extra step between the accidentals of a key signature, added to
    /// each glyph's advance — `TEMP_KEYSIG_STEP` 0.4
    /// (`include/vrv/options.h` 52; `View::DrawKeySig`,
    /// `src/view_element.cpp` 1039–1074).
    pub key_sig_step: f64,
    /// The brace hangs left of the system in the page margin: its right
    /// edge sits one unit left of the staff lines and it is two units
    /// wide (`View::DrawBrace`, `src/view_page.cpp` 592–602).
    pub brace_gap: f64,
    pub brace_width: f64,
    /// Radius of an augmentation dot: a fifth of a double unit
    /// (`View::DrawDot`, `src/view_graph.cpp` 205: `GetDrawingDoubleUnit /
    /// 5`). Its centre sits one unit right of the notehead
    /// (`CalcDotsFunctor::VisitNote`, `src/calcdotsfunctor.cpp` 117:
    /// `2 * radius`; `View::DrawDots`, `src/view_element.cpp` 874: `+ unit`).
    pub dot_radius: f64,
    /// Gap between a rest and its dot: `CalcDotsFunctor::VisitRest`
    /// (`src/calcdotsfunctor.cpp` 164–169) places the dot 2.5 units right
    /// of the rest's x for whole and half rests, and the rest glyph's
    /// width for shorter rests.
    pub rest_dot_offset: f64,
}

impl EngravingDefaults {
    /// A value in MEI units at `staff_space` px per staff space.
    pub fn px(&self, units: f64, staff_space: f64) -> f64 {
        units * staff_space / 2.0
    }
}

/// Verovio 6.2.1 defaults (see the field docs for the citations).
pub const VEROVIO: EngravingDefaults = EngravingDefaults {
    staff_line_width: 0.15,
    bar_line_width: 0.30,
    thick_barline_thickness: 1.0,
    bar_line_separation: 0.8,
    stem_width: 0.20,
    ledger_line_thickness: 0.25,
    ledger_line_extension: 0.54,
    spacing_staff: 12.0,
    spacing_system: 4.0,
    default_bottom_margin: 0.5,
    left_margin_clef: 1.0,
    right_margin_clef: 1.0,
    left_margin_key_sig: 1.0,
    right_margin_key_sig: 1.0,
    left_margin_meter_sig: 1.0,
    right_margin_meter_sig: 1.0,
    left_margin_left_bar_line: 1.0,
    right_margin_left_bar_line: 1.0,
    left_margin_right_bar_line: 1.0,
    right_margin_right_bar_line: 0.0,
    left_margin_note: 1.0,
    right_margin_note: 0.0,
    left_margin_rest: 1.0,
    right_margin_rest: 0.0,
    left_margin_accid: 1.0,
    right_margin_accid: 0.5,
    key_sig_step: 0.4,
    brace_gap: 1.0,
    brace_width: 2.0,
    dot_radius: 0.4,
    rest_dot_offset: 2.5,
};
