//! Turns what the games' files hold into what the engine uses.

mod gltf;
mod meshlets;
mod model;
mod normal_map;
mod pack;
mod packed;
mod shape;
mod simplify;
mod texture;

pub(crate) use gltf::convert as gltf;
pub(crate) use model::convert as model;
pub(crate) use shape::convert as shape;
pub(crate) use texture::{convert as texture, convert_ours as our_picture};

#[cfg(test)]
mod tests {
    use ke_formats::gltf::made_up::{Squares, png};
    use ke_formats::model::made_up;
    use ke_formats::{Game, ResType};
    use ke_reflect::hash_bytes;

    use crate::asset::{AssetKind, Converter};

    /// Every player has converted assets on the disk. They are only made again when the version of the converter counts up.
    #[test]
    fn another_result_needs_another_version() {
        let models = [Game::K1, Game::K2].map(made_up::model);
        let models = models.map(|files| vec![(ResType::MDL, files.mdl), (ResType::MDX, files.mdx)]);
        let picture =
            [&[0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 8, 0, 8, 0, 8, 0][..], &(0..64).collect::<Vec<u8>>()].concat();
        let settings = |text: &[u8]| vec![(ResType::TGA, picture.clone()), (ResType::TXI, text.to_vec())];
        let textures = [settings(b"isbumpmap 1\nbumpmapscaling 3"), settings(b"numx 2\nnumy 2\nclamp 3")];
        let result = |kind, files: &[Vec<(ResType, Vec<u8>)>]| {
            let results = files.iter().map(|files| {
                let entry = (Converter::for_kind(kind).convert)(files).expect("whole files");
                hash_bytes(&[entry.info, entry.data].concat())
            });
            results.fold(0, u64::wrapping_add)
        };
        let ours = Squares {
            nodes: vec![("lid", "")],
            materials: vec![r#""pbrMetallicRoughness":{"baseColorTexture":{"index":0}},"extras":{"kind":"wood"}"#],
            pictures: vec![png(4, 4, |x, y| [40 * x as u8, 50 * y as u8, 90, 255])],
        };
        let textures = [&textures[..], &[vec![(ResType::PNG, ours.pictures[0].clone())]]].concat();
        let results = [
            result(AssetKind::Texture, &textures),
            result(AssetKind::Model, &[&models[..], &[vec![(ResType::GLB, ours.file())]]].concat()),
            result(AssetKind::Rig, &models),
            result(AssetKind::Shape, &models),
        ];
        let known = [
            14_781_778_082_522_395_741,
            16_539_333_702_653_608_700,
            115_091_033_664_854_141,
            9_951_928_169_992_226_938,
        ];
        assert_eq!(
            results, known,
            "count up the `VERSION` of every kind that changed and enter its new number here; the number alone when only \
             the made-up files are other ones"
        );
    }
}
