//! The simulation of both games, in fixed steps of 1/60 s.
//!
//! Its state lives in one world and in nothing else. The same start, inputs and random seeds give the same state at
//! every step.

#![forbid(unsafe_code)]
