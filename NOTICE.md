# Third-party material

- **Inter** (subset, `fonts/`, embedded in `src/fontdata.rs`): Copyright (c) 2016 The Inter Project Authors,
  SIL Open Font License 1.1. License text: `fonts/Inter-LICENSE.txt`. The subset is a modified version
  (Latin, no hinting, no layout tables); Inter has no Reserved Font Name.
- **Rattle toolchain** (not distributed here): Apache-2.0, `anthropics/rattle`. See `docs/TOOLCHAIN.md`.
- **Color palette**: the 8 categorical hues, the blue sequential ramp and the blue/red diverging pair follow the
  reference palette of the `dataviz` skill (plain hex values, no code). Colour-vision-deficiency matrices:
  Machado, Oliveira and Fernandes (2009). OKLab: Bjorn Ottosson.
- Everything else (TTF parser, rasterizer, deflate/PNG encoder, layout, checks, MCP server) is original code.
  The TTF parser was written from the TrueType specification; the MIT parser in `andrewframes` was considered and
  not used, so nothing needs crediting there.
- Benchmarks only: matplotlib (PSF-based license) and tiktoken (MIT) are used by `bench/` and are not part of plot.
