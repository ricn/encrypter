use gpui::{AssetSource, SharedString};
use gpui_component::IconNamed;
use gpui_component_assets::Assets;
use std::borrow::Cow;

#[derive(Clone, Copy)]
pub struct Artwork {
    pub path: &'static str,
    bytes: &'static [u8],
}

impl IconNamed for Artwork {
    fn path(self) -> SharedString {
        self.path.into()
    }
}

macro_rules! artwork {
    ($($name:ident => $path:literal),+ $(,)?) => {
        $(pub const $name: Artwork = Artwork {
            path: $path,
            bytes: include_bytes!(concat!("../assets/", $path)),
        };)+
        const ARTWORK: &[Artwork] = &[$($name),+];
    };
}

artwork! {
    MARK => "moose-mark.svg",
    FILE_DESK => "icons/file-desk.svg",
    CONTACTS => "icons/contacts.svg",
    LOCK => "icons/lock.svg",
    OPEN_LETTER => "icons/open-letter.svg",
    IMPORT => "icons/import.svg",
    EXPORT => "icons/export.svg",
    ADDRESS_BOOK_ART => "icons/address-book-art.svg",
    RECOVERY_ART => "icons/recovery-art.svg",
    KEYS_ART => "icons/keys-art.svg",
    TERMINAL_ART => "icons/terminal-art.svg",
    INSPECT_ART => "icons/inspect-art.svg",
    PROTECT_ART => "icons/protect-art.svg",
    SHARE_ART => "icons/share-art.svg",
    OPEN_ART => "icons/open-art.svg",
}

pub struct Art;

impl AssetSource for Art {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        match ARTWORK.iter().find(|art| art.path == path) {
            Some(art) => Ok(Some(Cow::Borrowed(art.bytes))),
            None => Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        let mut files = Assets.list(path)?;
        files.extend(
            ARTWORK
                .iter()
                .filter(|art| art.path.starts_with(path))
                .map(|art| art.path.into()),
        );
        Ok(files)
    }
}
