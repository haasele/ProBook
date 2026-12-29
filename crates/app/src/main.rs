#![windows_subsystem = "windows"]
mod ansi;
mod app;
mod backend;
mod blame;
mod citecomments;
mod cli;
mod codekeys;
mod completion;
mod config;
mod database;
mod edit;
mod explorer;
mod export;
mod files;
mod filetype;
mod fonts;
mod gitpage;
mod graph;
mod icons;
mod intro;
mod live;
mod lsp;
mod lucide;
mod media;
mod notemenu;
mod output;
mod platform;
mod player;
mod settings;
mod spotlight;
mod syntax;
mod table;
mod terminal;
mod theme;
mod views;
mod widgets;
mod workspace;

use eframe::egui;
use std::process::ExitCode;

fn main() -> ExitCode {
    let (vault, doc) = match cli::parse(std::env::args_os().skip(1).collect()) {
        cli::Start::Window { vault, doc } => (vault, doc),
        cli::Start::Done(code) => return code,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([900.0, 560.0])
            .with_title("ProBook")
            .with_app_id("probook")
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!(
                    "../../../packaging/icon-256.png"
                ))
                .unwrap_or_default(),
            )
            .with_transparent(true),
        ..Default::default()
    };
    match eframe::run_native(
        "ProBook",
        options,
        Box::new(move |cc| Ok(Box::new(app::Gui::new(&cc.egui_ctx, vault, &doc)?))),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!(
                "probook: the window could not be opened: {e}\n`probook cli` works in the terminal."
            );
            ExitCode::FAILURE
        }
    }
}
