#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod win;

fn main() {
    #[cfg(windows)]
    win::run();

    #[cfg(not(windows))]
    {
        eprintln!("NThing UI runs on Windows. To see the widgets here: cargo run --example preview");
        std::process::exit(1);
    }
}
