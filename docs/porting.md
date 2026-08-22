# Porting Verovio to Rust

Upstream Verovio is ~200k lines of C++ engraving covering the full breadth
of MEI. This port grows **subset-first**: each release supports a documented
input subset completely (layout + rendering + element ids), rejecting
everything else with a specific error — never silently mis-engraving.

## The C++ reference

Pinned submodule `verovio-cpp-reference/` at `8d42439` (release 6.2.1).
Layout:

- `src/` — the engraving core (layout classes per element type)
- `include/vrv/` — headers / class docs
- `data/` — SMuFL support tables
- `fonts/` — SMuFL fonts (Leipzig is Verovio's own, OFL-licensed; bundled
  here at `assets/Leipzig.ttf`)
- `doc/` — the toolkit API documentation

When porting a layout rule (stem direction, accidental spacing, tie shape),
read the corresponding C++ first (`src/layer*.cpp`, `src/note.cpp`,
`src/beam.cpp`, …) and cite the source file in a comment. Where the v0
subset simplifies (e.g. per-column ink extents instead of Verovio's full
bounding-box `AdjustXPos` pass), say so explicitly at the simplification
site.

## Engraving constants and metrics

The port engraves with Verovio's defaults, gathered in
`src/layout/defaults.rs` (`EngravingDefaults`, MEI units, every field
citing its `src/options.cpp` line — widths, ledger lines, `spacingStaff`
12 / `spacingSystem` 4, the element margins, `TEMP_KEYSIG_STEP`) and with
the Leipzig glyph boxes of `data/Leipzig.xml` (`smufl::metrics`, see
`docs/rendering.md`). Rules ported with them, each cited at the code:

- scoreDef chain (`scoredef.rs`): clef / key signature / time signature
  boxes follow each other by `rightMargin + leftMargin`, starting at the
  system start line's width on a grand staff; the measure's left barline
  sits at the last element's right margin and the first column two units
  past it (`AdjustXPosFunctor`).
- column spacing (`spacing.rs`, `geometry.rs`): the duration law is an
  `int` at Verovio's unit (truncation kept) and pre-scaled by the
  *estimated* justification ratio (`CalcAlignmentXPosFunctor::VisitSystem`,
  `System::EstimateJustificationRatio`: 0.95 × ratio, ≥ 0.8, from the
  cast-off widths); ink boxes of noteheads, stems, flags, dots,
  accidentals and rests of neighbouring columns nest by vertical overlap
  (noteheads always keep their full distance) and the next column never
  precedes the previous column's widest box.
- cast-off (`engraver.rs`): on the un-cast-off content, so only the first
  system's budget includes its opening furniture; `m_currentScoreDefWidth`
  is zero in 6.2.1 for MusicXML input (read from the fresh target page).
  A `system_width` smaller than the margins plus the opening furniture
  makes the justification target negative and the columns advance
  backwards — Verovio does the same (no clamp in `JustifyXFunctor`);
  callers pass a page that fits its furniture.
- vertical spacing (`vertical.rs`): half `spacingStaff` above the first
  staff and below the last, `spacingStaff` between staves, grown by the
  overflow of the staves' ink (`AdjustYPosFunctor`), systems at
  `spacingSystem`.
- stems (`stems.rs`, `CalcStemFunctor` / `Note::CalcStemLenInThirdUnits`):
  direction `y >= middle line → down` for a note, the extremes-inward
  pairing of `CalcStemDirection` for a chord; the stem meets the outer
  notehead at the glyph's `stemUpSE` / `stemDownNW` anchor (Leipzig has
  them for black and half noteheads; `smufl::metrics::ANCHORS`), its x is
  the anchor minus/plus half the stem width; length `STANDARD_STEMLENGTH`
  7 units in thirds, shortened toward the staff edge (capped at 4 / 3
  thirds for flagged notes), a chord adding its span; a stem ending short
  of the middle line is extended to it; `AdjustFlagPlacement` keeps an
  eighth's flag off the first ledger line (its notehead-overlap rule only
  applies from the 32nd). The arithmetic is done in the reference's own
  integers at unit 90 and font size 720, then scaled, so the truncations
  match (a stem attaches 28 units above the notehead centre).

Gate: `tests/golden_metrics_tests.rs` diffs every KeyInSight piece and
generated exercise against the reference harness goldens
(`../KeyInSight/tools/reference-harness/goldens`, rendered by the real
Verovio; absent goldens skip the test unless `VEROVIO_GOLDENS_REQUIRED=1`)
— system structure exact, staff tops ≤ 2 units, barlines ≤ 35
and note / stem / dot x ≤ 45 units (1 staff space = 180), note y, stem
y1 / y2 and dot y exact, flags exact, accidental x ≤ 45 — all outside the
listed known deviations; tie endpoints are printed until step 9 of the
parity plan lands.

## Verified against the C++ (6.2.1, `verovio-cpp-reference/`)

Facts checked in the pinned source before porting the corresponding
behavior — re-verify against these lines if the submodule is ever moved.

1. **Beams come only from `<beam>`; there is no auto-beaming.**
   `src/iomusxml.cpp` `ReadMusicXmlNote`: a beam opens only on
   `beam[@number='1' and text()='begin']` (lines 4161–4224) and
   `ReadMusicXmlBeamStart` (4259–4271) is the only place a `Beam` is
   created. `<beam>`-less MusicXML therefore engraves every eighth as a
   flagged note (`src/view_element.cpp` `DrawFlag`, 911; `DrawStem`, 1689).
   This port does the same: **no beaming** for `<beam>`-less input; `<beam>`
   import is a roadmap item (below).
2. **Only a written `@accid` draws a glyph; `<alter>` never does.**
   `<accidental>` → `AddAccidental` → `accid->SetAccid(...)`
   (`src/iomusxml.cpp` 3120–3126, 4015–4036). A note *without*
   `<accidental>` gets an `Accid` carrying only `@accid.ges`, copied from
   the carried-over accidental map (3153–3190); that map is reset to the
   key signature at every measure (1876–1877, `ResetAccidentals`) and
   updated by written accidentals (3186–3190, 4432–4434). `<alter>` is read
   only for tablature tuning (3546), never for a note's pitch spelling
   (the spec's "`<alter>` → `@accid.ges`" is thus slightly off — gestural
   comes from the carry map, and the conclusion is unchanged). The renderer
   returns early without `@accid` (`src/view_element.cpp` `DrawAccid`,
   255–259) and draws `GetSymbolStr` of `@accid` (271; `src/accid.cpp`
   104–108). This port draws the accidental glyph **only for an explicit
   `<accidental>`**, and still keeps `<alter>` for the pitch (MIDI) value.
3. **No automatic final barline.** The MusicXML importer sets
   `BARRENDITION_end` (thin + thick) only from an encoded
   `<barline><bar-style>light-heavy</bar-style></barline>`
   (`ReadMusicXmlBarLine`, `src/iomusxml.cpp` 2136–2157; `ConvertStyleToRend`
   4622); a measure without `@right` renders a single barline
   (`src/measure.cpp` 647). The only automatic `BARRENDITION_end` is the
   mensural→CMN converter (`src/convertfunctor.cpp` 794), not a MusicXML
   path. **The spec's assumption that the last measure always gets a
   light-heavy barline is wrong for 6.2.1**; this port follows the C++:
   `<barline>` with `light-heavy` → thin + thick (`src/view_page.cpp`
   `DrawBarLine` 815–830, 911–913: thin `barLineWidth` 0.30 unit, thick
   `thickBarlineThickness` 1.0 unit, gap `barLineSeparation` 0.8 unit,
   `src/options.cpp` 1230–1237, 1548–1550), anything else → single.
4. **Ties resolve across measures.** `MatchTies` (`src/iomusxml.cpp`
   2023–2047) pairs an open tie with the earliest later note of identical
   MIDI pitch (`Note::IsEnharmonicWith`, `src/note.cpp` 806) in the same
   layer, across measure boundaries (the open-tie stack survives the
   measure, 1987–1995). Across a system break a tie is drawn twice
   (`src/view_control.cpp` 230–262: `SPANNING_START` to the last measure's
   right barline, `SPANNING_END` from the first measure's left barline;
   `src/tie.cpp` 416–474 for the endpoints).
5. **Augmentation dots.** A single note's dot sits at the note's staff
   location, shifted into the space above when the note is on a line
   (`Note::CalcDotLocations`, `src/note.cpp` 1012–1025; one layer → always
   upward). A rest's dot likewise moves up one half-space from an on-line
   location (`CalcDotsFunctor::VisitRest`, `src/calcdotsfunctor.cpp`
   131–151); rests default to the middle line (loc 4), the whole rest two
   half-spaces higher (`src/calcalignmentpitchposfunctor.cpp` 172–178).

## The v0 subset (current)

Input: MusicXML `score-partwise`, single part, 1–2 staves (a single
treble or bass staff, or a grand staff), one voice per staff, treble/bass
clefs, key signatures −7…+7, `beat-type` 4 meters, durations
eighth…whole incl. dotted, chords, tie start/stop, rests, full measures.
This matches the KeyInSight exercise subset.

Engraving: five-line staves, brace + connected barlines for grand staff,
G/F clefs, key/time signatures, noteheads with stems (direction by staff
middle-line rule), eighth-note flags (no beaming — faithful to Verovio
for `<beam>`-less input, see fact 1 above), augmentation dots (line →
space above, space → same y), accidentals (glyph only for an explicit
`<accidental>`, fact 2), ledger lines, ties as bezier slurs resolved
across measures and split at system breaks (fact 4),
quarter/half/whole/eighth rests, single barlines plus the light-heavy
end barline when `<barline>` encodes it (fact 3). Horizontal spacing is
Verovio's power law (`Alignment::HorizontalSpaceForDuration`, options `spacing_linear` /
`spacing_non_linear`) with a per-column minimum so ink never overlaps;
Systems are cast off either greedily against `system_width`
(`Breaks::Auto`) or exactly at encoded `<print new-system="yes"/>` breaks
(`Breaks::Encoded`, Verovio's `CastOffEncodingDoc`), then each system is
justified to `system_width` (`JustifyXFunctor`, `src/justifyfunctor.cpp`:
the non-justifiable furniture is taken out and the measures' columns are
scaled by the ratio; the last system stays ragged above
`1 / min_last_justification`, Verovio's `--min-last-justification` 0.8;
compression never squeezes ink below its minimum). `Layout::systems`
reports each system's measure range, edges and barline x positions.

API (mirrors the C++ `Toolkit` shape):

- `Toolkit::load_music_xml(&str)` — parse + validate the subset
- `Toolkit::layout(&LayoutOptions)` — engrave into positioned elements
- `Toolkit::render(ctx, &RenderOptions)` — paint via agg-gui `DrawCtx`
- element ids (`note-N`, stable in document order), bounds lookup,
  per-id color overrides, and the onset-units timemap — the per-note
  addressability KeyInSight's feedback loop needs

## Roadmap beyond v0

`<beam>` import (beams are never inferred) → multiple voices per staff →
slurs/articulations → tuplets → lyrics → MEI input → vertical
justification. Each step ports
the corresponding C++ behavior; nothing lands half-supported.
