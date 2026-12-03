#![windows_subsystem = "windows"]

mod engine;
mod files;
mod ui;

use std::{
    fs::{self, File},
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use win_api::launcher_setup;

fn configuration_lock() -> Result<File, String> {
    let folder = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is missing")?)
        .join("WinPanel");
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(folder.join("launcher-setup.lock"))
        .map_err(|e| e.to_string())?;
    lock.lock().map_err(|e| e.to_string())?;
    Ok(lock)
}

fn install(show: bool) -> Result<(), String> {
    let _guard = configuration_lock()?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    if !exe.with_file_name("rcp-app.exe").is_file() {
        return Err("Place the launcher alongside the WinPanel application (rcp-app.exe).".into());
    }
    let already_running = ui::is_running();
    if !already_running {
        let mut child = Command::new(&exe)
            .arg("--resident")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        let deadline = Instant::now() + Duration::from_secs(10);
        while !ui::is_running() {
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                return Err(format!("WinPanel Search exited during startup ({status})."));
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err(
                    "WinPanel Search did not register its Windows-key shortcut in time.".into(),
                );
            }
            thread::sleep(Duration::from_millis(40));
        }
    }
    let was_enabled = launcher_setup::enabled();
    if let Err(error) = launcher_setup::configure(Some(&exe)) {
        if !was_enabled {
            launcher_setup::configure(None)?;
        }
        if !already_running {
            ui::stop_existing()?;
        }
        return Err(error);
    }
    if show && !ui::show_existing() {
        return Err("Could not open the search window.".into());
    }
    Ok(())
}

fn run() -> Result<(), String> {
    match std::env::args().nth(1).as_deref() {
        Some("--resident") => {
            if ui::is_running() {
                return Ok(());
            }
            ui::run(engine::Engine::new(), false)
        }
        Some("--install") => install(false),
        Some("--uninstall" | "--restore") => {
            let _guard = configuration_lock()?;
            launcher_setup::configure(None)?;
            ui::stop_existing()?;
            files::clear_cache()
        }
        Some("--show") | None => {
            if ui::show_existing() {
                Ok(())
            } else {
                install(true)
            }
        }
        _ => Err("Use --show, --install or --uninstall.".into()),
    }
}

fn main() {
    win_api::harden_dll_search_path();
    if let Err(error) = run() {
        eprintln!("{error}");
        if matches!(std::env::args().nth(1).as_deref(), None | Some("--restore")) {
            use windows::{
                Win32::UI::WindowsAndMessaging::*,
                core::{HSTRING, w},
            };
            unsafe {
                MessageBoxW(
                    None,
                    &HSTRING::from(&error),
                    w!("WinPanel Search"),
                    MB_OK | MB_ICONERROR,
                );
            }
        }
        std::process::exit(1);
    }
}
