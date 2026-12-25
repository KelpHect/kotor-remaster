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

Each entry is 40 bytes and holds flags at +0 and a 16-byte sound resref at +4. The flags count (`FUN_0041e1a0`): 1 there
is a text, 2 a sound, 4 a sound length, `0x8000` the number is not in use (307 of K1's entries, 61,777 of the 136,329 in
K2). Only the lower 24 bits of a StrRef are the number; `0xFFFFFFFF` is no text.

A second file with an `F` behind the name, `dialogF.tlk`, has the wording for women (`FUN_0041d920`; K2 the same). A
number it doesn't have comes from `dialog.tlk`. An entry that is there without a text stays empty.

The language number changes little in the program: 5 (Polish) sets another locale, and from 1000 on an input method for
Asian letters is opened (`FUN_005f8550`).

The C++ engine also reads `Override/replace.tlk` and `Override/append.tlk` (`Tlk::merge`). The original knows neither;
TSLPatcher changes `dialog.tlk` itself.

Voice-over lives at `streamwaves/<module>/<speaker>/<resref>.wav` for `n<module><speaker>...` resrefs
(`nm01aatras02000_` is in `streamwaves/m01aa/tras02/`); other sounds are flat in `streamwaves/` or `streamsounds/`.

`lips/` holds 117 `<module>_loc.mod` archives and `lips/localization.mod`.
