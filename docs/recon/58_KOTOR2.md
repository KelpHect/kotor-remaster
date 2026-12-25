# Recon 58 - KotOR 2 world data

`swkotor2.exe` SHA-256 `6a522e71631dcee93467bd2010f3b23d9145326e1e2e89305f13ab104dbbffef`.

## MDL/MDX layout

KotOR 2 keeps the K1 MDL container but changes the geometry token and the trimesh header:

| Field | K1 | K2 |
|---|---|---|
| geometry id at file `0x0C` | `0x413670` | `0x416310` |
| trimesh header size (after the 80-byte node header) | 332 | 340 |
| MDX vertex-data offset | trimesh `+324` | trimesh `+332` |
| skin/dangly/saber sub-header base | trimesh `+332` | trimesh `+340` |

The rest stays at the K1 offsets: root node `0x34`, animation table `0x64/0x68`, name-offset table `0xC4`, name count
`0xC8/0xCC`, node header 80 bytes, MDX stride at trimesh `+252`, vertex count at `+304`. The engine rejects an unknown
geometry id.

## Resources

K2 ships dialogue outside the area RIM, in `modules/<stem>_dlg.erf` (`001EBO_dlg.erf` holds 47 DLG). `001EBO.rim`
holds ARE, GIT and IFO; `001EBO_s.rim` holds scripts, templates, sounds and a PTH. The LYT comes from `Layouts.bif`,
and room models and textures from the BIF set, as in K1.

### Search order (static)

The resource manager searches the same five passes as in K1 (`FUN_00712360`), and what is mounted last comes first
(`FUN_00711750`). `23_BINARY_P1.md` §A describes K1; K2 differs in what it mounts.

* **At the start** (`FUN_00788d90`): the folders `TEMPCLIENT:` and `OVERRIDE:`, `HD0:CHITIN`, the folder `RIMS:`,
  `HD0:patch` with tag 1 (no such file is shipped), the folder `HD0:MOVIES`, `RIMS:GLOBAL` (not shipped), the texture
  packs. The stream folders are not mounted.
* **Folders in Override count,** one level deep (`FUN_00723220`). Files directly in Override come first, then the
  folders in the order Windows lists them; the first of several with the same name wins. This holds only for the table
  named `OVERRIDE:`.
* **A module** (`FUN_0055fa90`, worker `FUN_00715c00`): `LIPS:<mod>_loc`, `LIPS:localization`, `RIMS:<mod>_a` and `_adx`
  if they exist; then `modules/<mod>.mod`, or without one `<mod>_s.rim` and `<mod>_dlg.erf` (tag 2); at last the area
  RIM or the state from a save, as in K1. `players` is not mounted.
* **More roots.** `FUN_00407800` lists folders laid out like the install: `localized\<language>` (the language comes
  from Steam, `FUN_00407260`), then Workshop items, then a folder in the player's documents. Of each, `override` is
  mounted over Override (flat), `lips` and `modules\<mod>_dlg` over their counterparts, and `modules\<mod>` over the
  `.mod`. The first root with a `<mod>_s` replaces the one of the install. `dialog.tlk` and streamed sounds are taken
  from the last root that has them, before the install.
* **Streamed voices** (`FUN_0070c0c0`): a name that begins with `gbl`, `avo`, `000` or a number above zero lies in
  `StreamVoice\<first three letters>\<all but the first and last three>\`; any other directly in `StreamVoice`. That
  finds all 17,098 shipped files but one with a double extension.

## Not done

Original save read and write is K1 only (`supportsOriginalSaves`). K2 systems such as influence, crafting and prestige
classes are not implemented. `kotor_world_k2` (`--k2-test`) loads `001EBO`, `007EBO` (area `003ebo`) and `002EBO`.
