#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // `corral list|new|send|…` from a terminal: act as the CLI and exit.
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Any plain word is a CLI call (unknown ones print help); macOS launch
    // flags like -psn_… start the app as usual.
    if args.first().map(|a| !a.starts_with('-') || corral_core::cli::COMMANDS.contains(&a.as_str())).unwrap_or(false) {
        let dir = dirs_data().join("dev.ishanmalu.corral");
        std::process::exit(corral_core::cli::main(dir, args));
    }
    corral_lib::run()
}

fn dirs_data() -> std::path::PathBuf {
    std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_default()
        .join("Library/Application Support")
}
