//! Service tests — startup, health, integration.
//!
//! This file makes `tests/service/` discoverable by Cargo as a test binary.

// The modules below also hold manual probe programs, so not every item is called.
#![allow(dead_code)]

#[path = "service/mod.rs"]
mod service;
