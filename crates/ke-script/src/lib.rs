//! The virtual machine for the games' compiled scripts, and the tables of the actions they can call.
//!
//! The machine doesn't know the game world. It calls a [`Host`] with an action and its arguments, and gives the script
//! what the host answers.
//!
//! ```
//! use ke_formats::{Game, ResRef};
//! use ke_frame::ObjectId;
//! use ke_script::{Action, Answer, Args, Fault, Host, Machine, Program};
//!
//! struct Dice;
//!
//! impl Host for Dice {
//!     fn action(&mut self, _: &mut Machine, action: Action, args: &Args) -> Result<Answer, Fault> {
//!         match action {
//!             Action::Random => Ok((args.int(0)? - 1).into()),
//!             _ => Err(Fault::Refused("only knows dice".into())),
//!         }
//!     }
//! }
//!
//! // Pushes 6, calls action 0 with one argument and returns.
//! let file = b"NCS V1.0B\0\0\0\x1a\x04\x03\0\0\0\x06\x05\0\0\0\x01\x20\0";
//! let program = Program::read(ResRef::new("roll").expect("short"), file)?;
//! let outcome = Machine::new(Game::K1).run(&mut Dice, &program, ObjectId::INVALID);
//! assert_eq!(outcome.returned(), Some(5));
//! # Ok::<(), ke_formats::FormatError>(())
//! ```

#![forbid(unsafe_code)]

mod action;
mod calculate;
mod call;
mod fault;
mod machine;
mod program;
mod random;
mod save;
mod text;
mod value;

pub use action::{Action, Constant, Parameter, Signature, signatures};
pub use calculate::{CALCULATED, calculate, hours_to_seconds};
pub use call::{Answer, Args, Argument};
pub use fault::{Fault, ScriptError};
pub use machine::{Continuation, Host, Machine, Outcome};
pub use program::Program;
pub use random::Random;
pub use text::Text;
pub use value::{Effect, Event, Kind, Location, Talent, Value};
