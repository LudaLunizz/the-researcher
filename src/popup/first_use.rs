// SPDX-License-Identifier: MIT
//! The first-use window that asks where the research folder is.

use super::{PopupError, Shot, remaining, run, shot_taken};
use crate::util;
use eframe::egui::{self, Color32, RichText};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What the first-use window gives back.
pub(crate) enum FirstUse {
    Folder(String),
    Cancelled,
    Timeout,
}

pub(super) struct FolderApp {
    pub(super) path: String,
    pub(super) config: String,
    pub(super) error: Option<String>,
    pub(super) until: Instant,
    pub(super) shot: Option<Shot>,
    pub(super) result: Arc<Mutex<Option<FirstUse>>>,
    pub(super) closing: bool,
}

impl FolderApp {
    pub(super) fn finish(&mut self, ctx: &egui::Context, value: FirstUse) {
        let mut slot = self.result.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if slot.is_none() {
            *slot = Some(value);
        }
        drop(slot);
        self.closing = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    pub(super) fn confirm(&mut self, ctx: &egui::Context) {
        let full = util::user_path(util::py_strip(&self.path));
        if util::py_strip(&self.path).is_empty() {
            self.error = Some("Type a folder or choose one.".into());
        } else if std::path::Path::new(&full).exists() && !std::path::Path::new(&full).is_dir() {
            self.error = Some(format!("{full} is a file, not a folder."));
        } else {
            self.finish(ctx, FirstUse::Folder(full));
        }
    }
}

impl eframe::App for FolderApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.closing && Instant::now() >= self.until {
            self.finish(ctx, FirstUse::Timeout);
        }
        if !self.closing && (ctx.input(|i| i.viewport().close_requested()) || shot_taken(&mut self.shot, ctx)) {
            self.finish(ctx, FirstUse::Cancelled);
        }
        ctx.request_repaint_after(Duration::from_millis(if self.shot.is_some() { 50 } else { 1000 }));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.closing {
            return;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.finish(&ctx, FirstUse::Cancelled);
            return;
        }
        let margin = egui::Frame::central_panel(ui.style()).inner_margin(14.0);
        egui::CentralPanel::default().frame(margin).show(ui, |ui| {
            ui.label(RichText::new("Where is your research?").heading().strong());
            ui.add_space(6.0);
            ui.label(
                "Choose the folder that holds your research documents (.html, .md, .txt, .pdf), \
                 or the folder where you will make or copy them from now on. Subfolders become \
                 groups. The Researcher only reads this folder; it never changes or moves your files.",
            );
            ui.add_space(10.0);
            let mut enter = false;
            ui.horizontal(|ui| {
                let edit = egui::TextEdit::singleline(&mut self.path).desired_width(ui.available_width() - 140.0);
                let resp = ui.add(edit);
                if resp.changed() {
                    self.error = None;
                }
                enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button("Choose folder…").clicked() {
                    let start = util::user_path(util::py_strip(&self.path));
                    let mut dialog = rfd::FileDialog::new().set_title("Your research folder");
                    let existing = std::iter::successors(Some(std::path::PathBuf::from(&start)), |p| {
                        p.parent().map(std::path::Path::to_path_buf)
                    })
                    .find(|p| p.is_dir());
                    if let Some(dir) = existing {
                        dialog = dialog.set_directory(dir);
                    }
                    if let Some(dir) = dialog.pick_folder() {
                        self.path = util::tilde(&dir.to_string_lossy());
                        self.error = None;
                    }
                }
            });
            let full = util::user_path(util::py_strip(&self.path));
            let note = if util::py_strip(&self.path).is_empty() {
                String::new()
            } else if std::path::Path::new(&full).is_dir() {
                "This folder exists; its documents show up in the next window.".into()
            } else {
                "This folder does not exist yet; it will be made, empty. Save or copy research into it.".into()
            };
            ui.label(RichText::new(note).small());
            if let Some(e) = &self.error {
                ui.label(RichText::new(e).color(Color32::from_rgb(0xff, 0x66, 0x66)));
            }
            ui.add_space(10.0);
            ui.label(
                RichText::new(format!(
                    "This is saved as your library in {}; you can change it there any time.",
                    self.config
                ))
                .small(),
            );
            ui.add_space(14.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                let ok =
                    egui::Button::new(RichText::new("Use this folder").strong()).fill(ui.visuals().selection.bg_fill);
                if ui.add(ok).clicked() || enter {
                    self.confirm(&ctx);
                }
                if ui.button("Cancel (load nothing)").clicked() {
                    self.finish(&ctx, FirstUse::Cancelled);
                }
            });
        });
    }
}

/// Ask for the research folder on first use. Err when no window can be shown.
///
/// # Errors
/// [`PopupError`] when there is no display or the window can not start.
pub(crate) fn first_use(default: &str, config: &str) -> Result<FirstUse, PopupError> {
    let result = Arc::new(Mutex::new(None));
    let app = FolderApp {
        path: util::tilde(default),
        config: util::tilde(config),
        error: None,
        until: Instant::now() + remaining(),
        shot: Shot::from_env(),
        result: Arc::clone(&result),
        closing: false,
    };
    run("The Researcher - choose your research folder", [640.0, 270.0], Box::new(app))?;
    let out = result.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
    Ok(out.unwrap_or(FirstUse::Cancelled))
}
