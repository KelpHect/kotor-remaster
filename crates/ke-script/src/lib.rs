//! The virtual machine for the games' compiled scripts, and the tables of the actions they can call.
//!
//! The machine doesn't know the game world. It calls a host with an action number and typed arguments.

#![forbid(unsafe_code)]
