//! The command palette (Ctrl+K): a search over everything the app can do, including the
//! profiles and, in the archive, its tags and years. Type, pick with the arrow keys, Enter.

use eframe::egui::{self, Frame, Id, Margin, RichText, Stroke};

use super::*;

/// What the palette can do.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Command {
    Scan,
    ScanAndSave,
    Copy,
    StopScan,
    SavePdf,
    SaveImages,
    SendToPaperless,
    Print,
    Email,
    Details,
    Undo,
    Redo,
    RotateClockwise,
    RotateCounter,
    DeletePage,
    Straighten,
    Split,
    ReadText,
    SelectAll,
    AddFiles,
    Go(View),
    ReloadScanners,
    CheckUpdates,
    BackUpArchive,
    AddFolderToArchive,
    Profile(String),
    ArchiveTag(String),
    ArchiveYear(i32),
}

#[derive(Default)]
pub(super) struct Palette {
    pub(super) open: bool,
    pub(super) query: String,
    /// The highlighted line among those that match.
    selected: usize,
}

/// The lines that match `query`: every word of it in the label, those starting with it first.
pub(super) fn matching<'a>(
    commands: &'a [(String, Command)],
    query: &str,
) -> Vec<&'a (String, Command)> {
    let query = query.trim().to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut found: Vec<&(String, Command)> = commands
        .iter()
        .filter(|(label, _)| {
            let label = label.to_lowercase();
            words.iter().all(|w| label.contains(w))
        })
        .collect();
    found.sort_by_key(|(label, _)| !label.to_lowercase().starts_with(&query));
    found
}

impl ScanApp {
    /// Everything that can be done now, as the palette lists it.
    pub(super) fn commands(&self) -> Vec<(String, Command)> {
        let pages = !self.pages.is_empty();
        let device = self.current_device().is_some();
        let selected = self.selected_page.is_some_and(|i| i < self.pages.len());
        let mut list: Vec<(String, Command)> = Vec::new();
        let mut add = |when: bool, label: &str, command: Command| {
            if when {
                list.push((label.to_string(), command));
            }
        };
        add(device && !self.scanning, t("Scan"), Command::Scan);
        add(
            device && !self.scanning && self.quick_delivery().is_some(),
            t("Scan and save"),
            Command::ScanAndSave,
        );
        add(
            device && !self.scanning && crate::outbox::CAN_PRINT,
            t("Copy"),
            Command::Copy,
        );
        add(self.scanning, t("Stop scan"), Command::StopScan);
        add(pages, t("Save as PDF"), Command::SavePdf);
        add(pages, t("Save as images"), Command::SaveImages);
        add(
            pages && self.paperless_dir.is_some(),
            t("Send to Paperless"),
            Command::SendToPaperless,
        );
        add(
            pages && crate::outbox::CAN_PRINT,
            t("Print"),
            Command::Print,
        );
        add(pages, t("Send by email"), Command::Email);
        add(true, t("Document details"), Command::Details);
        add(!self.undo.is_empty(), t("Undo"), Command::Undo);
        add(!self.redo.is_empty(), t("Redo"), Command::Redo);
        add(selected, t("Rotate clockwise"), Command::RotateClockwise);
        add(
            selected,
            t("Rotate counter-clockwise"),
            Command::RotateCounter,
        );
        add(selected, t("Delete page"), Command::DeletePage);
        add(selected, t("Straighten"), Command::Straighten);
        add(selected, t("Split"), Command::Split);
        add(selected, t("Read the page's text"), Command::ReadText);
        add(
            self.pages.len() > 1,
            t("Pick all pages"),
            Command::SelectAll,
        );
        add(!self.scanning, t("Add files"), Command::AddFiles);
        for (view, label) in [
            (View::Scan, t("Go to Scan")),
            (View::Pages, t("Go to Pages")),
            (View::Profiles, t("Go to Profiles")),
            (View::Archive, t("Go to Archive")),
            (View::Settings, t("Go to Settings")),
        ] {
            add(self.view != view, label, Command::Go(view));
        }
        add(true, t("Reload scanners"), Command::ReloadScanners);
        add(true, t("Check for updates"), Command::CheckUpdates);
        add(
            self.config.backup_dir.is_some(),
            t("Back up the archive"),
            Command::BackUpArchive,
        );
        add(
            true,
            t("Add a folder to the archive"),
            Command::AddFolderToArchive,
        );
        for profile in &self.config.profiles {
            list.push((
                tf!("Profile: {}", profile.name),
                Command::Profile(profile.name.clone()),
            ));
        }
        for (tag, _) in self.archive.tags() {
            list.push((tf!("Archive: {}", tag), Command::ArchiveTag(tag)));
        }
        for year in self.archive.years() {
            list.push((tf!("Archive: {}", year), Command::ArchiveYear(year)));
        }
        list
    }

    pub(super) fn run_command(&mut self, command: Command) {
        match command {
            Command::Scan => self.start_scan(PendingScan::Fronts),
            Command::ScanAndSave => self.start_quick_scan(),
            Command::Copy => self.start_copy(),
            Command::StopScan => self.cancel_scan(),
            Command::SavePdf => self.save_pdf_dialog(),
            Command::SaveImages => self.save_images_dialog(),
            Command::SendToPaperless => self.send_to_paperless(),
            Command::Print => self.print_pages(),
            Command::Email => self.email_pages(),
            Command::Details => self.details_open = true,
            Command::Undo => self.undo(),
            Command::Redo => self.redo(),
            Command::RotateClockwise => self.rotate_selected(true),
            Command::RotateCounter => self.rotate_selected(false),
            Command::DeletePage => self.delete_selected(),
            Command::Straighten => self.straighten_selected(),
            Command::Split => self.split_selected(),
            Command::ReadText => self.read_page_text(),
            Command::SelectAll => self.select_all(),
            Command::AddFiles => self.add_files_dialog(),
            Command::Go(view) => self.view = view,
            Command::ReloadScanners => self.reload_devices(),
            Command::CheckUpdates => {
                self.view = View::Settings;
                self.check_for_update();
            }
            Command::BackUpArchive => self.start_backup(),
            Command::AddFolderToArchive => self.add_folder_to_archive(),
            Command::Profile(name) => {
                if let Some(profile) = self
                    .config
                    .profiles
                    .iter()
                    .find(|p| p.name == name)
                    .cloned()
                {
                    self.apply_profile(&profile);
                    self.view = View::Scan;
                }
            }
            Command::ArchiveTag(tag) => {
                self.archive_ui.filter = crate::archive::Filter {
                    tag: Some(tag),
                    ..Default::default()
                };
                self.view = View::Archive;
            }
            Command::ArchiveYear(year) => {
                self.archive_ui.filter = crate::archive::Filter {
                    year: Some(year),
                    ..Default::default()
                };
                self.view = View::Archive;
            }
        }
    }

    /// The palette, over everything else while it is open.
    pub(super) fn palette_ui(&mut self, ctx: &egui::Context) {
        if !self.palette.open {
            return;
        }
        let commands = self.commands();
        let found = matching(&commands, &self.palette.query);
        let last = found.len().saturating_sub(1);
        let (up, down, enter, escape) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
            )
        });
        let palette = &mut self.palette;
        if up {
            palette.selected = palette.selected.saturating_sub(1);
        }
        if down {
            palette.selected = (palette.selected + 1).min(last);
        }
        palette.selected = palette.selected.min(last);
        let mut chosen = enter
            .then(|| found.get(palette.selected).map(|(_, c)| c.clone()))
            .flatten();
        let mut close = escape;
        egui::Modal::new(Id::unique("command-palette")).show(ctx, |ui| {
            ui.set_width(460.0);
            let field = ui.add(
                egui::TextEdit::singleline(&mut palette.query)
                    .desired_width(f32::INFINITY)
                    .hint_text(t("What do you want to do?")),
            );
            named(field.clone(), egui::Role::SearchInput, t("Command palette"));
            field.request_focus();
            if field.changed() {
                palette.selected = 0;
            }
            ui.add_space(6.0);
            if found.is_empty() {
                ui.label(RichText::new(t("Nothing matches.")).color(MUTED));
            }
            egui::ScrollArea::vertical()
                .max_height(360.0)
                .show(ui, |ui| {
                    for (index, (label, command)) in found.iter().enumerate() {
                        let on = index == palette.selected;
                        let row = Frame::new()
                            .fill(if on {
                                ACCENT_DARK
                            } else {
                                egui::Color32::TRANSPARENT
                            })
                            .stroke(if on {
                                Stroke::new(1.0, ACCENT)
                            } else {
                                Stroke::NONE
                            })
                            .corner_radius(6)
                            .inner_margin(Margin::symmetric(8, 5))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new(label).color(if on { TEXT } else { MUTED }));
                            })
                            .response;
                        let row = ui.interact(
                            row.rect,
                            Id::unique(("palette", index)),
                            egui::Sense::click(),
                        );
                        row.widget_info(|| {
                            egui::WidgetInfo::selected(egui::Role::Button, true, on, label.as_str())
                        });
                        if on && (up || down) {
                            row.scroll_to_me(None);
                        }
                        if row.clicked() {
                            chosen = Some(command.clone());
                        }
                    }
                });
            ui.add_space(4.0);
            ui.label(
                RichText::new(t("Up and down to pick, Enter to run, Esc to close."))
                    .size(10.0)
                    .color(FAINT),
            );
        });
        if chosen.is_some() || close {
            close = true;
        }
        if close {
            self.palette = Palette::default();
        }
        if let Some(command) = chosen {
            self.run_command(command);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> Vec<(String, Command)> {
        vec![
            ("Scan".into(), Command::Scan),
            ("Save as PDF".into(), Command::SavePdf),
            ("Save as images".into(), Command::SaveImages),
            (
                "Archive: Steuer 2026".into(),
                Command::ArchiveTag("Steuer 2026".into()),
            ),
            ("Go to Scan".into(), Command::Go(View::Scan)),
        ]
    }

    #[test]
    fn typing_narrows_the_list_and_puts_what_starts_with_it_first() {
        let list = list();
        let labels = |q: &str| -> Vec<String> {
            matching(&list, q).iter().map(|(l, _)| l.clone()).collect()
        };
        assert_eq!(labels("save"), ["Save as PDF", "Save as images"]);
        assert_eq!(labels("as pdf"), ["Save as PDF"]);
        assert_eq!(labels("steuer"), ["Archive: Steuer 2026"]);
        // "Scan" itself before "Go to Scan".
        assert_eq!(labels("scan"), ["Scan", "Go to Scan"]);
        assert_eq!(labels("").len(), 5);
        assert!(labels("nothing like it").is_empty());
    }

    /// Every command the app lists can be run without a window, and does what it says for
    /// the ones that change only the app's state.
    #[test]
    fn commands_run() {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx);
        let mut app = ScanApp::new(&cc, Some(PathBuf::from("/nonexistent/papercrab-test.png")));
        app.archive
            .add("/scans/a.pdf".into(), 0, "Rechnung vom 03.11.2025");
        app.archive
            .set_tags(std::path::Path::new("/scans/a.pdf"), &["Steuer".into()]);
        let commands = app.commands();
        assert!(commands
            .iter()
            .any(|(_, c)| *c == Command::ArchiveYear(2025)));
        app.run_command(Command::ArchiveTag("Steuer".into()));
        assert_eq!(app.view, View::Archive);
        assert_eq!(app.archive_ui.filter.tag.as_deref(), Some("Steuer"));
        app.run_command(Command::Go(View::Settings));
        assert_eq!(app.view, View::Settings);
        app.run_command(Command::Details);
        assert!(app.details_open);
    }
}
