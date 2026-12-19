use crate::{APP_ID, WINDOW_TITLE};
use anyhow::{Context, Result, ensure};
use std::{
    env,
    ffi::OsStr,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

// GNOME matches Wayland windows to desktop entries by app ID, even when
// launching the executable directly from an extracted release.
pub fn register_launcher() -> Result<()> {
    let data = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| env::home_dir().map(|home| home.join(".local/share")))
        .filter(|dir| dir.is_absolute())
        .context("missing user data directory")?;
    let system = env::var_os("XDG_DATA_DIRS")
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    register(&data, &system, &env::current_exe()?)
}

fn register(data: &Path, system: &OsStr, exe: &Path) -> Result<()> {
    let entry = format!("applications/{APP_ID}.desktop");
    for dir in std::iter::once(data.to_owned()).chain(env::split_paths(system)) {
        if dir.is_absolute() && dir.join(&entry).try_exists()? {
            return Ok(());
        }
    }

    let command = launcher_command(exe)?;
    let launcher = format!(
        "[Desktop Entry]\nType=Application\nName={WINDOW_TITLE}\nExec={command}\n\
         Icon={APP_ID}\nStartupWMClass={APP_ID}\nCategories=Utility;\n"
    );

    // Install the icon before the launcher. An interrupted install can
    // resume without replacing an existing icon or desktop entry.
    let icons = data.join("icons/hicolor/256x256/apps");
    let icon = icons.join(format!("{APP_ID}.png"));
    if !icon.try_exists()? {
        fs::create_dir_all(icons)?;
        mooseoft_app::publish(&icon, |f| {
            Ok(f.write_all(include_bytes!("../assets/Mooseoft.png"))?)
        })?;
    }
    fs::create_dir_all(data.join("applications"))?;
    mooseoft_app::publish(&data.join(entry), |f| Ok(f.write_all(launcher.as_bytes())?))
}

fn launcher_command(exe: &Path) -> Result<String> {
    let path = exe.to_str().context("non-UTF-8 executable path")?;
    ensure!(
        exe.is_absolute() && !path.contains('=') && !path.contains(char::is_control),
        "unsupported executable path"
    );
    // GLib checks the executable exists before expanding %% to %. For those
    // paths pass the executable as an argument to env, without using a shell.
    let mut command = if path.contains('%') {
        String::from("/usr/bin/env \"")
    } else {
        String::from("\"")
    };
    // Exec quoting and desktop entry string escaping each consume a backslash.
    for c in path.chars() {
        match c {
            '\\' => command.push_str(r"\\\\"),
            '"' | '$' | '`' => {
                command.push_str(r"\\");
                command.push(c);
            }
            '%' => command.push_str("%%"),
            _ => command.push(c),
        }
    }
    command.push('"');
    Ok(command)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_honors_xdg_data_home() -> Result<()> {
        const WORKER: &str = "MOOSEOFT_TEST_LAUNCHER";
        if env::var_os(WORKER).is_some() {
            return register_launcher();
        }
        let home = tempfile::tempdir()?;
        for xdg in [PathBuf::from("relative"), home.path().join("custom")] {
            let status = std::process::Command::new(env::current_exe()?)
                .args(["--exact", "linux::tests::launcher_honors_xdg_data_home"])
                .current_dir(home.path())
                .env(WORKER, "1")
                .env("HOME", home.path())
                .env("XDG_DATA_HOME", &xdg)
                .env("XDG_DATA_DIRS", home.path().join("system"))
                .status()?;
            assert!(status.success());
            let data = if xdg.is_absolute() {
                xdg
            } else {
                home.path().join(".local/share")
            };
            assert!(
                data.join(format!("applications/{APP_ID}.desktop"))
                    .is_file()
            );
        }
        Ok(())
    }

    #[test]
    fn first_launch_registers_the_window_id_and_icon() -> Result<()> {
        let home = tempfile::tempdir()?;
        let data = home.path().join("user data");
        let system = home.path().join("system");
        let exe = home.path().join("Mooseoft Encrypter/mooseoft-desktop");
        register(&data, system.as_os_str(), &exe)?;
        let entry = data.join(format!("applications/{APP_ID}.desktop"));
        assert!(entry.is_file(), "missing GNOME launcher");
        let launcher = fs::read_to_string(&entry)?;
        for field in [
            format!("Name={WINDOW_TITLE}"),
            format!("Exec=\"{}\"", exe.display()),
            format!("Icon={APP_ID}"),
            format!("StartupWMClass={APP_ID}"),
        ] {
            assert!(launcher.lines().any(|line| line == field));
        }
        let icon = data.join(format!("icons/hicolor/256x256/apps/{APP_ID}.png"));
        assert!(fs::read(&icon)?.starts_with(b"\x89PNG\r\n\x1a\n"));

        // Resume after the icon was installed but before the launcher appeared.
        fs::remove_file(&entry)?;
        fs::write(&icon, b"custom icon")?;
        register(&data, system.as_os_str(), &exe)?;
        assert_eq!(fs::read_to_string(&entry)?, launcher);
        assert_eq!(fs::read(&icon)?, b"custom icon");

        fs::write(&entry, b"custom launcher")?;
        register(&data, system.as_os_str(), &exe)?;
        assert_eq!(fs::read(&entry)?, b"custom launcher");
        Ok(())
    }

    #[test]
    fn distribution_launcher_takes_precedence_over_registration() -> Result<()> {
        let home = tempfile::tempdir()?;
        let data = home.path().join("user");
        let system = home.path().join("system");
        fs::create_dir_all(system.join("applications"))?;
        fs::write(
            system.join(format!("applications/{APP_ID}.desktop")),
            b"installed",
        )?;
        register(
            &data,
            system.as_os_str(),
            Path::new("/usr/bin/mooseoft-desktop"),
        )?;
        assert!(!data.exists());
        Ok(())
    }

    #[test]
    fn launcher_quotes_the_path_and_rejects_injected_keys() -> Result<()> {
        let home = tempfile::tempdir()?;
        let data = home.path();
        let system = OsStr::new("");
        for bad in [
            "relative",
            "/tmp/bad\nExec=another",
            "/tmp/bad\rName",
            "/tmp/name=value",
        ] {
            assert!(register(data, system, Path::new(bad)).is_err());
        }
        assert_eq!(fs::read_dir(data)?.count(), 0);

        let path = Path::new(r#"/tmp/50% $a "b" \c `d`/mooseoft-desktop"#);
        register(data, system, path)?;
        let launcher = fs::read_to_string(data.join(format!("applications/{APP_ID}.desktop")))?;
        assert!(launcher.lines().any(|line| line
            == r#"Exec=/usr/bin/env "/tmp/50%% \\$a \\"b\\" \\\\c \\`d\\`/mooseoft-desktop""#));
        Ok(())
    }
}
