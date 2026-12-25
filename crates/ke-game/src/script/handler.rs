use std::sync::Arc;

use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_script::{Answer, Args, Continuation, Effect, Event, Fault, Kind, Location, Signature, Talent, Text};

use super::Ctx;

/// An ordinary function that does what a script action asks for.
///
/// Its parameters after the context are the action's, in the order of the declaration, as Rust types. The macro below
/// implements this for functions of up to twelve of them and for the one with fifteen, so a handler never mentions it:
///
/// ```
/// use ke_frame::ObjectId;
/// use ke_game::script::Ctx;
///
/// fn get_is_object_valid(ctx: &mut Ctx, object: ObjectId) -> bool {
///     ctx.world.objects.contains(object)
/// }
/// ```
pub trait Handler<Parameters>: Send + Sync + 'static {
    /// Calls the function with the arguments of a script.
    ///
    /// # Errors
    ///
    /// Fails when the arguments don't fit the function, or when the function itself does.
    fn call(&self, ctx: &mut Ctx<'_>, args: &Args) -> Result<Answer, Fault>;

    /// Whether the function takes and returns what the action declares.
    fn fits(signature: &Signature) -> bool;
}

/// A type that a handler can take as a parameter.
pub trait Argument: Sized {
    /// Its type in the declaration of the action.
    const KIND: Kind;
    /// Whether the declaration of a game may lack it.
    const OPTIONAL: bool = false;

    /// Takes the argument with this position.
    ///
    /// # Errors
    ///
    /// Fails when there is none or it has another type.
    fn take(args: &Args, index: usize) -> Result<Self, Fault>;
}

/// A type that a handler can return.
pub trait Returned {
    /// Its type in the declaration of the action.
    const KIND: Option<Kind>;

    /// Hands it to the script.
    ///
    /// # Errors
    ///
    /// Fails when the handler did.
    fn answer(self) -> Result<Answer, Fault>;
}

macro_rules! argument {
    ($($type:ty: $kind:ident = $read:ident $(. $convert:ident ())*;)+) => {
        $(
            impl Argument for $type {
                const KIND: Kind = Kind::$kind;

                fn take(args: &Args, index: usize) -> Result<Self, Fault> {
                    args.$read(index)$(.map(|value| value.$convert()))*
                }
            }
        )+
    };
}

argument! {
    i32: Int = int;
    bool: Int = bool;
    f32: Float = float;
    Text: String = string.clone();
    ObjectId: Object = object;
    Vec3: Vector = vector;
    Arc<Effect>: Effect = effect.clone();
    Arc<Event>: Event = event.clone();
    Arc<Location>: Location = location.clone();
    Arc<Talent>: Talent = talent.clone();
    Continuation: Command = command.clone();
}

/// An argument that K2 added to an action of K1. In K1 it is `None`.
impl<T: Argument> Argument for Option<T> {
    const KIND: Kind = T::KIND;
    const OPTIONAL: bool = true;

    fn take(args: &Args, index: usize) -> Result<Self, Fault> {
        Ok(T::take(args, index).ok())
    }
}

macro_rules! returned {
    ($($type:ty: $kind:expr;)+) => {
        $(
            impl Returned for $type {
                const KIND: Option<Kind> = $kind;

                fn answer(self) -> Result<Answer, Fault> {
                    Ok(self.into())
                }
            }
        )+
    };
}

returned! {
    (): None;
    i32: Some(Kind::Int);
    bool: Some(Kind::Int);
    f32: Some(Kind::Float);
    Text: Some(Kind::String);
    ObjectId: Some(Kind::Object);
    Vec3: Some(Kind::Vector);
    Effect: Some(Kind::Effect);
    Event: Some(Kind::Event);
    Location: Some(Kind::Location);
    Talent: Some(Kind::Talent);
}

impl<T: Returned> Returned for Result<T, Fault> {
    const KIND: Option<Kind> = T::KIND;

    fn answer(self) -> Result<Answer, Fault> {
        self.and_then(T::answer)
    }
}

/// `None` is what the original answers when it knows nothing: 0, an empty string, no object.
impl<T: Returned> Returned for Option<T> {
    const KIND: Option<Kind> = T::KIND;

    fn answer(self) -> Result<Answer, Fault> {
        self.map_or(Ok(Answer::Unset), T::answer)
    }
}

macro_rules! handler {
    ($($name:ident $index:tt)*) => {
        impl<F, R, $($name,)*> Handler<fn($($name),*) -> R> for F
        where
            F: Fn(&mut Ctx<'_>, $($name),*) -> R + Send + Sync + 'static,
            R: Returned + 'static,
            $($name: Argument + 'static,)*
        {
            fn call(&self, ctx: &mut Ctx<'_>, _args: &Args) -> Result<Answer, Fault> {
                self(ctx, $($name::take(_args, $index)?),*).answer()
            }

            fn fits(signature: &Signature) -> bool {
                let takes: &[(Kind, bool)] = &[$(($name::KIND, $name::OPTIONAL)),*];
                let given = signature.parameters;
                signature.result == R::KIND
                    && given.len() <= takes.len()
                    && takes.iter().zip(given).all(|((kind, _), parameter)| parameter.kind == *kind)
                    && takes[given.len()..].iter().all(|(_, optional)| *optional)
            }
        }
    };
}

handler! {}
handler! { A 0 }
handler! { A 0 B 1 }
handler! { A 0 B 1 C 2 }
handler! { A 0 B 1 C 2 D 3 }
handler! { A 0 B 1 C 2 D 3 E 4 }
handler! { A 0 B 1 C 2 D 3 E 4 G 5 }
handler! { A 0 B 1 C 2 D 3 E 4 G 5 H 6 }
handler! { A 0 B 1 C 2 D 3 E 4 G 5 H 6 I 7 }
handler! { A 0 B 1 C 2 D 3 E 4 G 5 H 6 I 7 J 8 }
handler! { A 0 B 1 C 2 D 3 E 4 G 5 H 6 I 7 J 8 K 9 }
handler! { A 0 B 1 C 2 D 3 E 4 G 5 H 6 I 7 J 8 K 9 L 10 }
handler! { A 0 B 1 C 2 D 3 E 4 G 5 H 6 I 7 J 8 K 9 L 10 M 11 }
handler! { A 0 B 1 C 2 D 3 E 4 G 5 H 6 I 7 J 8 K 9 L 10 M 11 N 12 O 13 P 14 }
