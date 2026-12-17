// No console window in release builds; the command line still works via `--cli`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ui;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if poe_mod_manager::cli::wants_cli(&args) {
        #[cfg(windows)]
        poe_mod_manager::cli::attach_parent_console();
        std::process::exit(poe_mod_manager::cli::run(&args));
    }
    #[cfg(windows)]
    {
        std::process::exit(ui::run());
    }
}
