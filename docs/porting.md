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

## The v0 subset (current)

Input: MusicXML `score-partwise`, single part, 1–2 staves (a single
treble or bass staff, or a grand staff), one voice per staff, treble/bass
clefs, key signatures −7…+7, `beat-type` 4 meters, durations
eighth…whole incl. dotted, chords, tie start/stop, rests, full measures.
This matches the KeyInSight exercise subset.

Engraving: five-line staves, brace + connected barlines for grand staff,
G/F clefs, key/time signatures, noteheads with stems (direction by staff
middle-line rule), eighth-note flags and simple pair beaming, augmentation
dots, accidentals (sharp/flat/natural with key-signature awareness),
ledger lines, ties as bezier slurs, quarter/half/whole/eighth rests,
end barline. Horizontal spacing is Verovio's power law
(`Alignment::HorizontalSpaceForDuration`, options `spacing_linear` /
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

Beaming beyond pairs → multiple voices per staff → slurs/articulations →
tuplets → lyrics → MEI input → vertical justification. Each step ports
the corresponding C++ behavior; nothing lands half-supported.
