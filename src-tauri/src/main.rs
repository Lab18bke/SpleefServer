#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if let Some(code) = spleef_supervisor::run_if_requested() {
        std::process::exit(code);
    }
    spleefserver_lib::run()
}
