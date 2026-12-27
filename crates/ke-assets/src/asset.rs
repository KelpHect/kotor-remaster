use std::any::Any;
use std::collections::BTreeSet;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;
use std::sync::{Arc, LazyLock};

use ke_formats::model::NodeKind;
use ke_formats::texture::Texture as Picture;
use ke_formats::{FormatError, ResRef, ResType, Txi};
use ke_reflect::{DecodeError, Reflect, binary, hash, layout_hash};

use crate::layers::{Found, Layers};
use crate::{Model, Rig, Shape, Texture, convert, stand_in};

/// What kind of content an asset is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Reflect)]
pub enum AssetKind {
    /// A picture on a surface: a [`Texture`].
    Texture,
    /// What is drawn of a model: a [`Model`].
    Model,
    /// What moves and shines in a model: its [`Rig`].
    Rig,
    /// What is hit of a model: its [`Shape`].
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
            Self::Rig => "rig",
            Self::Shape => "shape",
        })
    }
}

/// Content that [`Assets`](crate::Assets) loads: [`Texture`], [`Model`], [`Rig`] and [`Shape`].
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
    fn convert(files: &[FileContent]) -> Result<(Self, Vec<u8>), FormatError>;

    /// The assets it can't be shown without.
    #[doc(hidden)]
    fn needs(&self, name: &str) -> Needs;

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
    /// Of a rig.
    Rig(Handle<Rig>),
    /// Of a shape.
    Shape(Handle<Shape>),
}

impl AnyHandle {
    pub(crate) fn new(kind: AssetKind, slot: u32) -> Self {
        match kind {
            AssetKind::Texture => Self::Texture(Handle::new(slot)),
            AssetKind::Model => Self::Model(Handle::new(slot)),
            AssetKind::Rig => Self::Rig(Handle::new(slot)),
            AssetKind::Shape => Self::Shape(Handle::new(slot)),
        }
    }

    pub(crate) fn slot(self) -> u32 {
        match self {
            Self::Texture(handle) => handle.slot,
            Self::Model(handle) => handle.slot,
            Self::Rig(handle) => handle.slot,
            Self::Shape(handle) => handle.slot,
        }
    }
}

/// An asset of any kind, for the code that treats all alike.
pub(crate) type AnyAsset = Arc<dyn Any + Send + Sync>;

/// The assets that another one can't be shown without.
pub(crate) type Needs = Vec<(AssetKind, Box<str>)>;

/// An asset that was read from its stored form.
pub(crate) type Read = Result<(AnyAsset, Needs), DecodeError>;

/// The content of a file, and its type.
pub(crate) type FileContent = (ResType, Vec<u8>);

/// An asset as it is stored: in the binary form of its type, and its data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) info: Vec<u8>,
    pub(crate) data: Vec<u8>,
}

/// What [`Convert`] does, for a kind that is only known when the program runs.
pub(crate) struct Converter {
    /// Another number for every change of a converter or of the type it makes.
    version: LazyLock<u64>,
    pub(crate) files: fn(&Layers, &str) -> Result<Vec<Found>, String>,
    pub(crate) convert: fn(&[FileContent]) -> Result<Entry, FormatError>,
    pub(crate) read: fn(&str, &[u8]) -> Read,
    pub(crate) stand_in: fn() -> (AnyAsset, Vec<u8>),
}

impl Converter {
    const fn of<T: Convert>() -> Self {
        Self {
            version: LazyLock::new(|| layout_hash(T::describe()) ^ hash(&(T::KIND, T::VERSION))),
            files: T::files,
            convert: |files| T::convert(files).map(Entry::new),
            read: |name, info| {
                let value = binary::from_bytes::<T>(info)?;
                let needs = value.needs(name);
                Ok((Arc::new(value), needs))
            },
            stand_in: || {
                let (value, data) = T::stand_in();
                (Arc::new(value), data)
            },
        }
    }

    pub(crate) fn for_kind(kind: AssetKind) -> &'static Self {
        static ALL: [Converter; AssetKind::COUNT] =
            [Converter::of::<Texture>(), Converter::of::<Model>(), Converter::of::<Rig>(), Converter::of::<Shape>()];
        &ALL[kind as usize]
    }

    pub(crate) fn version(&self) -> u64 {
        *self.version
    }
}

impl Entry {
    fn new<T: Convert>((value, data): (T, Vec<u8>)) -> Self {
        Self { info: binary::to_bytes(&value), data }
    }
}

impl Convert for Texture {
    const KIND: AssetKind = AssetKind::Texture;
    const VERSION: u32 = 1;

    fn files(layers: &Layers, name: &str) -> Result<Vec<Found>, String> {
        if name.starts_with(Model::OURS) {
            return Ok(vec![layers.find_our_picture(name).ok_or_else(|| format!("picture {name}"))?]);
        }
        let picture = layers.find_texture(name).ok_or_else(|| format!("{name}.tpc and {name}.tga"))?;
        let settings = layers.find_settings(name, &picture);
        Ok([picture].into_iter().chain(settings).collect())
    }

    fn convert(files: &[FileContent]) -> Result<(Self, Vec<u8>), FormatError> {
        let read = |(kind, bytes): &FileContent| Picture::read(*kind, bytes);
        let picture = read(&files[0])?;
        if files[0].0 == ResType::PNG {
            return convert::our_picture(&picture);
        }
        let beside = match files.get(1) {
            Some((ResType::TXI, text)) => Some(Txi::read(text)),
            Some(covered) => read(covered)?.settings,
            None => None,
        };
        let settings = beside.or_else(|| picture.settings.clone()).unwrap_or_default();
        convert::texture(picture, settings)
    }

    fn needs(&self, name: &str) -> Needs {
        let Txi { environment, bumpy_shiny, bump_map, .. } = &self.settings;
        // The area says which texture `default` is.
        let others =
            [environment, bumpy_shiny, bump_map].into_iter().flatten().filter(|name| name.as_str() != "default");
        once_each(named(AssetKind::Texture, others.copied(), name))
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

fn read_model(files: &[FileContent]) -> Result<ke_formats::model::Model, FormatError> {
    ke_formats::model::Model::read(&files[0].1, &files[1].1)
}

/// Names in the files of a model, as needs of the model `own`.
fn named(
    kind: AssetKind,
    names: impl IntoIterator<Item = ResRef>,
    own: &str,
) -> impl Iterator<Item = (AssetKind, Box<str>)> {
    let names = names.into_iter().filter(move |name| !name.is_empty() && name.as_str() != own);
    names.map(move |name| (kind, name.as_str().into()))
}

fn once_each(needs: impl Iterator<Item = (AssetKind, Box<str>)>) -> Needs {
    let needs: BTreeSet<_> = needs.collect();
    needs.into_iter().collect()
}

impl Convert for Model {
    const KIND: AssetKind = AssetKind::Model;
    const VERSION: u32 = 2;

    fn files(layers: &Layers, name: &str) -> Result<Vec<Found>, String> {
        match name.strip_prefix(Self::OURS) {
            Some(own) => Ok(vec![layers.find_ours(own).ok_or_else(|| format!("{own}.glb"))?]),
            None => model_files(layers, name),
        }
    }

    fn convert(files: &[FileContent]) -> Result<(Self, Vec<u8>), FormatError> {
        if let [(ResType::GLB, file)] = files {
            return convert::gltf(file);
        }
        Ok(convert::model(&read_model(files)?))
    }

    fn needs(&self, name: &str) -> Needs {
        let materials = self.meshes.iter().map(|mesh| &mesh.material);
        if name.starts_with(Self::OURS) {
            let own = materials.filter_map(|material| material.own.as_ref());
            let pictures =
                own.flat_map(|own| [own.color_picture, own.normal_picture, own.matter_picture, own.glow_picture]);
            let names = pictures.flatten().map(|number| Self::picture_name(name, number));
            return once_each(names.map(|name| (AssetKind::Texture, name.into())));
        }
        let textures = materials.flat_map(|material| [material.texture, material.lightmap]).flatten();
        let rig = (AssetKind::Rig, name.into());
        once_each(named(AssetKind::Texture, textures, "").chain([rig]))
    }

    fn stand_in() -> (Self, Vec<u8>) {
        convert::model(&stand_in::model())
    }
}

impl Convert for Rig {
    const KIND: AssetKind = AssetKind::Rig;
    const VERSION: u32 = 1;

    fn files(layers: &Layers, name: &str) -> Result<Vec<Found>, String> {
        model_files(layers, name)
    }

    fn convert(files: &[FileContent]) -> Result<(Self, Vec<u8>), FormatError> {
        Ok((Self::new(read_model(files)?), Vec::new()))
    }

    fn needs(&self, name: &str) -> Needs {
        let (mut textures, mut models) = (Vec::new(), Vec::new());
        for node in &self.model().nodes {
            match &node.kind {
                NodeKind::Light(light) => textures.extend(light.flares.iter().filter_map(|flare| flare.texture)),
                NodeKind::Emitter(emitter) => {
                    textures.extend([emitter.texture, emitter.depth_texture].into_iter().flatten());
                    models.extend(emitter.chunk);
                }
                NodeKind::Reference(reference) => models.extend(reference.model),
                NodeKind::Dummy | NodeKind::Mesh(_) | NodeKind::Camera => {}
            }
        }
        let above = named(AssetKind::Rig, self.model().supermodel, name);
        once_each(above.chain(named(AssetKind::Texture, textures, "")).chain(named(AssetKind::Model, models, name)))
    }

    fn stand_in() -> (Self, Vec<u8>) {
        (Self::new(stand_in::model()), Vec::new())
    }
}

impl Convert for Shape {
    const KIND: AssetKind = AssetKind::Shape;
    const VERSION: u32 = 1;

    fn files(layers: &Layers, name: &str) -> Result<Vec<Found>, String> {
        model_files(layers, name)
    }

    fn convert(files: &[FileContent]) -> Result<(Self, Vec<u8>), FormatError> {
        Ok((convert::shape(&read_model(files)?), Vec::new()))
    }

    fn needs(&self, _: &str) -> Needs {
        Vec::new()
    }

    fn stand_in() -> (Self, Vec<u8>) {
        (Self::default(), Vec::new())
    }
}
