# Recon 55 - Bink movies

Target install:
`0290889e0cea6ebc00021c1bdb945704fc4c45afaf7fcebabb0e82ba674437e6`.

All 61 shipped movies are Bink 1, version `i`, and each carries a Bink Audio track. Dimensions are 640x272 (53),
640x360 (5) and 640x480 (3); the frame rate is 2997/100.

```text
0x00 "BIK" + version
0x04 filesize-8
0x08 frame count, 0x0C largest frame, 0x10 duplicate frame count
0x14 width, 0x18 height
0x1C u32 fps numerator, 0x20 u32 fps denominator
0x38 (frames+1) u32 frame offsets, the last equal to the file size
```

`01a.bik` audio is `binkaudio_dct`, `fltp`, 44,100 Hz, 2 channels, 120.32 s (5,306,127 frames).

The engine decodes movies with FFmpeg (`BinkPlayer`) and keeps the movie audio voice on the video clock by setting
its cursor from the movie time on every update, so dropped or duplicated frames do not drift the sound.
