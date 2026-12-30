// Pas de console noire quand un frontend lance le jeu.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(target_os = "android"))]
fn main() {
    multiemurust_app::main();
}
#[cfg(target_os = "android")]
fn main() {}
