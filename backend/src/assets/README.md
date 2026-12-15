# PDF assets and dependency provenance

`DejaVuSans.ttf` is copied without modification from the local official Arch package `ttf-dejavu 2.37+18+g9b5d1b2f-8`, path `/usr/share/fonts/TTF/DejaVuSans.ttf`. SHA-256: `6038a160b491e121c1f12c7bccb4a9c8730296e3adc1086a059404ed84b7451c`. The complete installed font license is retained as `LICENSE-DejaVu.txt`. Upstream: https://github.com/dejavu-fonts/dejavu-fonts . The runtime embeds only the glyph subset used in each PDF. Unsupported characters fail with `unsupported_glyph`; names are never
silently transliterated or replaced.

The Rust renderer embeds this file from the verified backend tree. Native
packages use these assets at the existing document paths. The compatibility
Edge renderer has a separate static copy because its sandbox mounts only
the functions tree. Keep both font files byte-identical while that profile
is supported.
