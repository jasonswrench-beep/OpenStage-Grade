// SPDX-License-Identifier: Apache-2.0
//! Stands in for the `colored` crate (MPL 2.0), so that it is not built into Grade. The grammar engine's number library names it for a
//! debugging printout that Grade never uses. Written for this project; it holds none of that crate's code. Text passes through unchanged.

pub trait Colorize: Sized {
    fn bold(self) -> Self {
        self
    }
    fn green(self) -> Self {
        self
    }
    fn yellow(self) -> Self {
        self
    }
    fn red(self) -> Self {
        self
    }
}

impl Colorize for &str {}
