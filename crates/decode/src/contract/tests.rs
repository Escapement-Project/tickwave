//! The contract held to what it promises: whatever reads the input comes in, a decoder gives the
//! same, or breaks a rule at the same place.
//!
//! `kit` runs a decoder over made-up lines, cut into reads every way a host may cut them. `reader`
//! has decoders that call at random. The others each have a decoder with one mistake or habit.

mod bounds;
mod habits;
mod hostile;
mod kit;
mod reader;
mod rules;
mod state;
