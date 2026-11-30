//! The archive section: searching, filtering by year, sender and tag, thumbnails and an
//! in-app preview, tags, editing a document, backups, and the jobs behind them.

use std::path::PathBuf;
use std::sync::mpsc::TryRecvError;

use eframe::egui::{
    self, Align, CornerRadius, Frame, Id, Layout, Margin, RichText, Sense, Stroke, Vec2,
};

use super::*;

impl ScanApp {
    pub(super) fn save_archive(&mut self) {
        self.archive_duplicates = None;
        if let Some(path) = &self.archive_path {
            if let Err(error) = self.archive.save(path) {
                self.error = Some(format!("{}: {error}", path.display()));
            }
        }
    }

    /// Asks for a folder and adds the PDFs in it (and the folders in it) to the archive, with
    /// their text.
    pub(super) fn add_folder_to_archive(&mut self) {
        if self.archive_job.is_some() {
            return;
        }
        let mut dialog = rfd::FileDialog::new().set_title(t("Add PDFs from a folder"));
        if let Some(dir) = &self.target_dir {
            dialog = dialog.set_directory(dir);
        }
        let Some(dir) = dialog.pick_folder() else {
            return;
        };
        let known: Vec<PathBuf> = self
            .archive
            .entries
            .iter()
            .map(|e| e.path.clone())
            .collect();
        self.status = t("Reading PDFs for the archive…").into();
        self.archive_job = Some(spawn_job(move || {
            let mut added = Vec::new();
            let mut failed = Vec::new();
            for pdf in crate::archive::pdfs_in(&dir) {
                if known.contains(&pdf) {
                    continue;
                }
                match crate::archive::pdf_text(&pdf) {
                    Ok(text) => added.push((pdf.clone(), crate::archive::modified(&pdf), text)),
                    Err(error) => failed.push(format!("{}: {error}", pdf.display())),
                }
            }
            (added, failed)
        }));
    }

    pub(super) fn poll_archive_job(&mut self) {
        let Some(rx) = &self.archive_job else {
            return;
        };
        match rx.try_recv() {
            Ok((mut added, failed)) => {
                self.archive_job = None;
                // Oldest first, so the newest end up at the top.
                added.sort_by_key(|(_, saved, _)| *saved);
                let count = added.len();
                for (path, saved, text) in added {
                    self.archive.add(path, saved, &text);
                }
                self.save_archive();
                self.status = tf!("{} PDF(s) added to the archive.", count);
                if !failed.is_empty() {
                    self.error = Some(tf!(
                        "{} PDF(s) could not be read: {}",
                        failed.len(),
                        failed.join("; ")
                    ));
                }
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => self.archive_job = None,
        }
    }

    pub(super) fn archive_view(&mut self, ui: &mut egui::Ui, height: f32) {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height((height - 32.0).max(0.0));
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let without_text = self.archive.without_text().len();
                    if without_text > 0
                        && ui
                            .add_enabled(
                                self.archive_ocr.is_none(),
                                theme::secondary(&tf!("Make {} searchable…", without_text)),
                            )
                            .on_hover_text(t("Reads the text of the PDFs that have none yet (needs ocrmypdf)."))
                            .clicked()
                    {
                        self.archive_ocr_ask = true;
                    }
                    if ui
                        .add_enabled(self.archive_job.is_none(), theme::secondary(t("Add a folder…")))
                        .on_hover_text(t("Adds the PDFs in a folder, and the folders in it, with their text (needs pdftotext)."))
                        .clicked()
                    {
                        self.add_folder_to_archive();
                    }
                    // Placed last, right to left: the field takes what the buttons leave.
                    let field = ui.add(
                        egui::TextEdit::singleline(&mut self.archive_query)
                            .desired_width(ui.available_width().max(160.0))
                            .hint_text(t("Search names and text, e.g. invoice 2026")),
                    );
                    named(field, egui::Role::SearchInput, t("Search the archive"));
                });
            });
            ui.add_space(10.0);
            let duplicates = self
                .archive_duplicates
                .get_or_insert_with(|| self.archive.duplicates())
                .clone();
            let mut hits = self.archive.search(&self.archive_query);
            if self.archive_only_duplicates {
                hits.retain(|hit| duplicates[hit.index].is_some());
            }
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(tf!("{} of {} document(s)", hits.len(), self.archive.entries.len()))
                        .size(10.5)
                        .color(MUTED),
                );
                let twins = duplicates.iter().filter(|d| d.is_some()).count();
                if twins > 0 {
                    ui.checkbox(
                        &mut self.archive_only_duplicates,
                        tf!("Only possible duplicates ({})", twins),
                    );
                }
            });
            ui.add_space(6.0);
            if self.archive.entries.is_empty() {
                ui.add_space(30.0);
                ui.vertical_centered(|ui| {
                    icons::show(ui, Icon::Archive, 42.0, FAINT);
                    ui.label(RichText::new(t("No documents yet")).size(15.0).strong());
                    wrapped_label(
                        ui,
                        RichText::new(t("PDFs you save land here, with their text when OCR is on. Add the PDFs you already have with “Add a folder…”."))
                            .color(MUTED),
                    );
                });
                return;
            }
            let mut open = None;
            let mut forget = None;
            egui::ScrollArea::vertical()
                .id_salt("archive")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for hit in &hits {
                        let entry = &self.archive.entries[hit.index];
                        let there = entry.path.exists();
                        let name = entry
                            .path
                            .file_name()
                            .unwrap_or(entry.path.as_os_str())
                            .to_string_lossy()
                            .into_owned();
                        let date = chrono::DateTime::from_timestamp(entry.saved, 0)
                            .map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d").to_string())
                            .unwrap_or_default();
                        let row = Frame::new()
                            .fill(INPUT)
                            .stroke(Stroke::new(1.0, BORDER_SOFT))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(&name)
                                            .strong()
                                            .color(if there { TEXT } else { FAINT }),
                                    );
                                    ui.label(RichText::new(&date).size(10.5).color(MUTED));
                                    if !there {
                                        ui.label(RichText::new(t("moved or deleted")).size(10.5).color(YELLOW));
                                    }
                                    if let Some(twin) = duplicates[hit.index] {
                                        let twin = self.archive.entries[twin]
                                            .path
                                            .file_name()
                                            .map(|n| n.to_string_lossy().into_owned())
                                            .unwrap_or_default();
                                        ui.label(
                                            RichText::new(tf!("same as {}", twin))
                                                .size(10.5)
                                                .color(YELLOW),
                                        );
                                    }
                                });
                                if !hit.snippet.is_empty() {
                                    ui.label(RichText::new(&hit.snippet).size(11.0).color(MUTED));
                                }
                                ui.label(
                                    RichText::new(entry.path.parent().map(|p| p.display().to_string()).unwrap_or_default())
                                        .size(10.0)
                                        .color(FAINT),
                                );
                            })
                            .response;
                        let row = ui
                            .interact(row.rect, Id::unique(("archive-row", &entry.path)), Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        row.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{name}, {date}")));
                        if row.clicked() {
                            open = Some(entry.path.clone());
                        }
                        row.context_menu(|ui| {
                            if ui.button(t("Open")).clicked() {
                                open = Some(entry.path.clone());
                                ui.close();
                            }
                            if ui.button(t("Show in folder")).clicked() {
                                open = entry.path.parent().map(std::path::Path::to_path_buf);
                                ui.close();
                            }
                            if ui.button(t("Remove from the archive")).clicked() {
                                forget = Some(entry.path.clone());
                                ui.close();
                            }
                        });
                        ui.add_space(6.0);
                    }
                });
            if let Some(path) = open {
                if !path.exists() {
                    self.error = Some(tf!("{} is no longer there.", path.display()));
                } else if let Err(error) = crate::open_in_system(&path) {
                    self.error = Some(format!("{}: {error}", path.display()));
                }
            }
            if let Some(path) = forget {
                self.archive.remove(&path);
                self.save_archive();
            }
        });
    }

    /// Makes every archived PDF without text searchable, one after the other.
    pub(super) fn start_archive_ocr(&mut self) {
        let files = self.archive.without_text();
        if files.is_empty() || self.archive_ocr.is_some() {
            return;
        }
        let total = files.len();
        let language = self.ocr_language.clone();
        let (send, results) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for file in files {
                let result = crate::archive::make_searchable(&file, &language);
                if send.send((file, result)).is_err() {
                    return;
                }
            }
        });
        self.archive_ocr = Some((results, total, 0));
    }

    pub(super) fn poll_archive_ocr(&mut self) {
        let Some((results, total, done)) = &mut self.archive_ocr else {
            return;
        };
        let mut finished = Vec::new();
        while let Ok(result) = results.try_recv() {
            *done += 1;
            finished.push(result);
        }
        let (total, done) = (*total, *done);
        let mut failed = Vec::new();
        for (path, result) in finished {
            match result {
                Ok(text) => self.archive.set_text(&path, &text),
                Err(error) => failed.push(format!("{}: {error}", path.display())),
            }
        }
        if done > 0 {
            self.save_archive();
        }
        if !failed.is_empty() {
            self.error = Some(tf!(
                "{} PDF(s) could not be made searchable: {}",
                failed.len(),
                failed.join("; ")
            ));
        }
        if done >= total {
            self.archive_ocr = None;
            self.status = tf!("{} PDF(s) made searchable.", total);
            self.notify(t("Done"), &self.status.clone());
        } else {
            self.status = tf!("Making PDFs searchable: {} of {}…", done + 1, total);
        }
    }

    /// Asks before archived PDFs are replaced by searchable versions.
    pub(super) fn archive_ocr_question_ui(&mut self, ctx: &egui::Context) {
        if !self.archive_ocr_ask {
            return;
        }
        let count = self.archive.without_text().len();
        let mut answer = None;
        egui::Modal::new(Id::unique("archive-ocr-question")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(
                RichText::new(tf!("Make {} PDF(s) searchable?", count))
                    .size(15.0)
                    .strong(),
            );
            ui.add_space(6.0);
            wrapped_label(
                ui,
                RichText::new(t("Papercrab reads their text and replaces each file with a searchable version. The pages look the same; only a text layer is added. It can take a minute per document."))
                    .color(MUTED),
            );
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.add(theme::primary(t("Make searchable"))).clicked() {
                    answer = Some(true);
                }
                if ui.add(theme::secondary(t("Cancel"))).clicked() {
                    answer = Some(false);
                }
            });
        });
        if let Some(go) = answer {
            self.archive_ocr_ask = false;
            if go {
                self.start_archive_ocr();
            }
        }
    }
}
