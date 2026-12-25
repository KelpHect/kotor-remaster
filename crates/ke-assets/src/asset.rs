use std::any::Any;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;
use std::sync::Arc;

use ke_formats::texture::Texture as Picture;
use ke_formats::{FormatError, ResRef, ResType, Txi};
use ke_reflect::{Reflect, binary};

use crate::layers::{Found, Layers};
use crate::{Clips, Model, NodeKind, Shape, Texture, convert, stand_in};

/// What kind of content an asset is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Reflect)]
pub enum AssetKind {
    /// A [`Texture`].
    Texture,
    /// A [`Model`].
    Model,
    /// The [`Clips`] of a model.
    Clips,
    /// The [`Shape`] of a model.
    Shape,
}

impl AssetKind {
    /// How many there are.
    pub(crate) const COUNT: usize = 4;
}

impl fmt::Display for AssetKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(match self {
            Self::Texture => "texture",
            Self::Model => "model",
            Self::Clips => "clips",
            Self::Shape => "shape",
        })
    }
}

/// Content that [`Assets`](crate::Assets) loads: [`Texture`], [`Model`], [`Clips`] and [`Shape`].
pub trait Asset: Convert {}

impl<T: Convert> Asset for T {}

/// How a kind of asset is made. Not for other crates.
pub trait Convert: Reflect + Any + Send + Sync {
    /// The kind.
    const KIND: AssetKind;
    /// Counts up when the same files give another result.
    const VERSION: u32;

    /// The files it is made of, the main one first. Fails with the name of one that is missing.
    #[doc(hidden)]
    fn files(layers: &Layers, name: &str) -> Result<Vec<Found>, String>;

    /// Makes it, and its data, from the content of those files.
    #[doc(hidden)]
    fn convert(files: &[(ResType, Vec<u8>)]) -> Result<(Self, Vec<u8>), FormatError>;

    /// The assets it can't be shown without.
    #[doc(hidden)]
    fn needs(&self, name: &str) -> Vec<(AssetKind, Box<str>)>;

    /// What is shown when there is none.
    #[doc(hidden)]
    fn stand_in() -> (Self, Vec<u8>);
}

/// Names an asset of type `T` for as long as the program runs.
///
/// It is as small as a number: copy it into snapshots, compare it, use it as a key. It doesn't keep the asset loaded; a
/// [`Hold`](crate::Hold) does.
pub struct Handle<T> {
    pub(crate) slot: u32,
    kind: PhantomData<fn() -> T>,
}

impl<T> Handle<T> {
    pub(crate) fn new(slot: u32) -> Self {
        Self { slot, kind: PhantomData }
    }
}

impl<T: Asset> Handle<T> {
    /// The same handle for lists of all kinds.
    pub fn into_any(self) -> AnyHandle {
        AnyHandle::new(T::KIND, self.slot)
    }
}

impl<T> Clone for Handle<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Handle<T> {}

impl<T> PartialEq for Handle<T> {
    fn eq(&self, other: &Self) -> bool {
        self.slot == other.slot
    }
}

impl<T> Eq for Handle<T> {}

impl<T> PartialOrd for Handle<T> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl<T> Ord for Handle<T> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.slot.cmp(&other.slot)
    }
}

impl<T> Hash for Handle<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.slot.hash(state);
    }
}

impl<T: Asset> fmt::Debug for Handle<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} #{}", T::KIND, self.slot)
    }
}

/// A handle of any kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AnyHandle {
    /// Of a texture.
    Texture(Handle<Texture>),
    /// Of a model.
    Model(Handle<Model>),
    /// Of clips.
    Clips(Handle<Clips>),
    /// Of a shape.
    Shape(Handle<Shape>),
}

impl AnyHandle {
    pub(crate) fn new(kind: AssetKind, slot: u32) -> Self {
        match kind {
            AssetKind::Texture => Self::Texture(Handle::new(slot)),
            AssetKind::Model => Self::Model(Handle::new(slot)),
            AssetKind::Clips => Self::Clips(Handle::new(slot)),
            AssetKind::Shape => Self::Shape(Handle::new(slot)),
        }
    }
}

/// An asset of any kind, for the code that treats all alike.
pub(crate) type AnyAsset = Arc<dyn Any + Send + Sync>;

/// An asset with what else came out of its conversion.
pub(crate) struct Made {
    /// How many bytes it takes without its data.
    pub(crate) bytes: usize,
    pub(crate) value: AnyAsset,
    pub(crate) data: Vec<u8>,
    pub(crate) needs: Vec<(AssetKind, Box<str>)>,
}

/// The content of a file, and its type.
pub(crate) type FileContent = (ResType, Vec<u8>);

/// What [`Convert`] does, for a kind that is only known when the program runs.
pub(crate) struct Converter {
    pub(crate) files: fn(&Layers, &str) -> Result<Vec<Found>, String>,
    pub(crate) make: fn(&str, &[FileContent]) -> Result<Made, FormatError>,
    pub(crate) stand_in: fn() -> Made,
}

impl Converter {
    const fn of<T: Convert>() -> Self {
        Self {
            files: T::files,
            make: |name, files| {
                let (value, data) = T::convert(files)?;
                Ok(Made {
                    bytes: binary::to_bytes(&value).len(),
                    needs: value.needs(name),
                    value: Arc::new(value),
                    data,
                })
            },
            stand_in: || {
                let (value, data) = T::stand_in();
                Made { bytes: binary::to_bytes(&value).len(), value: Arc::new(value), data, needs: Vec::new() }
            },
        }
    }

    pub(crate) fn for_kind(kind: AssetKind) -> &'static Self {
        match kind {
            AssetKind::Texture => const { &Self::of::<Texture>() },
            AssetKind::Model => const { &Self::of::<Model>() },
            AssetKind::Clips => const { &Self::of::<Clips>() },
            AssetKind::Shape => const { &Self::of::<Shape>() },
        }
    }
}

impl Convert for Texture {
    const KIND: AssetKind = AssetKind::Texture;
    const VERSION: u32 = 1;

    fn files(layers: &Layers, name: &str) -> Result<Vec<Found>, String> {
        let picture = layers.find_texture(name).ok_or_else(|| format!("{name}.tpc and {name}.tga"))?;
        let settings = layers.find_settings(name, &picture);
        Ok([picture].into_iter().chain(settings).collect())
    }

    fn convert(files: &[(ResType, Vec<u8>)]) -> Result<(Self, Vec<u8>), FormatError> {
        let read = |(kind, bytes): &(ResType, Vec<u8>)| Picture::read(*kind, bytes);
        let picture = read(&files[0])?;
        let beside = match files.get(1) {
            Some((ResType::TXI, text)) => Some(Txi::read(text)),
            Some(covered) => read(covered)?.settings,
            None => None,
        };
        let settings = beside.or_else(|| picture.settings.clone()).unwrap_or_default();
        convert::texture(picture, settings)
    }

    fn needs(&self, name: &str) -> Vec<(AssetKind, Box<str>)> {
        let Txi { environment, bumpy_shiny, bump_map, .. } = &self.settings;
        let others = [environment, bumpy_shiny, bump_map].into_iter().flatten().map(ResRef::as_str);
        // The area says which texture `default` is.
        let others = others.filter(|other| *other != "default" && *other != name && !other.is_empty());
        others.map(|other| (AssetKind::Texture, other.into())).collect()
    }

    fn stand_in() -> (Self, Vec<u8>) {
        stand_in::texture()
    }
}

/// The two files of a model.
fn model_files(layers: &Layers, name: &str) -> Result<Vec<Found>, String> {
    let find = |kind| layers.find(name, kind).ok_or_else(|| format!("{name}.{kind}"));
    Ok(vec![find(ResType::MDL)?, find(ResType::MDX)?])
}

fn read_model(files: &[(ResType, Vec<u8>)]) -> Result<ke_formats::model::Model, FormatError> {
    ke_formats::model::Model::read(&files[0].1, &files[1].1)
}

impl Convert for Model {
    const KIND: AssetKind = AssetKind::Model;
    const VERSION: u32 = 1;

    fn files(layers: &Layers, name: &str) -> Result<Vec<Found>, String> {
        model_files(layers, name)
    }

    fn convert(files: &[(ResType, Vec<u8>)]) -> Result<(Self, Vec<u8>), FormatError> {
        read_model(files).map(convert::model)
    }

    fn needs(&self, name: &str) -> Vec<(AssetKind, Box<str>)> {
        let (mut textures, mut models) = (Vec::new(), Vec::new());
        for mesh in &self.meshes {
            textures.extend([mesh.material.texture, mesh.material.lightmap].into_iter().flatten());
        }
        for node in &self.nodes {
            match &node.kind {
                NodeKind::Light(light) => textures.extend(light.flares.iter().filter_map(|flare| flare.texture)),
                NodeKind::Emitter(emitter) => {
                    textures.extend([emitter.texture, emitter.depth_texture].into_iter().flatten());
                    models.extend(emitter.chunk);
                }
                NodeKind::Reference(reference) => models.extend(reference.model),
                NodeKind::Dummy | NodeKind::Mesh(_) | NodeKind::Hidden | NodeKind::Camera => {}
            }
        }
        let clips = (self.has_clips || self.supermodel.is_some()).then(|| (AssetKind::Clips, name.into()));
        let named = |kind, names: Vec<ResRef>| {
            names.into_iter().filter(|other| !other.is_empty()).map(move |other| (kind, Box::from(other.as_str())))
        };
        let models = named(AssetKind::Model, models).filter(|(_, other)| **other != *name);
        let mut needs: Vec<_> = clips.into_iter().chain(named(AssetKind::Texture, textures)).chain(models).collect();
        needs.sort_unstable();
        needs.dedup();
        needs
    }

    fn stand_in() -> (Self, Vec<u8>) {
        stand_in::model()
    }
}

impl Convert for Clips {
    const KIND: AssetKind = AssetKind::Clips;
    const VERSION: u32 = 1;

    fn files(layers: &Layers, name: &str) -> Result<Vec<Found>, String> {
        model_files(layers, name)
    }

    fn convert(files: &[(ResType, Vec<u8>)]) -> Result<(Self, Vec<u8>), FormatError> {
        Ok((convert::clips(read_model(files)?), Vec::new()))
    }

    fn needs(&self, name: &str) -> Vec<(AssetKind, Box<str>)> {
        let above = self.supermodel.filter(|above| above.as_str() != name);
        above.map(|above| (AssetKind::Clips, above.as_str().into())).into_iter().collect()
    }

    fn stand_in() -> (Self, Vec<u8>) {
        (Self::default(), Vec::new())
    }
}

impl Convert for Shape {
    const KIND: AssetKind = AssetKind::Shape;
    const VERSION: u32 = 1;

    fn files(layers: &Layers, name: &str) -> Result<Vec<Found>, String> {
        model_files(layers, name)
    }

    fn convert(files: &[(ResType, Vec<u8>)]) -> Result<(Self, Vec<u8>), FormatError> {
        Ok((convert::shape(&read_model(files)?), Vec::new()))
    }

    fn needs(&self, _: &str) -> Vec<(AssetKind, Box<str>)> {
        Vec::new()
    }

    fn stand_in() -> (Self, Vec<u8>) {
        (Self::default(), Vec::new())
    }
}
