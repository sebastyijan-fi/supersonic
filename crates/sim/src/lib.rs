//! Supersonic simulator.
//!
//! Drives the real `supersonic-core` logic (signed manifests and
//! revocations, release records, local copies and their serving rules,
//! eviction, neighbour selection and source ordering) over a simulated
//! network and clock. Same scenario, same results, on every machine.
//!
//! What is modelled and what is assumed is written down in
//! `docs/decisions/0016-simulator-model.md`.

pub mod config;
pub mod crowd;
pub mod engine;
pub mod metrics;
pub mod report;
pub mod rng;
pub mod world;
