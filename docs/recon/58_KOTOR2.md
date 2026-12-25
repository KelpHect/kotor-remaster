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

## Not done

Original save read and write is K1 only (`supportsOriginalSaves`). K2 systems such as influence, crafting and prestige
classes are not implemented. `kotor_world_k2` (`--k2-test`) loads `001EBO`, `007EBO` (area `003ebo`) and `002EBO`.
