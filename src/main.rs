//! marches-rs : tableau de bord des marchés, en application native Linux
//! (Rust + WebKitGTK), avec une ligne de commande et des sorties pour les
//! barres de bureau.
//!
//!   marches-rs                 ouvre le dashboard (ou le ramène s'il tourne)
//!   marches-rs quote [SYM…]    cotations dans le terminal
//!   marches-rs add|rm|list     liste suivie
//!   marches-rs waybar          JSON pour un module de barre
//!   marches-rs --help          toutes les commandes

mod cli;
mod config;
mod data;
mod desktop;
mod gui;
mod i18n;
mod term;

fn main() {
    match cli::run(cli::Args::parse(std::env::args().skip(1))) {
        cli::Action::Exit(code) => std::process::exit(code),
        cli::Action::Gui(ctx) => gui::run(ctx),
    }
}
