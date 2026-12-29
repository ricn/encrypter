//! The uncompressed tar profile used by signed collections.
use crate::check_basename;
use anyhow::{Context, Result, ensure};
use cap_fs_ext::DirExt;
use cap_std::{
    ambient_authority,
    fs::{Dir, OpenOptions},
};
use caseless::Caseless;
use std::{
    collections::HashMap,
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
};
use tar::{Archive, EntryType};
use unicode_normalization::UnicodeNormalization;

pub(crate) const MAX_PATH: usize = 4096;
const MAX_ENTRIES: usize = 100_000;
const MAX_PATH_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug)]
pub struct CollectionEntry {
    path: String,
    offset: u64,
    size: Option<u64>,
}

impl CollectionEntry {
    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn is_dir(&self) -> bool {
        self.size.is_none()
    }

    pub(crate) fn size(&self) -> Option<u64> {
        self.size
    }
}

#[derive(Default, Debug)]
pub struct CollectionIndex {
    entries: Vec<CollectionEntry>,
    files: usize,
    bytes: u64,
}

impl CollectionIndex {
    pub fn entries(&self) -> &[CollectionEntry] {
        &self.entries
    }

    pub fn file_count(&self) -> usize {
        self.files
    }

    pub fn byte_length(&self) -> u64 {
        self.bytes
    }

    /// Estimated space for the extracted tree, including partially filled allocation units.
    pub fn allocation_bytes(&self, unit: u64) -> u64 {
        let unit = unit.max(1);
        self.entries.iter().fold(0u64, |total, entry| {
            let bytes = entry.size.unwrap_or(unit);
            total.saturating_add(bytes.div_ceil(unit).saturating_mul(unit))
        })
    }

    /// The caller supplies the complete authenticated tar payload and its signed length.
    pub fn read(source: impl Read, length: u64) -> Result<Self> {
        let mut archive = Archive::new(source);
        let index = Self::index_entries(archive.entries()?, length)?;
        Self::check_trailer(archive.into_inner())?;
        Ok(index)
    }

    /// Skip over authenticated file bodies when the payload is a seekable staging file.
    pub fn read_seekable(source: impl Read + Seek, length: u64) -> Result<Self> {
        let mut archive = Archive::new(source);
        let index = Self::index_entries(archive.entries_with_seek()?, length)?;
        Self::check_trailer(archive.into_inner())?;
        Ok(index)
    }

    fn index_entries<R: Read>(entries: tar::Entries<'_, R>, length: u64) -> Result<Self> {
        let mut builder = IndexBuilder::default();
        let mut long_name = None;
        let mut end = 0;
        // Handle the one supported GNU extension ourselves to bound its allocation.
        for entry in entries.raw(true) {
            let mut entry = entry?;
            let offset = entry.raw_file_position();
            let size = entry.size();
            end = offset
                .checked_add(
                    size.checked_next_multiple_of(512)
                        .context("tar size overflow")?,
                )
                .context("tar size overflow")?;
            ensure!(end <= length, "truncated collection");
            let kind = entry.header().entry_type();
            if kind == EntryType::GNULongName {
                ensure!(
                    long_name.is_none() && (1..=MAX_PATH as u64 + 1).contains(&size),
                    "invalid tar long name"
                );
                let mut bytes = Vec::new();
                entry.read_to_end(&mut bytes)?;
                ensure!(bytes.pop() == Some(0), "unterminated tar long name");
                long_name = Some(String::from_utf8(bytes)?);
                continue;
            }
            ensure!(
                kind == EntryType::Regular || (kind == EntryType::Directory && size == 0),
                "collections support only regular files and folders"
            );
            let path = match long_name.take() {
                Some(name) => name,
                None => std::str::from_utf8(&entry.header().path_bytes())?.to_owned(),
            };
            builder.add(path, offset, kind.is_file().then_some(size))?;
        }
        // The iterator consumed the first zero header.
        ensure!(
            long_name.is_none() && length.checked_sub(end) == Some(1024),
            "invalid end of collection"
        );
        Ok(builder.finish())
    }

    fn check_trailer(mut source: impl Read) -> Result<()> {
        let mut last = [0; 512];
        source.read_exact(&mut last)?;
        ensure!(
            last == [0; 512] && source.read(&mut [0])? == 0,
            "invalid end of collection"
        );
        Ok(())
    }

    /// Destination must be a newly created private staging directory.
    pub fn extract_into(&self, source: &mut File, directory: &Path) -> Result<()> {
        self.extract_into_dir(
            source,
            &Dir::open_ambient_dir(directory, ambient_authority())?,
        )
    }

    /// Write relative to the private directory opened by the publisher.
    pub fn extract_into_dir(&self, source: &mut File, base: &Dir) -> Result<()> {
        self.extract_into_dir_with(source, base, |src, out, _| io::copy(src, out))
    }

    pub fn extract_into_dir_with(
        &self,
        source: &mut File,
        base: &Dir,
        mut copy: impl FnMut(&mut dyn Read, &mut File, u64) -> io::Result<u64>,
    ) -> Result<()> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(not(windows))]
        let mut folder = cap_std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use cap_std::fs::{DirBuilderExt, OpenOptionsExt};
            options.mode(0o600);
            folder.mode(0o700);
        }
        for entry in &self.entries {
            let (parent, name) = entry_parent(base, &entry.path)?;
            if let Some(size) = entry.size {
                source.seek(SeekFrom::Start(entry.offset))?;
                let mut file = parent
                    .open_with(name, &options)
                    .with_context(|| format!("create {}", entry.path))?
                    .into_std();
                ensure!(
                    copy(&mut source.take(size), &mut file, size)? == size,
                    "truncated staged file"
                );
                file.sync_all()?;
            } else {
                #[cfg(windows)]
                let created = fs_at::OpenOptions::default()
                    .create_new(true)
                    .mkdir_at(&parent.into_std_file(), name);
                #[cfg(not(windows))]
                let created = parent.create_dir_with(name, &folder);
                created.with_context(|| format!("create folder {}", entry.path))?;
            }
        }
        Ok(())
    }
}

/// Resolve a validated archive path from an anchored directory, one component at a time.
pub(crate) fn entry_parent<'a>(base: &Dir, path: &'a str) -> Result<(Dir, &'a str)> {
    let mut parent = base.try_clone()?;
    let mut parts = path.split('/');
    let name = parts.next_back().context("missing collection path")?;
    for component in parts {
        parent = parent
            .open_dir_nofollow(component)
            .with_context(|| format!("open parent of {path}"))?;
    }
    Ok((parent, name))
}

#[derive(Default)]
pub(crate) struct IndexBuilder {
    index: CollectionIndex,
    paths: HashMap<String, usize>,
    path_bytes: usize,
}

impl IndexBuilder {
    pub(crate) fn add(&mut self, path: String, offset: u64, size: Option<u64>) -> Result<()> {
        ensure!(
            path.len() <= MAX_PATH && path.split('/').count() <= 128,
            "collection path too long or deep"
        );
        let (parent, name) = path
            .rsplit_once('/')
            .map_or((None, path.as_str()), |(p, n)| (Some(p), n));
        check_basename(name).with_context(|| format!("unsupported collection name {name:?}"))?;
        let key = |p: &str| p.nfd().default_case_fold().nfd().collect::<String>();
        if let Some(parent) = parent {
            let dir = self
                .paths
                .get(&key(parent))
                .map(|&i| &self.index.entries[i]);
            ensure!(
                dir.is_some_and(|e| e.is_dir() && e.path == parent),
                "missing or conflicting parent for {path:?}"
            );
        }
        self.path_bytes += path.len();
        let count = self.index.entries.len();
        ensure!(
            count < MAX_ENTRIES && self.path_bytes <= MAX_PATH_BYTES,
            "collection has too many entries or path bytes"
        );
        ensure!(
            self.paths.insert(key(&path), count).is_none(),
            "conflicting collection path {path:?}"
        );
        if let Some(size) = size {
            self.index.bytes = self
                .index
                .bytes
                .checked_add(size)
                .context("collection too large")?;
            self.index.files += 1;
        }
        self.index
            .entries
            .push(CollectionEntry { path, offset, size });
        Ok(())
    }

    pub(crate) fn finish(self) -> CollectionIndex {
        self.index
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tar::{Builder, Header};

    fn entries(names: &[(&str, EntryType)]) -> Vec<u8> {
        let mut tar = Builder::new(Vec::new());
        for &(name, kind) in names {
            let mut h = Header::new_gnu();
            h.as_gnu_mut().unwrap().name[..name.len()].copy_from_slice(name.as_bytes());
            h.set_entry_type(kind);
            h.set_size(0);
            h.set_cksum();
            tar.append(&h, io::empty()).unwrap();
        }
        tar.into_inner().unwrap()
    }

    #[test]
    fn both_indexers_check_unsigned_and_legacy_tar_checksums() -> Result<()> {
        let name = "café.txt";
        let mut bytes = entries(&[(name, EntryType::Regular)]);
        let mut header = Header::from_byte_slice(&bytes[..512]).clone();
        let unsigned = header.cksum()?;
        // Historical tar writers summed signed bytes, counting the checksum field as spaces.
        header.as_old_mut().cksum.fill(b' ');
        let signed: i32 = header.as_bytes().iter().map(|&b| i32::from(b as i8)).sum();
        let legacy = u32::try_from(signed)?;
        assert_ne!(unsigned, legacy);

        for (sum, valid) in [(unsigned, true), (legacy, true), (unsigned + 1, false)] {
            header
                .as_old_mut()
                .cksum
                .copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
            bytes[..512].copy_from_slice(header.as_bytes());
            let length = bytes.len() as u64;
            for result in [
                CollectionIndex::read(&bytes[..], length),
                CollectionIndex::read_seekable(io::Cursor::new(&bytes), length),
            ] {
                assert_eq!(result.is_ok(), valid, "checksum {sum:o}: {result:?}");
                if let Ok(index) = result {
                    assert_eq!(index.entries().len(), 1);
                    assert_eq!(index.entries()[0].path(), name);
                    assert_eq!(index.entries()[0].size(), Some(0));
                }
            }
        }
        Ok(())
    }

    #[test]
    fn seekable_index_reads_headers_and_trailer_and_skips_member_data() -> Result<()> {
        struct CountReads {
            data: io::Cursor<Vec<u8>>,
            bytes_read: usize,
        }
        impl Read for CountReads {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                let read = self.data.read(buf)?;
                self.bytes_read += read;
                Ok(read)
            }
        }
        impl Seek for CountReads {
            fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
                self.data.seek(pos)
            }
        }

        let mut tar = Builder::new(Vec::new());
        let mut header = Header::new_gnu();
        let size = 1024 * 1024 + 1;
        header.set_size(size);
        tar.append_data(&mut header, "member", io::repeat(7).take(size))?;
        let data = tar.into_inner()?;
        let length = data.len() as u64;
        let mut reader = CountReads {
            data: io::Cursor::new(data),
            bytes_read: 0,
        };
        let index = CollectionIndex::read_seekable(&mut reader, length)?;
        assert_eq!(index.entries()[0].path(), "member");
        assert_eq!(index.byte_length(), size);
        assert_eq!(reader.bytes_read, 3 * 512);

        reader.data.get_mut().truncate(4096);
        reader.rewind()?;
        assert!(CollectionIndex::read_seekable(&mut reader, length).is_err());
        Ok(())
    }

    #[test]
    fn only_portable_unambiguous_relative_trees_are_accepted() {
        use EntryType::{Directory, Regular};
        for name in [
            "/outside",
            "../outside",
            "C:/outside",
            "a\\b",
            "CON.txt",
            ".",
            "a/b",
        ] {
            let bytes = entries(&[(name, Regular)]);
            assert!(
                CollectionIndex::read(&bytes[..], bytes.len() as u64).is_err(),
                "{name}"
            );
        }
        for kind in [
            EntryType::Symlink,
            EntryType::Link,
            EntryType::Fifo,
            EntryType::GNUSparse,
            EntryType::XHeader,
        ] {
            let bytes = entries(&[("entry", kind)]);
            assert!(CollectionIndex::read(&bytes[..], bytes.len() as u64).is_err());
        }
        for pairs in [
            [("a", Directory), ("a", Regular)],
            [("a", Regular), ("a/b", Regular)],
            [("A", Directory), ("a/b", Regular)],
            [("a", Regular), ("A", Regular)],
            [("Straße", Regular), ("STRASSE", Regular)],
            [("café", Regular), ("cafe\u{301}", Regular)],
        ] {
            let bytes = entries(&pairs);
            assert!(CollectionIndex::read(&bytes[..], bytes.len() as u64).is_err());
        }
        let bytes = entries(&[("Folder", Directory), ("Folder/a", Regular)]);
        assert!(CollectionIndex::read(&bytes[..], bytes.len() as u64).is_ok());
        let mut damaged = bytes.clone();
        damaged.pop();
        assert!(CollectionIndex::read(&damaged[..], damaged.len() as u64).is_err());
        damaged.push(1);
        assert!(CollectionIndex::read(&damaged[..], damaged.len() as u64).is_err());
        let mut trailing = bytes;
        trailing.extend([0; 512]);
        assert!(CollectionIndex::read(&trailing[..], trailing.len() as u64).is_err());
    }
}
