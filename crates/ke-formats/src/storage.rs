use std::fs::File;
use std::io;
use std::os::windows::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::{FormatError, ReadError};

/// A file, or a part of one, that any thread reads by position.
#[derive(Clone, Debug)]
pub(crate) struct Storage {
    content: Arc<Content>,
    /// Shown in errors. A part adds its own name.
    path: PathBuf,
    start: u64,
    length: u64,
}

#[derive(Debug)]
enum Content {
    File(File),
    Memory(Vec<u8>),
}

impl Storage {
    pub(crate) fn open(path: &Path) -> Result<Self, ReadError> {
        let open = || {
            let file = File::open(path)?;
            let length = file.metadata()?.len();
            io::Result::Ok((file, length))
        };
        let (file, length) = open().map_err(|cause| ReadError::File { path: path.into(), cause })?;
        Ok(Self { content: Arc::new(Content::File(file)), path: path.into(), start: 0, length })
    }

    pub(crate) fn in_memory(path: PathBuf, bytes: Vec<u8>) -> Self {
        let length = bytes.len() as u64;
        Self { content: Arc::new(Content::Memory(bytes)), path, start: 0, length }
    }

    /// The `length` bytes at `offset`, which must lie inside, as a file of its own.
    pub(crate) fn part(&self, name: String, offset: u32, length: u32) -> Self {
        let start = self.start + u64::from(offset);
        Self { content: self.content.clone(), path: self.path.join(name), start, length: length.into() }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn length(&self) -> u64 {
        self.length
    }

    /// The `length` bytes at `offset`, or fewer where the file ends before.
    pub(crate) fn read(&self, offset: u32, length: u64) -> Result<Vec<u8>, ReadError> {
        let offset = u64::from(offset).min(self.length);
        let length = length.min(self.length - offset) as usize;
        let start = self.start + offset;
        match &*self.content {
            Content::Memory(bytes) => Ok(bytes[start as usize..][..length].to_vec()),
            Content::File(file) => {
                let mut bytes = vec![0; length];
                read_exactly(file, start, &mut bytes)
                    .map_err(|cause| ReadError::File { path: self.path.clone(), cause })?;
                Ok(bytes)
            }
        }
    }

    /// Turns an error in the content into one that names the file.
    pub(crate) fn damaged(&self, cause: FormatError) -> ReadError {
        ReadError::Format { path: self.path.clone(), cause }
    }
}

fn read_exactly(file: &File, start: u64, bytes: &mut [u8]) -> io::Result<()> {
    let mut done = 0;
    while done < bytes.len() {
        match file.seek_read(&mut bytes[done..], start + done as u64) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(count) => done += count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}
