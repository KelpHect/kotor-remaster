use ke_frame::{AreaSettings, Fog};
use ke_math::Vec3;

use super::AreaLight;

/// The light on everything in a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Light {
    /// The way to the sun or the moon, of length 1.
    sun_way: Vec3,
    /// What a white matte surface that faces the sun gives back of its light.
    sun: Vec3,
    /// The light of the sky without the sun.
    sky: Vec3,
    /// The fog, with its colour as light.
    fog: Option<Fog>,
    fog_brightness: f32,
}

ke_gpu::shader_data! {
    /// `Light` in `light.hlsli`.
    pub(crate) struct LightConstants {
        sun_way: Vec3,
        fog_near: f32,
        sun: Vec3,
        fog_density: f32,
        sky: Vec3,
        fog_brightness: f32,
        fog: Vec3,
    }
}

impl Light {
    /// The light of an area, with the fog that the game wants now.
    pub(crate) fn of(area: &AreaSettings, light: &AreaLight) -> Self {
        Self {
            sun_way: light.sun.map_or(Vec3::Z, |sun| sun.way()),
            sun: light.sun.map_or(Vec3::ZERO, |sun| sun.light),
            sky: light.sky,
            fog: area.fog.map(|fog| Fog { color: to_light(fog.color), ..fog }),
            fog_brightness: area.fog.map_or(0.0, |fog| (fog.color.max_element() * 1.5).min(1.0)),
        }
    }

    /// What is seen where there is nothing at all: the fog, as in the original (K1 0x0045bea0).
    pub(crate) fn background(&self) -> Vec3 {
        self.fog.map_or(Vec3::ZERO, |fog| fog.color)
    }

    pub(crate) fn has_fog(&self) -> bool {
        self.fog.is_some()
    }

    pub(crate) fn constants(&self) -> LightConstants {
        let fog = self.fog.unwrap_or(Fog { color: Vec3::ZERO, near: 0.0, far: f32::INFINITY });
        LightConstants {
            sun_way: self.sun_way,
            fog_near: fog.near,
            sun: self.sun,
            fog_density: 1.0 / (fog.far - fog.near),
            sky: self.sky,
            fog_brightness: self.fog_brightness,
            fog: fog.color,
        }
    }
}

/// A colour of the games' files as light: `to_light` in `color.hlsli`.
pub(crate) fn to_light(stored: Vec3) -> Vec3 {
    Vec3::from_array(stored.to_array().map(|part| part.max(0.0).powf(2.2)))
}
