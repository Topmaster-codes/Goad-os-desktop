// SPDX-License-Identifier: GPL-3.0-or-later
//! What the Goad-OS apps share: how a window is opened and the look of the bar
//! and its menus (dark glass, a thin accent line, lit corner brackets, buttons
//! without outlines), in whichever color the theme picker has saved.

mod theme;
mod widgets;

pub use theme::{Look, Palette, Theme};
pub use widgets::{Tone, button, caption, dialog_frame, panel, shortcut, toolbar_button};

/// Opens the app's one window and runs it until it closes. `app_id` is the
/// window class Hyprland matches, and the name of the app's `.desktop` file.
pub fn run<A: eframe::App + 'static>(
    app_id: &'static str,
    title: &str,
    size: [f32; 2],
    min_size: [f32; 2],
    make: impl FnOnce(&eframe::CreationContext<'_>) -> A + 'static,
) -> eframe::Result {
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id(app_id)
            .with_title(title)
            .with_inner_size(size)
            .with_min_inner_size(min_size),
        ..Default::default()
    };
    // A text editor and a calculator need no fast GPU: leave a laptop's
    // dedicated one asleep, as the bar does.
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
        setup.power_preference = eframe::wgpu::PowerPreference::LowPower;
    }
    eframe::run_native(app_id, options, Box::new(|cc| Ok(Box::new(make(cc)))))
}
