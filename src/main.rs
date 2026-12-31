#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(target_os = "windows")]
mod overlay;

#[cfg(target_os = "windows")]
fn main() -> std::process::ExitCode {
    match overlay::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(_) => std::process::ExitCode::FAILURE,
    }
}

#[cfg(not(target_os = "windows"))]
fn main() -> std::process::ExitCode {
    eprintln!("Pulse requires Windows.");
    std::process::ExitCode::FAILURE
}
