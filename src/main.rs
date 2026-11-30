//! Papercrab – a slim, generic scanning app for SANE-compatible scanners.

// No console window beside the app on Windows.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[macro_use]
mod i18n;
mod config;
mod error;
mod pdf;
mod scanner;
mod ui;
mod update;

#[cfg(test)]
mod e2e_tests;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui;

fn main() -> eframe::Result {
    // `--screenshot <file.png>`
    let args: Vec<String> = std::env::args().collect();
    update::clean_up();
    if args.iter().any(|a| a == "--version") {
        println!("papercrab {}", update::current_version());
        return Ok(());
    }
    let screenshot_path = parse_screenshot_arg(&args);

    let app_name = config::APP_NAME;

    let screenshot_mode = screenshot_path.is_some();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Papercrab")
        .with_inner_size([1100.0, 720.0])
        .with_min_inner_size([640.0, 420.0])
        .with_icon(
            eframe::icon_data::from_png_bytes(include_bytes!(
                "../assets/logo/hicolor/256x256/apps/papercrab.png"
            ))
            .expect("built-in icon is a valid PNG"),
        );

    if screenshot_mode {
        // Ohne Fokus öffnen; nicht in den Weg.
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }

    let native_options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    // An app opened from Finder gets a bare PATH, without Homebrew's, where scanimage and
    // ocrmypdf are.
    #[cfg(target_os = "macos")]
    {
        let path = std::env::var("PATH").unwrap_or_default();
        std::env::set_var("PATH", format!("/opt/homebrew/bin:/usr/local/bin:{path}"));
    }

    eframe::run_native(
        app_name,
        native_options,
        Box::new(move |cc| Ok(Box::new(ui::ScanApp::new(cc, screenshot_path.clone())))),
    )
}

fn parse_screenshot_arg(args: &[String]) -> Option<PathBuf> {
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--screenshot" {
            if let Some(v) = args.get(i + 1) {
                return Some(PathBuf::from(v));
            }
        } else if let Some(rest) = args[i].strip_prefix("--screenshot=") {
            return Some(PathBuf::from(rest));
        }
        i += 1;
    }
    None
}

/// Speichert ein egui-ColorImage als PNG.
pub fn save_colorimage_png(img: &egui::ColorImage, path: &std::path::Path) -> anyhow::Result<()> {
    let w = img.size[0] as u32;
    let h = img.size[1] as u32;
    let mut buf = Vec::with_capacity((w * h * 4) as usize);
    for px in &img.pixels {
        buf.extend_from_slice(&px.to_array());
    }
    let buffer = image::ImageBuffer::<image::Rgba<u8>, Vec<u8>>::from_raw(w, h, buf)
        .ok_or_else(|| anyhow::anyhow!("invalid screenshot buffer"))?;
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    buffer.save(path)?;
    Ok(())
}

/// Atomares Flag für Screenshot-Callback.
pub fn screenshot_flag() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(false))
}

pub fn mark(flag: &Arc<AtomicBool>) {
    flag.store(true, Ordering::SeqCst);
}

pub fn is_marked(flag: &Arc<AtomicBool>) -> bool {
    flag.load(Ordering::SeqCst)
}

/// A command for an external program. On Windows without a console window flashing up, since
/// the app itself has none.
pub fn command(program: &str) -> std::process::Command {
    #[allow(unused_mut)]
    let mut cmd = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}
