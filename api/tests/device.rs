//! Device tests — modbus, trend data, multi-device integration.
//!
//! This file makes `tests/device/` discoverable by Cargo as a test binary.

// The modules below also hold manual probe programs, so not every item is called.
#![allow(dead_code)]

#[path = "device/mod.rs"]
mod device;
