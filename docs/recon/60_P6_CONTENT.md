# Recon 60 - all-module content check

Target install: `0290889e0cea6ebc00021c1bdb945704fc4c45afaf7fcebabb0e82ba674437e6`.

The game has 117 modules (`modules/*.rim` stems not ending in `_a` or `_s`) over 106 areas: several modules share an
area (`stunt_endbridge` covers four, `m12aa` four, `m40ad` three). `ebo_m40aa`, `tar_m03mg` and `tat_m17mg` have no
entity meshes. Some emitter placeables have an MDL with no trimesh (`PLC_Smoke`, `PLC_StmVentI`, `PLC_DripWatr`,
`PLC_BuzzBugs`), which is not a load error. Four droids raise a force shield when they appear, two in `unk_m44aa` and one
each in `manm28aa` and `tar_m09aa`: the visual effect of its `forceshields.2da` row (004df540) is one more mesh a droid and
one more texture a module.

`engine/scripts/check_p6_content.py` (CTest `kotor_p6_content`) loads every module and compares its counts with
`engine/tests/fixtures/p6_content_baseline.json`. To replace the baseline after an intended change, pass
`--write-baseline --accept-baseline-change`.
