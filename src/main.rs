// Sem janela de console atrás do app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    pindorama::run_standalone();
}
