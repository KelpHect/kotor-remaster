# Recon 56 - TLK and localized paths

Target install:
`0290889e0cea6ebc00021c1bdb945704fc4c45afaf7fcebabb0e82ba674437e6`.

`dialog.tlk` is TLK V3.0 with a 20-byte header:

```text
0x00 "TLK "
0x04 "V3.0"
0x08 u32 language id       (shipped: 0 = English)
0x0C u32 entry count       (49,265)
0x10 u32 text table offset
```

Each entry is 40 bytes and holds a 16-byte sound resref at +4.

Mods patch it TSLPatcher style: `Override/replace.tlk` replaces the first StrRefs (an empty text or sound field keeps
the base one), then `Override/append.tlk` appends after the base and keeps every base index (`Tlk::merge`).

Voice-over lives at `streamwaves/<module>/<speaker>/<resref>.wav` for `n<module><speaker>...` resrefs
(`nm01aatras02000_` is in `streamwaves/m01aa/tras02/`); other sounds are flat in `streamwaves/` or `streamsounds/`.

`lips/` holds 117 `<module>_loc.mod` archives and `lips/localization.mod`.
