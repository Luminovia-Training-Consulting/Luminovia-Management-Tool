# PDF assets and dependency provenance

`DejaVuSans.ttf` is copied without modification from the local official Arch package `ttf-dejavu 2.37+18+g9b5d1b2f-8`, path `/usr/share/fonts/TTF/DejaVuSans.ttf`. SHA-256: `6038a160b491e121c1f12c7bccb4a9c8730296e3adc1086a059404ed84b7451c`. The complete installed font license is retained as `LICENSE-DejaVu.txt`. Upstream: https://github.com/dejavu-fonts/dejavu-fonts . The runtime embeds only the glyph subset used in each PDF. Unsupported characters fail with `unsupported_glyph`; names are never
silently transliterated or replaced.

The Rust renderer embeds this file from the verified backend tree. Schema 4
and schema 5 storage-only releases do not package the `supabase/functions`
source tree; they retain the font license and provenance as
`deploy/hostinger/licenses/DejaVu/LICENSE-DejaVu.txt` and
`deploy/hostinger/licenses/DejaVu/README.md`. The font is embedded in the
native PDF renderer. Mixed releases remain unchanged and continue to include
the compatibility Edge renderer and its separate static font copy while that
profile is supported.
