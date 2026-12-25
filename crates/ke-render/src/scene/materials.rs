use std::collections::HashMap;

use ke_assets::{Assets, Handle, MeshKind, Model, Texture};
use ke_formats::{Blending, ResRef, Txi};
use ke_gpu::{SamplerIndex, ViewIndex};
use ke_math::{Vec2, Vec3};

use super::textures::{Loaded, Textures};
use crate::rows::{Table, rows};

/// How the surfaces of all models look: what their files say, joined with the settings of their textures.
#[derive(Debug)]
pub(crate) struct Materials {
    pub(crate) table: Table<MaterialRow>,
    /// What each row is made from. Nothing for a free one.
    surfaces: Vec<Option<Surface>>,
    /// The rows that depend on a texture, for when it is loaded or changes.
    users: HashMap<Handle<Texture>, Vec<u32>>,
    /// What shiny surfaces reflect when their texture leaves it to the area.
    surroundings: Option<Handle<Texture>>,
    /// For textures that aren't there.
    pub(crate) no_sampler: SamplerIndex,
}

/// What a material is made from.
#[derive(Clone, Debug)]
struct Surface {
    texture: Option<Handle<Texture>>,
    lightmap: Option<Handle<Texture>>,
    diffuse: Vec3,
    ambient: Vec3,
    scroll: Vec2,
    is_blade: bool,
    /// Whether the mesh has the directions that a bump map refers to.
    has_tangents: bool,
}

rows! {
    /// How a surface looks. `Material` in `scene.hlsli`.
    pub(crate) struct MaterialRow {
        texture: ViewIndex,
        texture_sampler: SamplerIndex,
        lightmap: ViewIndex,
        lightmap_sampler: SamplerIndex,
        environment: ViewIndex,
        environment_sampler: SamplerIndex,
        bump: ViewIndex,
        bump_sampler: SamplerIndex,
        diffuse: Vec3,
        /// Pixels with no more alpha than this aren't drawn.
        alpha_limit: f32,
        ambient: Vec3,
        flags: u32,
        /// How far the texture moves in a second.
        scroll: Vec2,
    }
}

/// How much a surface hides of what is behind it, as far as its texture says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cover {
    /// Everything.
    Solid,
    /// Everything, except for holes where alpha is low.
    Holes,
    /// As much as its alpha says.
    SeeThrough,
    /// Nothing: it is added to what is behind it.
    Adds,
}

impl MaterialRow {
    /// Shines at its full colour, whatever the light.
    const DECAL: u32 = 1;
    /// Is added to what is behind it.
    const ADDS: u32 = 2;
    /// Hides what is behind it, whatever its alpha.
    const SOLID: u32 = 4;
    /// Both sides are drawn.
    const TWO_SIDED: u32 = 8;
    /// The alpha of its texture says how much it hides. For the Remaster.
    const SEE_THROUGH: u32 = 1 << 16;

    /// Whether something behind it is still hidden after it was drawn (K1 0x0047af70).
    pub(crate) fn writes_depth(&self) -> bool {
        self.flags & Self::ADDS == 0
    }

    pub(crate) fn is_two_sided(&self) -> bool {
        self.flags & Self::TWO_SIDED != 0
    }

    pub(crate) fn cover(&self) -> Cover {
        let has = |flag| self.flags & flag != 0;
        match () {
            () if has(Self::ADDS) => Cover::Adds,
            () if has(Self::SOLID) => Cover::Holes,
            () if has(Self::SEE_THROUGH) => Cover::SeeThrough,
            () => Cover::Solid,
        }
    }
}

impl Materials {
    pub(crate) fn new(no_sampler: SamplerIndex) -> Self {
        Self {
            table: Table::new("materials"),
            surfaces: Vec::new(),
            users: HashMap::new(),
            surroundings: None,
            no_sampler,
        }
    }

    /// Makes one row for each mesh of a model and returns the first. `repainted` is a texture that all of them show instead
    /// of their own.
    pub(crate) fn add(
        &mut self,
        model: &Model,
        repainted: Option<Handle<Texture>>,
        assets: &Assets,
        textures: &Textures,
    ) -> u32 {
        let texture = |name: Option<ResRef>| Some(assets.handle(name.filter(|name| !name.is_empty())?.as_str()));
        let surfaces: Vec<Surface> = model
            .meshes
            .iter()
            .map(|mesh| Surface {
                texture: repainted.or_else(|| texture(mesh.material.texture)),
                lightmap: texture(mesh.material.lightmap),
                diffuse: mesh.material.diffuse,
                ambient: mesh.material.ambient,
                // Once for every drawn frame (K1 0x00483630), which is taken for a sixtieth of a second.
                scroll: mesh.material.scroll.map_or(Vec2::ZERO, |scroll| scroll.direction * 60.0),
                is_blade: matches!(mesh.kind, MeshKind::LightsaberBlade(_)),
                has_tangents: mesh.geometry.tangents.is_some(),
            })
            .collect();
        let rows: Vec<MaterialRow> = surfaces.iter().map(|surface| self.look(surface, assets, textures)).collect();
        let first = self.table.take(rows.into_iter());
        for (row, surface) in (first..).zip(surfaces) {
            if self.surfaces.len() <= row as usize {
                self.surfaces.resize(row as usize + 1, None);
            }
            for texture in self.needs(&surface, assets, textures) {
                self.users.entry(texture).or_default().push(row);
            }
            self.surfaces[row as usize] = Some(surface);
        }
        first
    }

    pub(crate) fn remove(&mut self, first: u32, count: u32) {
        let rows = first..first + count;
        self.table.give_back(first, count);
        rows.clone().for_each(|row| self.surfaces[row as usize] = None);
        for users in self.users.values_mut() {
            users.retain(|row| !rows.contains(row));
        }
    }

    /// Works out the materials again that depend on a texture, because it was loaded or went away.
    pub(crate) fn texture_changed(&mut self, texture: Handle<Texture>, assets: &Assets, textures: &Textures) {
        for row in self.users.get(&texture).cloned().unwrap_or_default() {
            self.work_out(row, assets, textures);
        }
    }

    /// Changes what surfaces reflect when their texture asks for the surroundings of the area.
    pub(crate) fn set_surroundings(
        &mut self,
        surroundings: Option<Handle<Texture>>,
        assets: &Assets,
        textures: &Textures,
    ) {
        if self.surroundings != surroundings {
            self.surroundings = surroundings;
            (0..self.surfaces.len() as u32).for_each(|row| self.work_out(row, assets, textures));
        }
    }

    fn work_out(&mut self, row: u32, assets: &Assets, textures: &Textures) {
        let Some(surface) = self.surfaces[row as usize].clone() else { return };
        self.table.set(row, self.look(&surface, assets, textures));
        // The settings of a texture that has just come may name others.
        for texture in self.needs(&surface, assets, textures) {
            let users = self.users.entry(texture).or_default();
            if !users.contains(&row) {
                users.push(row);
            }
        }
    }

    /// The textures that a surface shows, as far as they are known yet.
    fn needs(&self, surface: &Surface, assets: &Assets, textures: &Textures) -> Vec<Handle<Texture>> {
        let settings = surface.texture.and_then(|texture| textures.get(texture)).map(|texture| &texture.asset.settings);
        let others = settings.into_iter().flat_map(|settings| {
            [self.environment(settings, assets), settings.bump_map.map(|name| assets.handle(name.as_str()))]
        });
        [surface.texture, surface.lightmap].into_iter().chain(others).flatten().collect()
    }

    /// What a texture wants to be reflected. A file can leave it to the area.
    fn environment(&self, settings: &Txi, assets: &Assets) -> Option<Handle<Texture>> {
        let name = settings.environment.or(settings.bumpy_shiny)?;
        if name.as_str() == "default" { self.surroundings } else { Some(assets.handle(name.as_str())) }
    }

    fn look(&self, surface: &Surface, assets: &Assets, textures: &Textures) -> MaterialRow {
        let find = |handle: Option<Handle<Texture>>| handle.and_then(|handle| textures.get(handle));
        let texture = find(surface.texture);
        let no_settings = Txi::default();
        let settings = texture.map_or(&no_settings, |texture| &texture.asset.settings);
        let lightmap = find(surface.lightmap);
        let environment = find(self.environment(settings, assets));
        // The original has no way to show both a bump map and one of these on a card without its special shaders (K1
        // 0x00470d30).
        let bump = settings.bump_map.filter(|_| surface.has_tangents && lightmap.is_none() && environment.is_none());
        let bump = find(bump.map(|name| assets.handle(name.as_str())));
        let view = |texture: Option<&Loaded>| texture.map_or(ViewIndex::NONE, |texture| texture.view);
        let sampler = |texture: Option<&Loaded>| texture.map_or(self.no_sampler, |texture| texture.sampler);
        let mut flags = match settings.blending {
            Blending::Alpha => 0,
            Blending::Additive => MaterialRow::ADDS,
            Blending::PunchThrough => MaterialRow::SOLID,
        };
        if settings.decal {
            flags |= MaterialRow::DECAL;
        }
        // Everything else in a model is culled (K1 0x00401bb0); only this turns it off (0x00471860).
        if surface.is_blade {
            flags |= MaterialRow::TWO_SIDED;
        }
        // Where something is mirrored, alpha says how much of it, and the surface is solid (K1 0x0046ff70).
        let has_alpha = texture.is_some_and(|texture| texture.asset.alpha_mean < 0.999);
        if has_alpha && settings.environment.or(settings.bumpy_shiny).is_none() {
            flags |= MaterialRow::SEE_THROUGH;
        }
        MaterialRow {
            texture: view(texture),
            texture_sampler: sampler(texture),
            lightmap: view(lightmap),
            lightmap_sampler: sampler(lightmap),
            environment: view(environment),
            environment_sampler: sampler(environment),
            bump: view(bump),
            bump_sampler: sampler(bump),
            diffuse: surface.diffuse,
            alpha_limit: if settings.blending == Blending::PunchThrough { PUNCH_THROUGH_LIMIT } else { 0.0 },
            ambient: surface.ambient,
            flags,
            scroll: surface.scroll,
        }
    }
}

/// The alpha that a pixel with holes needs to be drawn (K1 0x0047af70).
const PUNCH_THROUGH_LIMIT: f32 = 0.35;
