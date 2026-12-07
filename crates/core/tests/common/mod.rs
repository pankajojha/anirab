//! Shared helpers for `crates/core` integration tests.
//!
//! Files in `tests/common/` are not compiled as test binaries of their own.
//! Each integration test that needs them adds:
//!
//! ```ignore
//! mod common;
//! use common::strategies::*;
//! ```
//!
//! Not every test binary uses every helper, so dead-code warnings are off.
#![allow(dead_code)]

pub mod strategies;
