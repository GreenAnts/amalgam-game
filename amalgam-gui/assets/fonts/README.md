# Bundled fonts

`Gelasio.ttf` is the **Display** face (titles, player names, piece names). It is
metrically compatible with Georgia, which is what the design mockup specifies,
and is licensed under the SIL Open Font License 1.1 (`OFL.txt`, copyright
2022 The Gelasio Project Authors, <https://github.com/SorkinType/Gelasio>).

Body, label and monospace text use egui's built-in fonts. Fonts are embedded
with `include_bytes!` in `src/theme/fonts.rs`; the build never touches the
network. To refresh Gelasio, replace the file from
`google/fonts` -> `ofl/gelasio/` and keep `OFL.txt` alongside it.
