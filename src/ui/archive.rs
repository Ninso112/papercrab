//! The archive section: searching, filtering by year, sender and tag, thumbnails and an
//! in-app preview, tags, editing a document, backups, and the jobs behind them.

use std::path::PathBuf;
use std::sync::mpsc::TryRecvError;

use eframe::egui::{
    self, Align, CornerRadius, Frame, Id, Layout, Margin, RichText, Sense, Stroke, Vec2,
};

use super::*;

/// The height of a row in the archive list (they are all as high, so only those in view are
/// drawn).
const ROW_HEIGHT: f32 = 104.0;

/// The resolution a document's pages are loaded at to be edited: the one it is saved at.
pub(super) const EDIT_DPI: u32 = 300;

/// What can be done with a document in the archive.
pub(super) enum ArchiveAction {
    Preview(PathBuf),
    Open(PathBuf),
    ShowFolder(PathBuf),
    Edit(PathBuf),
    Tags(PathBuf),
    Forget(PathBuf),
}

/// A document's pages shown in a window, loaded in the background.
pub(super) struct Preview {
    path: PathBuf,
    pages: Vec<egui::TextureHandle>,
    page: usize,
    job: Option<Receiver<Result<Vec<egui::ColorImage>, String>>>,
}

/// Made pictures of first pages, and the thread making them: the paths it is sent, and
/// what it sends back (none when a PDF can't be drawn).
type ThumbnailWorker = (
    std::sync::mpsc::Sender<PathBuf>,
    Receiver<(PathBuf, Option<egui::ColorImage>)>,
);

/// The archive section's own state.
#[derive(Default)]
pub(super) struct ArchiveUi {
    pub(super) filter: crate::archive::Filter,
    /// Each PDF's thumbnail; none while it is made, or when it can't be.
    thumbnails: std::collections::HashMap<PathBuf, Option<egui::TextureHandle>>,
    thumbnail_worker: Option<ThumbnailWorker>,
    pub(super) preview: Option<Preview>,
    /// The document whose tags are being changed, and the text typed.
    pub(super) tag_edit: Option<(PathBuf, String)>,
    pub(super) backup_open: bool,
    backup_job: Option<Receiver<crate::archive::BackupReport>>,
}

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
        self.poll_thumbnails(ui.ctx());
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height((height - 32.0).max(0.0));
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(theme::secondary(t("Back up…")))
                        .on_hover_text(t("Copies the archive's PDFs to a folder: a NAS, a USB drive or a synced cloud folder."))
                        .clicked()
                    {
                        self.archive_ui.backup_open = true;
                    }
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
                            .hint_text(t("Search names, text and tags, e.g. invoice 2026")),
                    );
                    named(field, egui::Role::SearchInput, t("Search the archive"));
                });
            });
            ui.add_space(8.0);
            let duplicates = self
                .archive_duplicates
                .get_or_insert_with(|| self.archive.duplicates())
                .clone();
            self.archive_filters_ui(ui, &duplicates);
            let filter = self.archive_ui.filter.clone();
            let mut hits = self.archive.search(&self.archive_query);
            hits.retain(|hit| filter.admits(&self.archive.entries[hit.index]));
            if self.archive_only_duplicates {
                hits.retain(|hit| duplicates[hit.index].is_some());
            }
            ui.label(
                RichText::new(tf!("{} of {} document(s)", hits.len(), self.archive.entries.len()))
                    .size(10.5)
                    .color(MUTED),
            );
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
            let mut action = None;
            // Only the rows in view are drawn (and their thumbnails made): archives get long.
            egui::ScrollArea::vertical()
                .id_salt("archive")
                .auto_shrink([false, false])
                .show_rows(ui, ROW_HEIGHT, hits.len(), |ui, rows| {
                    for hit in &hits[rows] {
                        if let Some(chosen) = self.archive_row_ui(ui, hit, &duplicates) {
                            action = Some(chosen);
                        }
                    }
                });
            if let Some(action) = action {
                self.archive_action(action);
            }
        });
    }

    /// Year, sender, tag and duplicates, to narrow the list.
    fn archive_filters_ui(&mut self, ui: &mut egui::Ui, duplicates: &[Option<usize>]) {
        let years = self.archive.years();
        let senders = self.archive.senders(40);
        let tags = self.archive.tags();
        let mut filter = self.archive_ui.filter.clone();
        ui.horizontal_wrapped(|ui| {
            let label = ui.label(RichText::new(t("Year")).size(10.5).color(MUTED));
            egui::ComboBox::from_id_salt("archive-year")
                .selected_text(
                    filter
                        .year
                        .map_or_else(|| t("All").to_string(), |y| y.to_string()),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut filter.year, None, t("All"));
                    for year in years {
                        ui.selectable_value(&mut filter.year, Some(year), year.to_string());
                    }
                })
                .response
                .labelled_by(label.id);
            let label = ui.label(RichText::new(t("From")).size(10.5).color(MUTED));
            egui::ComboBox::from_id_salt("archive-sender")
                .width(220.0)
                .selected_text(
                    filter
                        .sender
                        .clone()
                        .unwrap_or_else(|| t("Anyone").to_string()),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut filter.sender, None, t("Anyone"));
                    for (sender, count) in senders {
                        ui.selectable_value(
                            &mut filter.sender,
                            Some(sender.clone()),
                            format!("{sender} ({count})"),
                        );
                    }
                })
                .response
                .labelled_by(label.id);
            for (tag, count) in tags.iter().take(12) {
                let on = filter
                    .tag
                    .as_ref()
                    .is_some_and(|t| t.eq_ignore_ascii_case(tag));
                if choice_button(ui, &format!("{tag} ({count})"), on, true) {
                    filter.tag = if on { None } else { Some(tag.clone()) };
                }
            }
            let twins = duplicates.iter().filter(|d| d.is_some()).count();
            if twins > 0 {
                ui.checkbox(
                    &mut self.archive_only_duplicates,
                    tf!("Only possible duplicates ({})", twins),
                );
            }
            if !filter.is_empty() && ui.small_button(t("Clear filters")).clicked() {
                filter = Default::default();
            }
        });
        self.archive_ui.filter = filter;
    }

    /// One document in the list: its thumbnail, name, date, tags and the text around what
    /// was searched for. Returns what was asked for with it.
    fn archive_row_ui(
        &mut self,
        ui: &mut egui::Ui,
        hit: &crate::archive::Hit,
        duplicates: &[Option<usize>],
    ) -> Option<ArchiveAction> {
        let entry = self.archive.entries[hit.index].clone();
        let there = entry.path.exists();
        let name = entry.name();
        let date = chrono::DateTime::from_timestamp(entry.saved, 0)
            .map(|d| {
                d.with_timezone(&chrono::Local)
                    .format("%Y-%m-%d")
                    .to_string()
            })
            .unwrap_or_default();
        let thumbnail = if there {
            self.thumbnail(&entry.path)
        } else {
            None
        };
        let mut action = None;
        let row = Frame::new()
            .fill(INPUT)
            .stroke(Stroke::new(1.0, BORDER_SOFT))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_height(ROW_HEIGHT - 20.0);
                ui.horizontal_top(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(58.0, 80.0), Sense::hover());
                    match &thumbnail {
                        Some(texture) => {
                            let size = texture.size_vec2();
                            let scale = (rect.width() / size.x).min(rect.height() / size.y);
                            let shown = egui::Rect::from_center_size(rect.center(), size * scale);
                            egui::Image::new(texture).paint_at(ui, shown);
                        }
                        None => {
                            ui.painter().rect_filled(rect, 3, CARD_HIGH);
                        }
                    }
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&name).strong().color(if there {
                                TEXT
                            } else {
                                FAINT
                            }));
                            ui.label(RichText::new(&date).size(10.5).color(MUTED));
                            for tag in &entry.tags {
                                status_pill(ui, ACCENT, ACCENT_DARK, tag);
                            }
                            if !there {
                                ui.label(
                                    RichText::new(t("moved or deleted"))
                                        .size(10.5)
                                        .color(YELLOW),
                                );
                            }
                            if let Some(twin) = duplicates[hit.index] {
                                let twin = self.archive.entries[twin].name();
                                ui.label(
                                    RichText::new(tf!("same as {}", twin))
                                        .size(10.5)
                                        .color(YELLOW),
                                );
                            }
                        });
                        if !hit.snippet.is_empty() {
                            ui.label(
                                RichText::new(truncate(&hit.snippet, 140))
                                    .size(11.0)
                                    .color(MUTED),
                            );
                        }
                        ui.label(
                            RichText::new(
                                entry
                                    .path
                                    .parent()
                                    .map(|p| p.display().to_string())
                                    .unwrap_or_default(),
                            )
                            .size(10.0)
                            .color(FAINT),
                        );
                    });
                });
            })
            .response;
        let row = ui
            .interact(
                row.rect,
                Id::unique(("archive-row", &entry.path)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(t("Click for a preview; right-click for more"));
        row.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{name}, {date}"))
        });
        if row.clicked() {
            action = Some(ArchiveAction::Preview(entry.path.clone()));
        }
        row.context_menu(|ui| {
            for (label, chosen) in [
                (t("Preview"), ArchiveAction::Preview(entry.path.clone())),
                (t("Open"), ArchiveAction::Open(entry.path.clone())),
                (
                    t("Show in folder"),
                    ArchiveAction::ShowFolder(entry.path.clone()),
                ),
                (
                    t("Edit in Papercrab"),
                    ArchiveAction::Edit(entry.path.clone()),
                ),
                (t("Tags…"), ArchiveAction::Tags(entry.path.clone())),
                (
                    t("Remove from the archive"),
                    ArchiveAction::Forget(entry.path.clone()),
                ),
            ] {
                if ui.button(label).clicked() {
                    action = Some(chosen);
                    ui.close();
                }
            }
        });
        ui.add_space(6.0);
        action
    }

    /// Does what was asked for with a document in the archive.
    pub(super) fn archive_action(&mut self, action: ArchiveAction) {
        let path = match &action {
            ArchiveAction::Preview(p)
            | ArchiveAction::Open(p)
            | ArchiveAction::ShowFolder(p)
            | ArchiveAction::Edit(p)
            | ArchiveAction::Tags(p)
            | ArchiveAction::Forget(p) => p.clone(),
        };
        let gone =
            !path.exists() && !matches!(action, ArchiveAction::Forget(_) | ArchiveAction::Tags(_));
        if gone {
            self.error = Some(tf!("{} is no longer there.", path.display()));
            return;
        }
        match action {
            ArchiveAction::Preview(path) => self.open_preview(path),
            ArchiveAction::Open(path) => {
                if let Err(error) = crate::open_in_system(&path) {
                    self.error = Some(format!("{}: {error}", path.display()));
                }
            }
            ArchiveAction::ShowFolder(path) => {
                if let Some(dir) = path.parent() {
                    if let Err(error) = crate::open_in_system(dir) {
                        self.error = Some(format!("{}: {error}", dir.display()));
                    }
                }
            }
            ArchiveAction::Edit(path) => self.edit_document(path),
            ArchiveAction::Tags(path) => {
                let current = self
                    .archive
                    .entries
                    .iter()
                    .find(|e| e.path == path)
                    .map(|e| e.tags.join(", "))
                    .unwrap_or_default();
                self.archive_ui.tag_edit = Some((path, current));
            }
            ArchiveAction::Forget(path) => {
                self.archive.remove(&path);
                self.save_archive();
            }
        }
    }

    /// The thumbnail of a PDF, once made; asks for it the first time.
    fn thumbnail(&mut self, pdf: &std::path::Path) -> Option<egui::TextureHandle> {
        if let Some(thumb) = self.archive_ui.thumbnails.get(pdf) {
            return thumb.clone();
        }
        self.archive_ui.thumbnails.insert(pdf.to_path_buf(), None);
        let cache = crate::archive::thumbnail_cache()?;
        let (send, results) = self.archive_ui.thumbnail_worker.get_or_insert_with(|| {
            let (send, jobs) = std::sync::mpsc::channel::<PathBuf>();
            let (done, results) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                for pdf in jobs {
                    let picture = crate::archive::thumbnail(&pdf, &cache)
                        .ok()
                        .and_then(|png| image::open(png).ok())
                        .map(|image| {
                            let rgba = image.to_rgba8();
                            egui::ColorImage::from_rgba_unmultiplied(
                                [rgba.width() as usize, rgba.height() as usize],
                                rgba.as_raw(),
                            )
                        });
                    if done.send((pdf, picture)).is_err() {
                        return;
                    }
                }
            });
            (send, results)
        });
        let _ = results;
        let _ = send.send(pdf.to_path_buf());
        None
    }

    /// Thumbnails made since the last frame become textures.
    fn poll_thumbnails(&mut self, ctx: &egui::Context) {
        let Some((_, results)) = &self.archive_ui.thumbnail_worker else {
            return;
        };
        let mut any = false;
        while let Ok((pdf, picture)) = results.try_recv() {
            any = true;
            let texture = picture.map(|picture| {
                ctx.load_texture(
                    format!("thumbnail-{}", pdf.display()),
                    picture,
                    egui::TextureOptions::LINEAR,
                )
            });
            self.archive_ui.thumbnails.insert(pdf, texture);
        }
        if any || self.archive_ui.thumbnails.values().any(Option::is_none) {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }

    /// Opens a document's pages in a window inside the app.
    fn open_preview(&mut self, path: PathBuf) {
        let load = path.clone();
        self.archive_ui.preview = Some(Preview {
            path,
            pages: Vec::new(),
            page: 0,
            job: Some(spawn_job(move || {
                let (pages, failed) = crate::import::load(&[load], 100);
                if pages.is_empty() {
                    return Err(failed.join("; "));
                }
                Ok(pages
                    .into_iter()
                    .map(|page| {
                        let rgba = page.image.to_rgba8();
                        egui::ColorImage::from_rgba_unmultiplied(
                            [rgba.width() as usize, rgba.height() as usize],
                            rgba.as_raw(),
                        )
                    })
                    .collect())
            })),
        });
    }

    /// Loads a document's pages into the stack to change them, and remembers where to save
    /// them back. What was in the stack comes back with Undo.
    pub(super) fn edit_document(&mut self, path: PathBuf) {
        if self.scanning || self.import_job.is_some() {
            return;
        }
        self.checkpoint();
        self.pages.clear();
        self.selected_page = None;
        self.marked.clear();
        self.pending_fronts.clear();
        self.editing = Some(path.clone());
        self.archive_ui.preview = None;
        // At 300 dpi, the size the PDF is written back at.
        self.import_files_at(vec![path], EDIT_DPI);
        self.view = View::Pages;
    }

    /// The windows of the archive: preview, tags and backup.
    pub(super) fn archive_windows_ui(&mut self, ctx: &egui::Context) {
        self.preview_window_ui(ctx);
        self.tags_window_ui(ctx);
        self.backup_window_ui(ctx);
    }

    fn preview_window_ui(&mut self, ctx: &egui::Context) {
        let Some(preview) = &mut self.archive_ui.preview else {
            return;
        };
        if let Some(job) = &preview.job {
            match job.try_recv() {
                Ok(Ok(pages)) => {
                    preview.job = None;
                    preview.pages = pages
                        .into_iter()
                        .enumerate()
                        .map(|(n, page)| {
                            ctx.load_texture(
                                format!("preview-{n}"),
                                page,
                                egui::TextureOptions::LINEAR,
                            )
                        })
                        .collect();
                }
                Ok(Err(error)) => {
                    preview.job = None;
                    self.error = Some(error);
                    self.archive_ui.preview = None;
                    return;
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(100))
                }
                Err(TryRecvError::Disconnected) => preview.job = None,
            }
        }
        let name = preview
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut open = true;
        let mut edit = false;
        egui::Window::new(name)
            .id(Id::unique("archive-preview"))
            .open(&mut open)
            .collapsible(false)
            .default_size([520.0, 720.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let count = preview.pages.len();
                    if ui
                        .add_enabled(preview.page > 0, egui::Button::new(t("Previous")))
                        .clicked()
                    {
                        preview.page -= 1;
                    }
                    ui.label(if count == 0 {
                        t("Loading…").to_string()
                    } else {
                        tf!("Page {} of {}", preview.page + 1, count)
                    });
                    if ui
                        .add_enabled(preview.page + 1 < count, egui::Button::new(t("Next")))
                        .clicked()
                    {
                        preview.page += 1;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(t("Edit in Papercrab")).clicked() {
                            edit = true;
                        }
                        if ui.button(t("Open")).clicked() {
                            let _ = crate::open_in_system(&preview.path);
                        }
                    });
                });
                ui.add_space(6.0);
                match preview.pages.get(preview.page) {
                    Some(page) => {
                        let available = ui.available_size();
                        let size = page.size_vec2();
                        let scale = (available.x / size.x).min(available.y / size.y).min(1.5);
                        named(
                            ui.add(egui::Image::new(page).fit_to_exact_size(size * scale)),
                            egui::Role::Image,
                            &tf!("Page {} of {}", preview.page + 1, preview.pages.len()),
                        );
                    }
                    None => {
                        ui.spinner();
                    }
                }
            });
        if edit {
            let path = preview.path.clone();
            self.edit_document(path);
        } else if !open {
            self.archive_ui.preview = None;
        }
    }

    fn tags_window_ui(&mut self, ctx: &egui::Context) {
        let Some((path, text)) = &mut self.archive_ui.tag_edit else {
            return;
        };
        let known = self.archive.tags();
        let mut open = true;
        let mut save = false;
        egui::Window::new(t("Tags"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(380.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(
                        path.file_name()
                            .map(|n| n.to_string_lossy())
                            .unwrap_or_default(),
                    )
                    .strong(),
                );
                let label = ui.label(
                    RichText::new(t("Tags, separated by commas"))
                        .size(10.5)
                        .color(MUTED),
                );
                let field = ui
                    .add(
                        egui::TextEdit::singleline(text)
                            .desired_width(340.0)
                            .hint_text(t("Tax 2026, Insurance")),
                    )
                    .labelled_by(label.id);
                if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    save = true;
                }
                if !known.is_empty() {
                    ui.add_space(6.0);
                    ui.label(RichText::new(t("Add one in use:")).size(10.5).color(MUTED));
                    ui.horizontal_wrapped(|ui| {
                        for (tag, _) in &known {
                            let present =
                                text.split(',').any(|t| t.trim().eq_ignore_ascii_case(tag));
                            if !present && ui.small_button(tag).clicked() {
                                if !text.trim().is_empty() {
                                    text.push_str(", ");
                                }
                                text.push_str(tag);
                            }
                        }
                    });
                }
                ui.add_space(8.0);
                if ui.add(theme::primary(t("Save"))).clicked() {
                    save = true;
                }
            });
        if save {
            let tags: Vec<String> = text.split(',').map(str::to_string).collect();
            let path = path.clone();
            self.archive.set_tags(&path, &tags);
            self.save_archive();
            self.archive_ui.tag_edit = None;
        } else if !open {
            self.archive_ui.tag_edit = None;
        }
    }

    fn backup_window_ui(&mut self, ctx: &egui::Context) {
        if !self.archive_ui.backup_open {
            return;
        }
        let mut open = true;
        egui::Window::new(t("Back up the archive"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(420.0)
            .show(ctx, |ui| {
                wrapped_label(
                    ui,
                    RichText::new(t("Copies every PDF in the archive to a folder, keeping their folders, with the archive's list beside them. Only new and changed PDFs are copied again; nothing there is ever deleted. A NAS share, a USB drive or a Nextcloud or Dropbox folder all work."))
                        .size(11.0)
                        .color(MUTED),
                );
                ui.add_space(8.0);
                let before = self.config.backup_dir.clone();
                folder_row(ui, t("Backup folder"), &mut self.config.backup_dir, t("Choose the backup folder"));
                let mut changed = before != self.config.backup_dir;
                changed |= ui
                    .checkbox(&mut self.config.backup_after_save, t("Back up after each saved PDF"))
                    .changed();
                if changed {
                    if let Err(error) = self.config.save() {
                        self.error = Some(error.to_string());
                    }
                }
                if let Some(last) = self
                    .config
                    .last_backup
                    .and_then(|s| chrono::DateTime::from_timestamp(s, 0))
                {
                    ui.label(
                        RichText::new(tf!(
                            "Last backup: {}",
                            last.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M")
                        ))
                        .size(10.5)
                        .color(MUTED),
                    );
                }
                ui.add_space(8.0);
                let ready = self.config.backup_dir.is_some() && self.archive_ui.backup_job.is_none();
                if ui.add_enabled(ready, theme::primary(t("Back up now"))).clicked() {
                    self.start_backup();
                }
                if self.archive_ui.backup_job.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(t("Backing up…"));
                    });
                }
            });
        if !open {
            self.archive_ui.backup_open = false;
        }
    }

    /// Copies the archive to the backup folder, in the background.
    pub(super) fn start_backup(&mut self) {
        let Some(dest) = self.config.backup_dir.clone() else {
            return;
        };
        if self.archive_ui.backup_job.is_some() {
            return;
        }
        let entries = self.archive.entries.clone();
        let home = directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf());
        self.status = t("Backing up the archive…").into();
        self.archive_ui.backup_job = Some(spawn_job(move || {
            crate::archive::backup(&entries, &dest, home.as_deref())
        }));
    }

    pub(super) fn poll_backup(&mut self) {
        let Some(job) = &self.archive_ui.backup_job else {
            return;
        };
        match job.try_recv() {
            Ok(report) => {
                self.archive_ui.backup_job = None;
                self.config.last_backup = Some(chrono::Utc::now().timestamp());
                let _ = self.config.save();
                self.status = tf!(
                    "Backup done: {} copied, {} up to date.",
                    report.copied,
                    report.unchanged
                );
                if !report.failed.is_empty() {
                    self.error = Some(tf!(
                        "{} file(s) could not be backed up: {}",
                        report.failed.len(),
                        report.failed.join("; ")
                    ));
                }
                self.notify(t("Backup done"), &self.status.clone());
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => self.archive_ui.backup_job = None,
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs the app without a window until `done` says so (jobs run in threads).
    fn wait_for(app: &mut ScanApp, done: impl Fn(&ScanApp) -> bool) {
        for _ in 0..600 {
            app.poll_import();
            app.poll_pdf_job();
            if done(app) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("timed out; error: {:?}", app.error);
    }

    /// A PDF from the archive is opened, changed and saved back over itself: the file is
    /// replaced (and nothing is left beside it) and the archive keeps its tags.
    #[test]
    fn an_archived_pdf_is_edited_and_saved_back() {
        if !crate::pdf::tool_present("pdftoppm") {
            return;
        }
        let dir = crate::scanner::scan::make_temp_dir().unwrap();
        let pdf = dir.join("Brief.pdf");
        let portrait = image::DynamicImage::ImageLuma8(image::GrayImage::from_pixel(
            200,
            300,
            image::Luma([200]),
        ));
        crate::pdf::create_pdf(
            &[(portrait.clone(), 100), (portrait, 100)],
            &pdf,
            &Default::default(),
        )
        .unwrap();

        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx);
        let mut app = ScanApp::new(&cc, Some(PathBuf::from("/nonexistent/papercrab-test.png")));
        app.ocr_enabled = false;
        app.archive.add(pdf.clone(), 0, "");
        app.archive.set_tags(&pdf, &["Brief".into()]);

        app.archive_action(ArchiveAction::Edit(pdf.clone()));
        wait_for(&mut app, |a| a.import_job.is_none() && a.pages.len() == 2);
        assert_eq!(app.editing.as_deref(), Some(pdf.as_path()));
        // Drawn at 300 dpi: a 200 px page at 100 dpi is 600 px now.
        assert_eq!(app.pages[0].image.height(), 900);

        // Delete the second page, turn the first, save back.
        app.selected_page = Some(1);
        app.delete_selected();
        app.selected_page = Some(0);
        app.rotate_selected(true);
        app.start_pdf_job("Brief.pdf".into(), Delivery::Replace(pdf.clone()));
        wait_for(&mut app, |a| a.pdf_job.is_none());
        assert!(app.error.is_none(), "{:?}", app.error);

        let back = crate::import::load(std::slice::from_ref(&pdf), 100).0;
        assert_eq!(back.len(), 1, "one page left");
        assert!(
            back[0].image.width() > back[0].image.height(),
            "turned to landscape"
        );
        let left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(left, ["Brief.pdf"]);
        let entry = app.archive.entries.iter().find(|e| e.path == pdf).unwrap();
        assert_eq!(entry.tags, ["Brief"], "the archive keeps its tags");
        let _ = std::fs::remove_dir_all(dir);
    }
}
