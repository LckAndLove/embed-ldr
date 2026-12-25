#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    embed_ldr_packager_lib::run();
}
