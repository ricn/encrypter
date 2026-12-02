//! Plan a collection before creating output. Reopen each component without following links.
use crate::{
    CollectionIndex,
    collection::{IndexBuilder, entry_parent},
};
use anyhow::{Context, Result, ensure};
use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
use cap_std::{
    ambient_authority,
    fs::{Dir, OpenOptions},
};
use std::{
    collections::HashMap,
    io::{self, Read, Write},
    path::PathBuf,
};
use tar::{Builder, EntryType, Header};

pub struct Collection {
    bases: Vec<Dir>,
    origins: Vec<usize>,
    index: CollectionIndex,
    name: String,
    staging_bytes: u64,
}

impl Collection {
    /// Use for one directory or multiple selected paths. A single directory becomes the export root.
    pub fn from_paths(paths: &[PathBuf]) -> Result<Self> {
        ensure!(!paths.is_empty(), "choose files or folders first");
        let mut plan = Plan::default();
        let mut bases = Vec::new();
        let mut parents = HashMap::new();
        let mut name = "Files".to_owned();
        for path in paths {
            let absolute = std::path::absolute(path)?;
            let absolute = if absolute.file_name().is_none() {
                absolute.canonicalize()?
            } else {
                absolute
            };
            let parent = absolute.parent().unwrap_or(&absolute);
            let base = match parents.get(parent) {
                Some(&i) => i,
                None => {
                    let i = bases.len();
                    bases.push(Dir::open_ambient_dir(parent, ambient_authority())?);
                    parents.insert(parent.to_owned(), i);
                    i
                }
            };
            let basename = absolute
                .file_name()
                .map(|n| n.to_str().context("collection names must be UTF-8"))
                .transpose()?;
            if paths.len() == 1 {
                let folder = match basename {
                    Some(n) => {
                        crate::check_basename(n)?;
                        name = n.to_owned();
                        bases[base].open_dir_nofollow(n)?
                    }
                    None => bases[base].try_clone()?,
                };
                bases[base] = folder;
                plan.walk(&bases[base], base, None)?;
            } else {
                let basename = basename.context("choose a named folder when combining inputs")?;
                plan.walk(&bases[base], base, Some(basename))?;
            }
        }
        let index = plan.index.finish();
        // One 512-byte header per member, optional GNU long name, padded body, two end blocks.
        let mut staging_bytes = 1024u64;
        for entry in index.entries() {
            let path_length = entry.path().len() as u64;
            let long_name = if path_length > 100 {
                512 + (path_length + 1).next_multiple_of(512)
            } else {
                0
            };
            let padded = entry
                .size()
                .unwrap_or(0)
                .checked_next_multiple_of(512)
                .context("collection too large")?;
            staging_bytes = staging_bytes
                .checked_add(512 + long_name)
                .and_then(|n| n.checked_add(padded))
                .context("collection too large")?;
        }
        Ok(Self {
            bases,
            origins: plan.origins,
            index,
            name,
            staging_bytes,
        })
    }

    pub fn suggested_name(&self) -> &str {
        &self.name
    }

    pub fn file_count(&self) -> usize {
        self.index.file_count()
    }

    pub fn byte_length(&self) -> u64 {
        self.index.byte_length()
    }

    /// Includes tar headers, long names, padding and both end blocks.
    pub fn staging_bytes(&self) -> u64 {
        self.staging_bytes
    }

    pub(crate) fn write_to(&self, out: &mut dyn Write) -> Result<()> {
        let mut tar = Builder::new(out);
        for (entry, &base) in self.index.entries().iter().zip(&self.origins) {
            let path = entry.path();
            let (dir, name) = entry_parent(&self.bases[base], path)?;
            let mut header = Header::new_gnu();
            header.set_mode(if entry.is_dir() { 0o700 } else { 0o600 });
            header.set_uid(0);
            header.set_gid(0);
            header.set_mtime(0);
            header.set_size(entry.size().unwrap_or(0));
            if let Some(size) = entry.size() {
                let mut options = OpenOptions::new();
                options.read(true).follow(FollowSymlinks::No);
                #[cfg(unix)]
                {
                    use cap_std::fs::OpenOptionsExt;
                    options.custom_flags(libc::O_NONBLOCK);
                }
                let mut file = dir
                    .open_with(name, &options)
                    .with_context(|| format!("open {path}"))?;
                let meta = file.metadata()?;
                ensure!(
                    meta.is_file() && meta.len() == size,
                    "file changed since selection: {path}"
                );
                let mut contents = (&mut file).take(size);
                header.set_entry_type(EntryType::Regular);
                tar.append_data(&mut header, path, &mut contents)?;
                ensure!(
                    contents.limit() == 0 && file.read(&mut [0])? == 0,
                    "file changed while reading: {path}"
                );
            } else {
                dir.open_dir_nofollow(name)
                    .with_context(|| format!("open folder {path}"))?;
                header.set_entry_type(EntryType::Directory);
                tar.append_data(&mut header, path, io::empty())?;
            }
        }
        Ok(tar.finish()?)
    }
}

#[derive(Default)]
struct Plan {
    index: IndexBuilder,
    origins: Vec<usize>,
}

impl Plan {
    fn walk(&mut self, root: &Dir, base: usize, selected: Option<&str>) -> Result<()> {
        let mut pending = Vec::new();
        if let Some(name) = selected {
            self.visit(root, base, "", name, &mut pending)?;
        } else {
            pending.push(String::new());
        }
        while let Some(prefix) = pending.pop() {
            let dir = if prefix.is_empty() {
                root.try_clone()?
            } else {
                let (parent, name) = entry_parent(root, &prefix)?;
                parent.open_dir_nofollow(name)?
            };
            for item in dir.entries()? {
                let name = item?.file_name();
                self.visit(
                    &dir,
                    base,
                    &prefix,
                    name.to_str().context("collection names must be UTF-8")?,
                    &mut pending,
                )?;
            }
        }
        Ok(())
    }

    fn visit(
        &mut self,
        dir: &Dir,
        base: usize,
        prefix: &str,
        name: &str,
        pending: &mut Vec<String>,
    ) -> Result<()> {
        // Validate the native component before joining it into an archive path.
        crate::check_basename(name)
            .with_context(|| format!("unsupported collection name {name:?}"))?;
        let path = if prefix.is_empty() {
            name.to_owned()
        } else {
            format!("{prefix}/{name}")
        };
        let meta = dir
            .symlink_metadata(name)
            .with_context(|| format!("inspect {path}"))?;
        ensure!(
            meta.is_file() || meta.is_dir(),
            "select regular files and folders only: {path}"
        );
        #[cfg(windows)]
        {
            use cap_std::fs::MetadataExt;
            ensure!(
                meta.file_attributes() & 0x400 == 0,
                "unsupported reparse point: {path}"
            );
        }
        self.index
            .add(path.clone(), 0, meta.is_file().then_some(meta.len()))?;
        self.origins.push(base);
        if meta.is_dir() {
            pending.push(path);
        }
        Ok(())
    }
}
