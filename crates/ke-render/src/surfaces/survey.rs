use std::collections::{BTreeMap, BTreeSet};

use ke_assets::Layers;
use ke_formats::model::{MeshKind, Model};
use ke_formats::texture::Texture;
use ke_formats::{Install, ReadError, ResId, ResRef, ResType, Resources, Txi};

/// The textures that the models of a game show, with their settings. Models and textures that are missing or damaged are left
/// out.
///
/// # Errors
///
/// Fails when the files of the game can't be listed.
pub fn shown_textures(install: &Install) -> Result<BTreeMap<String, Txi>, ReadError> {
    let mut shown = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut visit = |resources: Resources| {
        let layers = Layers::new(resources);
        for name in layers.game().names(ResType::MDL) {
            if !seen.insert(name) {
                continue;
            }
            let Some(model) = read_model(layers.game(), name) else { continue };
            let meshes = model.nodes.iter().filter_map(|node| node.mesh());
            let drawn = meshes.filter(|mesh| {
                mesh.render && !matches!(mesh.kind, MeshKind::Walkmesh(_)) && !mesh.triangles.is_empty()
            });
            for texture in drawn.filter_map(|mesh| mesh.texture) {
                if !shown.contains_key(texture.as_str())
                    && let Some(settings) = settings_of(&layers, texture)
                {
                    shown.insert(texture.to_string(), settings);
                }
            }
        }
    };
    visit(install.resources().clone());
    for module in install.modules()? {
        let mut resources = install.resources().clone();
        if resources.mount_module(module, None).is_ok() {
            visit(resources);
        }
    }
    Ok(shown)
}

fn read_model(resources: &Resources, name: ResRef) -> Option<Model> {
    let [mdl, mdx] = [ResType::MDL, ResType::MDX].map(|kind| resources.read(ResId::new(name, kind)));
    Model::read(&mdl.ok()?, &mdx.ok()?).ok()
}

fn settings_of(layers: &Layers, name: ResRef) -> Option<Txi> {
    let picture = layers.find_texture(name.as_str())?;
    let texture = Texture::read(picture.kind(), &picture.read().ok()?).ok()?;
    let beside = || Some(Txi::read(&layers.find(name.as_str(), ResType::TXI)?.read().ok()?));
    Some(texture.settings.or_else(beside).unwrap_or_default())
}
