#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::io::Write;

mod app;
mod theme;
mod widgets;

fn main() -> eframe::Result {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let dry = args.iter().any(|a| a == "--dry-run");
    let rest: Vec<&std::ffi::OsString> = args.iter().filter(|a| *a != "--dry-run").collect();
    let lines = match rest.first().and_then(|a| a.to_str()) {
        Some("--version") => vec![scm::VERSION.to_string()],
        Some(flag @ ("--apply" | "--apply-at-launch")) => {
            scm::apply::run_with(rest.get(1).map(|a| a.to_string_lossy()).as_deref(), flag == "--apply-at-launch", dry)
        }
        _ => return app::run(),
    };
    let mut out = std::io::stdout().lock();
    for line in lines {
        let _ = writeln!(out, "{line}");
    }
    Ok(())
}
