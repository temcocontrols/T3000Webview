//! FFI tests — bacnet_ffi.dll integration.
//!
//! This file makes `tests/ffi/` discoverable by Cargo as a test binary.

// The modules below also hold manual probe programs, so not every item is called.
#![allow(dead_code)]

#[path = "ffi/mod.rs"]
mod ffi;
