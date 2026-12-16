// SPDX-License-Identifier: Apache-2.0
//! Stands in for zip 8, asked for by harper-core for its rule packs, which Grade does not use. Versions before 9.0.5 have known security
//! faults, so the fixed version does the work here. Only what harper-core calls is offered. Remove once nothing asks for zip 8.

use std::io::{Read, Result as IoResult, Seek};

pub use fixed::{result, write, CompressionMethod, ZipWriter};

pub struct ZipArchive<R>(fixed::ZipArchive<R>);

impl<R: Read + Seek> ZipArchive<R> {
    pub fn new(reader: R) -> result::ZipResult<Self> {
        fixed::ZipArchive::new(reader).map(Self)
    }

    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Version 9 can refuse a file's name where version 8 always gave one, so a refused name is an error here, before the file is read.
    pub fn by_index(&mut self, i: usize) -> result::ZipResult<ZipFile<'_, R>> {
        let file = self.0.by_index(i)?;
        let name = file.name()?.into_owned();
        Ok(ZipFile { file, name })
    }
}

pub struct ZipFile<'a, R: Read> {
    file: fixed::read::ZipFile<'a, R>,
    name: String,
}

impl<R: Read> ZipFile<'_, R> {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn is_dir(&self) -> bool {
        self.file.is_dir()
    }
}

impl<R: Read> Read for ZipFile<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> IoResult<usize> {
        self.file.read(buf)
    }
}
