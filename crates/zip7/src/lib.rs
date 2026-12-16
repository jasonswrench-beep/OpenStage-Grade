// SPDX-License-Identifier: Apache-2.0
//! Stands in for zip 7, asked for by candle-core, which is listed in Cargo.lock but not built. Versions before 9.0.5 have known security
//! faults, so the fixed version answers instead. Remove once nothing asks for zip 7.

pub use fixed::*;
