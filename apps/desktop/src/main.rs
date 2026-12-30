#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod about;
mod advanced;
mod art;
mod contacts;
mod controls;
mod desktop;
mod device_code;
mod file_view;
mod files;
#[cfg(feature = "guest-candidate")]
mod guest_delivery;
#[cfg(feature = "guest-candidate")]
mod guest_qr;
mod identicon;
mod identity;
#[cfg(target_os = "linux")]
mod linux;
mod output;
mod policy;
mod progress;
mod recovery_words;
mod ui;
mod views;
mod workspace;

use clap::Parser;
use desktop::Desktop;
use gpui::{prelude::*, *};
use gpui_component::Root;
use output::StdoutExport;
use std::{path::PathBuf, process::ExitCode, sync::Arc};

const WINDOW_TITLE: &str = "Mooseoft Encrypter";
const APP_ID: &str = "com.mooseoft.encrypter";

#[derive(Parser, Clone)]
#[command(version, about = "Mooseoft's offline desktop file workspace")]
struct Launch {
    /// Decrypt a signed file, or use - to read the next file operation from stdin.
    file: Option<PathBuf>,
    /// Use a different local profile directory.
    #[arg(long, env = "MOOSEOFT_HOME")]
    home: Option<PathBuf>,
    /// Select this identity's full fingerprint.
    #[arg(long, value_parser = mooseoft_app::parse_fingerprint)]
    identity: Option<String>,
    /// Write file-operation results to stdout instead of opening a Save dialog.
    #[arg(long)]
    stdout: bool,
}

actions!(
    mooseoft,
    [
        ShowAbout,
        OpenProtected,
        ProtectFile,
        PrepareShare,
        CheckSelected,
        SenderReport,
        Quit
    ]
);
fn main() -> ExitCode {
    let args = Launch::parse();
    let pipeline = args.stdout.then(|| Arc::new(StdoutExport::default()));
    let primary_output = pipeline.clone();
    let app = gpui_platform::application().with_assets(art::Art);
    let (sender, open_files) = async_channel::unbounded();
    app.on_open_urls(move |urls| {
        for url in urls {
            if let Some(path) = url::Url::parse(&url)
                .ok()
                .and_then(|u| u.to_file_path().ok())
            {
                let _ = sender.try_send(path);
            }
        }
    });
    app.run(move |cx| {
        #[cfg(target_os = "linux")]
        if cx.graphical_environment().is_some() && linux::register_launcher().is_err() {
            eprintln!("Could not register the Mooseoft desktop launcher.");
        }
        ui::theme(cx);
        let shortcut = |keys, action| {
            KeyBinding::load(keys, action, None, false, None, cx).expect("valid menu shortcut")
        };
        cx.bind_keys([
            shortcut("secondary-o", Box::new(OpenProtected)),
            shortcut("secondary-n", Box::new(ProtectFile)),
            shortcut("secondary-shift-n", Box::new(PrepareShare)),
            shortcut("secondary-q", Box::new(Quit)),
        ]);
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.set_menus(vec![
            Menu::new("Mooseoft").items([
                MenuItem::action("About Mooseoft Encrypter", ShowAbout),
                MenuItem::separator(),
                MenuItem::action("Quit Mooseoft", Quit),
            ]),
            Menu::new("File").items([
                MenuItem::action("Encrypt a file", ProtectFile),
                MenuItem::action("Prepare a file to share", PrepareShare),
                MenuItem::action("Decrypt a file…", OpenProtected),
                MenuItem::separator(),
                MenuItem::action("Check selected file and sender", CheckSelected),
                MenuItem::action("Read sender report…", SenderReport),
            ]),
            Menu::new("Edit").items([
                MenuItem::os_action("Undo", gpui_component::input::Undo, OsAction::Undo),
                MenuItem::os_action("Redo", gpui_component::input::Redo, OsAction::Redo),
                MenuItem::separator(),
                MenuItem::os_action("Cut", gpui_component::input::Cut, OsAction::Cut),
                MenuItem::os_action("Copy", gpui_component::input::Copy, OsAction::Copy),
                MenuItem::os_action("Paste", gpui_component::input::Paste, OsAction::Paste),
                MenuItem::os_action(
                    "Select all",
                    gpui_component::input::SelectAll,
                    OsAction::SelectAll,
                ),
            ]),
        ]);
        let mut initial = args.clone();
        if initial.file.is_none() {
            initial.file = open_files.try_recv().ok();
        }
        if let Some(output) = primary_output.clone() {
            // AppKit can terminate the process directly without returning from run().
            cx.on_app_quit(move |_| {
                let output = output.clone();
                async move {
                    if !output.complete() {
                        std::process::exit(1);
                    }
                }
            })
            .detach();
        }
        let initial_window = open_workspace(initial, primary_output, cx);
        cx.spawn(async move |cx| {
            if let Err(err) = initial_window.await {
                eprintln!("Could not open Mooseoft window: {err:#}");
                std::process::exit(1);
            }
            cx.update(|cx| cx.activate(true));
            while let Ok(path) = open_files.recv().await {
                let launch = Launch {
                    file: Some(path),
                    stdout: false,
                    ..args.clone()
                };
                if let Err(err) = cx.update(|cx| open_workspace(launch, None, cx)).await {
                    eprintln!("Could not open Mooseoft window: {err:#}");
                }
            }
        })
        .detach();
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
    });
    if pipeline.is_none_or(|output| output.complete()) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn open_workspace(
    args: Launch,
    output: Option<Arc<StdoutExport>>,
    cx: &mut App,
) -> Task<anyhow::Result<WindowHandle<Root>>> {
    let bounds = Bounds::centered(None, size(px(1010.), px(730.)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(570.), px(440.))),
            titlebar: Some(TitlebarOptions {
                title: Some(WINDOW_TITLE.into()),
                ..if cfg!(target_os = "macos") {
                    gpui_component::TitleBar::title_bar_options()
                } else {
                    Default::default()
                }
            }),
            app_id: Some(APP_ID.into()),
            ..Default::default()
        },
        move |w, cx| {
            let view = cx.new(|cx| Desktop::new(args, output, w, cx));
            cx.new(|cx| Root::new(view, w, cx))
        },
    )
}

#[cfg(test)]
mod tests;
