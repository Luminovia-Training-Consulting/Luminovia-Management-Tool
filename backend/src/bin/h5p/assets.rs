#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
};

struct Asset {
    path: PathBuf,
    #[cfg(unix)]
    device: u64,
    #[cfg(unix)]
    inode: u64,
    length: u64,
    #[cfg(unix)]
    changed: (i64, i64),
    #[cfg(not(unix))]
    modified: Option<std::time::SystemTime>,
    mime: &'static str,
}

pub(super) struct Assets {
    files: HashMap<String, Asset>,
}

impl Assets {
    pub(super) fn load(root: &Path) -> io::Result<Self> {
        let root = fs::canonicalize(root)?;
        let mut files = HashMap::new();
        for name in [
            "index.html",
            "launch.mjs",
            "virtual-files.js",
            "content-policy.mjs",
            "catalogue.json",
        ] {
            register(&root, Path::new(name), name, &mut files)?;
            if !files.contains_key(name) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("missing or invalid H5P asset: {name}"),
                ));
            }
        }
        for directory in ["player", "libraries"] {
            register_tree(
                &root,
                &root.join(directory),
                Path::new(directory),
                &mut files,
            )?;
        }
        Ok(Self { files })
    }

    pub(super) async fn open(
        &self,
        route: &str,
    ) -> io::Result<Option<(tokio::fs::File, u64, &'static str)>> {
        let Some(asset) = self.files.get(route) else {
            return Ok(None);
        };
        #[cfg(unix)]
        let file = {
            // O_NOFOLLOW rejects a swapped final-component symlink; O_NONBLOCK
            // prevents a swapped FIFO from hanging the request. The identity check
            // catches replacement of any intermediate path component as well.
            tokio::fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(&asset.path)
                .await?
        };
        #[cfg(not(unix))]
        let file = {
            let link_meta = fs::symlink_metadata(&asset.path)?;
            if link_meta.file_type().is_symlink() {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "symlink asset refused",
                ));
            }
            tokio::fs::OpenOptions::new()
                .read(true)
                .open(&asset.path)
                .await?
        };
        let metadata = file.metadata().await?;
        #[cfg(unix)]
        let unchanged = metadata.is_file()
            && metadata.dev() == asset.device
            && metadata.ino() == asset.inode
            && metadata.len() == asset.length
            && (metadata.ctime(), metadata.ctime_nsec()) == asset.changed;
        #[cfg(not(unix))]
        let unchanged = metadata.is_file()
            && metadata.len() == asset.length
            && metadata.modified().ok() == asset.modified;
        if !unchanged {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "asset changed",
            ));
        }
        Ok(Some((file, metadata.len(), asset.mime)))
    }
}

fn register(
    root: &Path,
    relative: &Path,
    route: &str,
    files: &mut HashMap<String, Asset>,
) -> io::Result<()> {
    let path = root.join(relative);
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    index(path, route, &metadata, files);
    Ok(())
}

fn index(path: PathBuf, route: &str, metadata: &fs::Metadata, files: &mut HashMap<String, Asset>) {
    if !metadata.file_type().is_file() {
        return;
    }
    let Some(mime) = super::policy::mime(&path) else {
        return;
    };
    files.insert(
        route.to_owned(),
        Asset {
            path,
            #[cfg(unix)]
            device: metadata.dev(),
            #[cfg(unix)]
            inode: metadata.ino(),
            length: metadata.len(),
            #[cfg(unix)]
            changed: (metadata.ctime(), metadata.ctime_nsec()),
            #[cfg(not(unix))]
            modified: metadata.modified().ok(),
            mime,
        },
    );
}

fn register_tree(
    root: &Path,
    directory: &Path,
    relative: &Path,
    files: &mut HashMap<String, Asset>,
) -> io::Result<()> {
    if !fs::symlink_metadata(directory)?.file_type().is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid H5P asset directory",
        ));
    }
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry.file_name();
        let child_relative = relative.join(&name);
        let child = root.join(&child_relative);
        let metadata = fs::symlink_metadata(&child)?;
        if metadata.file_type().is_dir() {
            register_tree(root, &child, &child_relative, files)?;
        } else if metadata.file_type().is_file() {
            let Some(route) = child_relative.to_str() else {
                continue;
            };
            if !route.contains('\\') {
                index(child, route, &metadata, files);
            }
        }
    }
    Ok(())
}
