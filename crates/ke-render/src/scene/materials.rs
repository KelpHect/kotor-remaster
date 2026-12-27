use std::collections::{BTreeSet, HashMap};

use ke_assets::{Arrangement, Assets, Handle, MeshKind, Model, Texture};
use ke_formats::{Blending, ResRef, Txi};
use ke_gpu::{SamplerIndex, ViewIndex};
use ke_math::{Vec2, Vec3};

use super::textures::{Alpha, Loaded, Textures};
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
    /// The rows with an animation.
    animated: BTreeSet<u32>,
    /// The step of the game whose pictures they show.
    step: u64,
    /// For textures that aren't there.
    pub(crate) no_sampler: SamplerIndex,
}

/// What takes the place of a model's own look.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Paint {
    /// The texture of all its surfaces.
    pub(crate) texture: Option<Handle<Texture>>,
    /// What all of them reflect.
    pub(crate) environment: Option<Handle<Texture>>,
    /// Whether nothing of them is seen but that texture, in its full colours.
    pub(crate) is_shell: bool,
}

/// What a material is made from.
#[derive(Clone, Debug)]
struct Surface {
    texture: Option<Handle<Texture>>,
    lightmap: Option<Handle<Texture>>,
    /// What it reflects, whatever its texture says.
    environment: Option<Handle<Texture>>,
    diffuse: Vec3,
    ambient: Vec3,
    scroll: Vec2,
    is_blade: bool,
    /// Whether the mesh has the directions that a bump map refers to.
    has_tangents: bool,
    /// Whether it shines at its full colour and reflects nothing, whatever its texture says.
    is_shell: bool,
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
        /// The colour of the highlights of a bump map.
        specular: Vec3,
        /// How much of the background water hides. Water shows nothing but what it reflects; 1 is for everything else.
        water: f32,
        /// The row of its texture in the table of looks.
        look: u32,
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
    /// Its environment is a picture of a ball in which everything is reflected, not a cube.
    const BALL: u32 = 16;
    /// The alpha of its texture says how much it hides. For the Remaster.
    const SEE_THROUGH: u32 = 1 << 16;
    /// It has holes where the alpha of its texture is low. For the Remaster.
    const HOLES: u32 = 1 << 17;
    /// Its texture moves over it or changes. For the Remaster.
    const CHANGES: u32 = 1 << 18;

    /// Whether something behind it is still hidden after it was drawn (K1 0x0047af70).
    pub(crate) fn writes_depth(&self) -> bool {
        self.flags & Self::ADDS == 0
    }

    pub(crate) fn is_two_sided(&self) -> bool {
        self.flags & Self::TWO_SIDED != 0
    }

    /// The row of its texture in the table of looks.
    pub(crate) fn look(&self) -> u32 {
        self.look
    }

    pub(crate) fn cover(&self) -> Cover {
        let has = |flag| self.flags & flag != 0;
        match () {
            () if has(Self::ADDS) => Cover::Adds,
            () if has(Self::HOLES) => Cover::Holes,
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
            animated: BTreeSet::new(),
            step: 0,
            no_sampler,
        }
    }

    /// Makes one row for each mesh of a model and returns the first.
    pub(crate) fn add(&mut self, model: &Model, paint: &Paint, assets: &Assets, textures: &Textures) -> u32 {
        let texture = |name: Option<ResRef>| Some(assets.handle(name.filter(|name| !name.is_empty())?.as_str()));
        let surfaces: Vec<Surface> = model
            .meshes
            .iter()
            .map(|mesh| Surface {
                texture: paint.texture.or_else(|| texture(mesh.material.texture)),
                lightmap: texture(mesh.material.lightmap).filter(|_| !paint.is_shell),
                environment: paint.environment,
                diffuse: mesh.material.diffuse,
                ambient: mesh.material.ambient,
                // Once for every drawn frame (K1 0x00483630), which is taken for a sixtieth of a second.
                scroll: mesh.material.scroll.map_or(Vec2::ZERO, |scroll| scroll.direction * 60.0),
                is_blade: matches!(mesh.kind, MeshKind::LightsaberBlade(_)),
                has_tangents: mesh.geometry.tangents.is_some() && !paint.is_shell,
                is_shell: paint.is_shell,
            })
            .collect();
        let rows: Vec<MaterialRow> = surfaces.iter().map(|surface| self.look(surface, assets, textures)).collect();
        let first = self.table.take(rows.into_iter());
        for (row, surface) in (first..).zip(surfaces) {
            if self.surfaces.len() <= row as usize {
                self.surfaces.resize(row as usize + 1, None);
            }
            self.connect(row, &surface, assets, textures);
            self.surfaces[row as usize] = Some(surface);
        }
        first
    }

    pub(crate) fn remove(&mut self, first: u32, count: u32) {
        let rows = first..first + count;
        self.table.give_back(first, count);
        self.animated.retain(|row| !rows.contains(row));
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

    /// Lets animations show their pictures of a step of the game.
    pub(crate) fn animate(&mut self, step: u64, assets: &Assets, textures: &Textures) {
        if self.step != step {
            self.step = step;
            for row in &self.animated {
                if let Some(surface) = &self.surfaces[*row as usize] {
                    self.table.set(*row, self.look(surface, assets, textures));
                }
            }
        }
    }

    fn work_out(&mut self, row: u32, assets: &Assets, textures: &Textures) {
        let Some(surface) = self.surfaces[row as usize].clone() else { return };
        self.table.set(row, self.look(&surface, assets, textures));
        // The settings of a texture that has just come may name others.
        self.connect(row, &surface, assets, textures);
    }

    /// Notes which textures a row depends on.
    fn connect(&mut self, row: u32, surface: &Surface, assets: &Assets, textures: &Textures) {
        let needs = self.needs(surface, assets, textures);
        let is_animated = |texture: &Handle<Texture>| textures.get(*texture).is_some_and(Loaded::is_animated);
        if needs.iter().any(is_animated) {
            self.animated.insert(row);
        } else {
            self.animated.remove(&row);
        }
        for texture in needs {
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
        [surface.texture, surface.lightmap, surface.environment].into_iter().chain(others).flatten().collect()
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
        let own_environment = find(self.environment(settings, assets)).filter(|_| !surface.is_shell);
        // How the original draws a surface depends on what it has (K1 0x00470d30). A bump map bends the reflection of a cube;
        // it shapes the light when there is neither a lightmap nor a reflection of the material's own. That is for cards with
        // shaders. On others the original leaves the bumps out and mirrors in still water, and so does the C++ engine.
        let bump = settings.bump_map.filter(|_| surface.has_tangents);
        let bump = find(bump.map(|name| assets.handle(name.as_str())));
        let is_cube = |texture: &Loaded| texture.asset.arrangement == Arrangement::Cube;
        let bends_reflection = bump.is_some() && own_environment.is_some_and(is_cube);
        let shapes_light = bump.is_some() && lightmap.is_none() && own_environment.is_none();
        let bump = bump.filter(|_| bends_reflection || shapes_light);
        let environment = match (bends_reflection, shapes_light) {
            (true, _) => own_environment,
            (_, true) => None,
            _ => find(surface.environment).or(own_environment),
        };
        let view = |texture: Option<&Loaded>| texture.map_or(ViewIndex::NONE, |texture| texture.view_in(self.step));
        let sampler = |texture: Option<&Loaded>| texture.map_or(self.no_sampler, |texture| texture.sampler);
        let mut flags = match settings.blending {
            Blending::Alpha => 0,
            Blending::Additive => MaterialRow::ADDS,
            Blending::PunchThrough => MaterialRow::SOLID,
        };
        if settings.decal || surface.is_shell {
            flags |= MaterialRow::DECAL;
        }
        // Everything else in a model is culled (K1 0x00401bb0); only this turns it off (0x00471860).
        if surface.is_blade {
            flags |= MaterialRow::TWO_SIDED;
        }
        if surface.scroll != Vec2::ZERO || texture.is_some_and(Loaded::is_animated) {
            flags |= MaterialRow::CHANGES;
        }
        // Where something is mirrored, alpha says how much of it, and the surface is solid (K1 0x0046ff70).
        let alpha = texture.map_or(Alpha::Full, |texture| texture.alpha);
        if environment.is_none() && bump.is_none() {
            flags |= match alpha {
                Alpha::Full => 0,
                Alpha::Smooth if settings.blending != Blending::PunchThrough => MaterialRow::SEE_THROUGH,
                _ => MaterialRow::HOLES,
            };
        }
        if environment.is_some_and(|texture| !is_cube(texture)) {
            flags |= MaterialRow::BALL;
        }
        // Where something else shows through a low alpha, no pixel is left out (K1 0x0046ff70, 0x00470860).
        let alpha_limit = match settings.blending {
            _ if environment.is_some() || bump.is_some() => -1.0,
            Blending::PunchThrough => PUNCH_THROUGH_LIMIT,
            _ => 0.0,
        };
        let highlights = bump.filter(|_| shapes_light).map(|texture| &texture.asset.settings);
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
            alpha_limit,
            ambient: surface.ambient,
            flags,
            scroll: surface.scroll,
            specular: highlights.filter(|bump| bump.specular_bump).map_or(Vec3::ZERO, |bump| bump.specular_color),
            water: if bends_reflection { settings.water_alpha.min(1.0) } else { 1.0 },
            look: texture.map_or(0, |texture| texture.look),
        }
    }
}

/// The alpha that a pixel with holes needs to be drawn (K1 0x0047af70).
const PUNCH_THROUGH_LIMIT: f32 = 0.35;
