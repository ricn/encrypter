#![cfg(windows)]

use anyhow::{Context, Result};
use object::{pe::RT_GROUP_ICON, read::pe::PeFile64};

#[test]
fn desktop_executable_provides_the_icon_loaded_by_gpui() -> Result<()> {
    let exe = std::fs::read(env!("CARGO_BIN_EXE_mooseoft-desktop"))?;
    let pe = PeFile64::parse(exe.as_slice())?;
    let resources = pe
        .data_directories()
        .resource_directory(pe.data(), &pe.section_table())?
        .context("desktop executable has no Windows resources")?;
    let groups = resources
        .root()?
        .entries
        .iter()
        .find(|entry| entry.name_or_id().id() == Some(RT_GROUP_ICON))
        .context("desktop executable has no icon group")?
        .data(resources)?
        .table()
        .context("invalid icon group directory")?;
    assert_eq!(
        groups
            .entries
            .first()
            .and_then(|entry| entry.name_or_id().id()),
        Some(1),
        "the shell's first icon must be the one GPUI loads from resource 1"
    );
    Ok(())
}
