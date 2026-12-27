use ke_frame::{AreaSettings, Fog};
use ke_gpu::SamplerIndex;
use ke_graph::Pass;
use ke_math::{Vec3, Vec4};

use super::AreaLight;
use super::grid::{Grid, GridConstants};
use super::lamps::{LampConstants, Lamps};
use super::probes::{ProbeConstants, Probes};
use crate::sky::HeavenFrame;

/// The light on everything in a picture.
#[derive(Clone, Debug)]
pub(crate) struct Light<'f> {
    /// The way to the sun or the moon, of length 1.
    sun_way: Vec3,
    /// What a white matte surface that faces the sun gives back of its light.
    sun: Vec3,
    /// The light of the sky without the sun.
    sky: Vec3,
    /// See [`HeavenFrame::land`]. All of it is kept where the area has no sky of ours.
    land: (Vec4, f32),
    fog: Option<Fog>,
    grid: Grid<'f>,
    lamps: Lamps<'f>,
    probes: Option<Probes<'f>>,
    ends: SamplerIndex,
}

ke_gpu::shader_data! {
    /// `Light` in `light.hlsli`.
    pub(crate) struct LightConstants {
        sun_way: Vec3,
        fog_near: f32,
        sun: Vec3,
        fog_density: f32,
        sky: Vec3,
        land_fade: f32,
        fog: Vec3,
        lamps: LampConstants,
        grid: GridConstants,
        probes: ProbeConstants,
        land: Vec4,
    }
}

impl<'f> Light<'f> {
    /// The light of an area, with the fog that the game wants now.
    pub(crate) fn new(
        area: &AreaSettings,
        light: &AreaLight,
        heaven: Option<&HeavenFrame<'f>>,
        grid: Grid<'f>,
        lamps: Lamps<'f>,
        probes: Option<Probes<'f>>,
        ends: SamplerIndex,
    ) -> Self {
        let own = (light.sun.map_or((Vec3::Z, Vec3::ZERO), |sun| (sun.way(), sun.light)), light.sky);
        let ((sun_way, sun), sky) = heaven.map(HeavenFrame::light).map_or(own, |light| {
            let [first, _] = light.suns;
            ((first.way, first.light), light.above)
        });
        Self {
            sun_way,
            sun,
            sky,
            land: heaven.and_then(HeavenFrame::land).unwrap_or((Vec4::new(1.0, 1.0, 1.0, 2.0), 1.0)),
            fog: area.fog,
            grid,
            lamps,
            probes,
            ends,
        }
    }

    /// What is seen where there is nothing at all: the fog, as in the original (K1 0x0045bea0).
    pub(crate) fn background(&self) -> Vec3 {
        self.fog.map_or(Vec3::ZERO, |fog| to_light(fog.color))
    }

    /// The way to the sun, of length 1.
    pub(crate) fn sun_way(&self) -> Vec3 {
        self.sun_way
    }

    /// What a white matte surface that faces the sun gives back of its light.
    pub(crate) fn sun(&self) -> Vec3 {
        self.sun
    }

    /// The light of the sky without the sun.
    pub(crate) fn sky(&self) -> Vec3 {
        self.sky
    }

    /// The same light without any fog.
    pub(crate) fn without_fog(self) -> Self {
        Self { fog: None, ..self }
    }

    pub(crate) fn has_fog(&self) -> bool {
        self.fog.is_some()
    }

    /// Lets the shaders of a pass light things.
    pub(crate) fn read_in(&self, pass: &mut Pass<'_, 'f>) -> LightConstants {
        let fog = self.fog.unwrap_or(Fog { color: Vec3::ZERO, near: 0.0, far: f32::INFINITY });
        LightConstants {
            sun_way: self.sun_way,
            fog_near: fog.near,
            sun: self.sun,
            fog_density: 1.0 / (fog.far - fog.near),
            sky: self.sky,
            land_fade: self.land.1,
            fog: fog.color,
            lamps: self.lamps.read_in(pass),
            grid: self.grid.read_in(pass),
            probes: self.probes.as_ref().map_or_else(|| ProbeConstants::none(self.ends), |probes| probes.read_in(pass)),
            land: self.land.0,
        }
    }
}

/// A colour of the games' files as light: `to_light` in `color.hlsli`.
pub(crate) fn to_light(stored: Vec3) -> Vec3 {
    Vec3::from_array(stored.to_array().map(|part| part.max(0.0).powf(2.2)))
}
