//! egui/eframe Oberfläche. Scanläufe bleiben in eigenen Threads.

mod icons;
mod theme;

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;

use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, Id, Layout, Margin, RichText, Sense, Stroke, Vec2,
};

use crate::config::{Config, DeviceProfile};
use crate::i18n::t;
use crate::pdf::{self, PdfOptions};
use crate::scanner::backend::{
    match_device, CancelToken, Device, DeviceSelector, OptionOverride, ScanEvent, ScanRequest,
    ScannerBackend,
};
use crate::scanner::interleave::interleave;
use crate::scanner::options::{
    classify_color_mode, classify_source_value, ColorMode, DeviceOptions, OptionValue, SourceKind,
};
use crate::scanner::scan::{make_temp_dir, spawn_scan, ScanHandle, ScanOutcome, ScannedPage};
use crate::update::{self, Channel, Release};

use icons::Icon;
use theme::{
    ACCENT, ACCENT_DARK, BG, BORDER, BORDER_SOFT, CARD, CARD_HIGH, CORAL, CORAL_DARK, FAINT, INPUT,
    MINT, MINT_DARK, MUTED, TEXT, YELLOW,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum DuplexMode {
    Off,
    Real,
    TwoPass,
}

impl DuplexMode {
    fn label(self) -> &'static str {
        match self {
            Self::Off => t("Single-sided"),
            Self::Real => t("Device"),
            Self::TwoPass => t("2 passes"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PendingScan {
    None,
    Fronts,
    Backs,
    MorePage,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum View {
    Scan,
    Pages,
    Profiles,
    Archive,
    Settings,
}

impl View {
    fn title(self) -> &'static str {
        match self {
            Self::Scan => t("Capture a new stack"),
            Self::Pages => t("Review and arrange pages"),
            Self::Profiles => t("Scan profiles"),
            Self::Archive => t("Archive"),
            Self::Settings => t("Settings"),
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            Self::Scan => t("Pick a scanner, load the stack and go."),
            Self::Pages => t("Rotate, delete or reorder by drag & drop."),
            Self::Profiles => t("Save favourite setups and reuse them."),
            Self::Archive => t("Every PDF you saved, searchable by its text."),
            Self::Settings => t("PDF, OCR, Paperless, language and advanced scanner options."),
        }
    }
}

/// Ergebnis einer Hintergrundabfrage an SANE (Liste dauert mit Netzwerksuche mehrere Sekunden).
enum Loaded {
    Devices(Result<Vec<Device>, crate::error::ScanError>),
    Options(String, Result<DeviceOptions, crate::error::ScanError>),
}

fn spawn_job<T: Send + 'static>(job: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(job());
    });
    rx
}

/// Where the update check or install stands.
#[derive(Clone, Debug, PartialEq)]
enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Installing(String),
    /// Installed this version; it starts with the next launch.
    Installed(String),
    Failed(String),
}

/// The page stack as it was before a change, to go back to (images are shared, not copied).
#[derive(Clone)]
struct Snapshot {
    pages: Vec<Page>,
    selected_page: Option<usize>,
    pending_fronts: Vec<u64>,
}

/// How many steps can be undone.
const UNDO_STEPS: usize = 30;

#[derive(Clone)]
struct Page {
    id: u64,
    image: Arc<image::DynamicImage>,
    /// Share of dark pixels, for the blank page check (`blank::is_blank`).
    ink: f64,
    dpi: u32,
    /// Brightness and contrast, -100 to 100; applied for the preview and in the PDF.
    brightness: i32,
    contrast: i32,
    /// What looked wrong with it when it was scanned (`quality`).
    issues: Vec<crate::quality::Issue>,
    texture: Option<egui::TextureHandle>,
}

/// What the session writer last got: each page's id, image (its address), brightness and
/// contrast, the selected page, and whether unsaved.
type SessionKey = (Vec<(u64, usize, i32, i32)>, Option<usize>, bool);

/// A page on its way into a PDF: image, resolution, brightness, contrast.
type PdfPage = (Arc<image::DynamicImage>, u32, i32, i32);

/// A finished PDF job: the status message and the files written, or the error.
type PdfResult = Result<PdfDone, String>;

/// Existing PDFs read for the archive: each one's path, date and text, and what failed.
type ArchiveAdded = (Vec<(PathBuf, i64, String)>, Vec<String>);

/// One archived PDF made searchable: its path, and its text or why not.
type ArchiveOcrResult = (PathBuf, Result<String, String>);

/// A finished PDF job.
struct PdfDone {
    message: String,
    /// Every file written or sent.
    files: Vec<PathBuf>,
    /// The PDFs the user keeps (saved to a file or the target folder), with their text, for
    /// the archive.
    kept: Vec<(PathBuf, String)>,
}

/// Where a finished PDF goes.
enum Delivery {
    /// The file the user picked.
    File(PathBuf),
    /// The Paperless-ngx consume folder.
    Paperless(PathBuf),
    /// The target folder, under the name from the file name pattern (or the content).
    Folder(PathBuf),
    /// Image files instead of a PDF, one per page, in the format of this file's extension.
    Images(PathBuf),
    /// The printer (`None`: the default one), this many copies.
    Print(Option<String>, u32),
    /// A new message in the mail program, the PDFs kept in this folder for it.
    Mail(PathBuf),
}

pub struct ScanApp {
    backend: Arc<dyn ScannerBackend>,

    devices: Vec<Device>,
    selected_device: Option<String>,
    device_options: Option<DeviceOptions>,
    loader: Option<Receiver<Loaded>>,
    /// Profil, das angewendet wird, sobald die Optionen seines Geräts gelesen sind.
    pending_profile: Option<DeviceProfile>,
    /// Laufende PDF-/OCR-Erstellung (Ergebnis: Statusmeldung oder Fehler).
    pdf_job: Option<Receiver<PdfResult>>,
    /// Files being read into pages (added through the dialog or dropped on the window).
    import_job: Option<Receiver<(Vec<ScannedPage>, Vec<String>)>>,

    source_value: Option<String>,
    mode_value: Option<String>,
    color_mode: ColorMode,
    resolution: u32,
    source_kind: SourceKind,
    duplex: DuplexMode,
    remove_blank_pages: bool,
    advanced: Vec<(String, String)>,

    pages: Vec<Page>,
    selected_page: Option<usize>,
    /// Pages picked together with Ctrl or Shift (their ids); empty while only
    /// `selected_page` is selected. See `selection`.
    marked: std::collections::BTreeSet<u64>,
    next_page_id: u64,
    /// IDs der Vorderseiten, die auf ihre Rückseiten warten (Duplex in zwei Durchgängen).
    pending_fronts: Vec<u64>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// A brightness/contrast slider is being moved (one undo step for the whole move).
    adjusting: bool,
    /// One-click scan: when the scan is done, the PDF is made and delivered right away.
    quick: Option<Delivery>,
    /// Cropping in the preview: the page it is for (its id) and the frame drawn so far, as
    /// fractions of the page (`image_ops::crop_to`).
    crop: Option<(u64, Option<[f32; 4]>)>,
    /// Watching the selected scanner's buttons, and whose they are (the device's name).
    button_watch: Option<(String, crate::scanner::buttons::Watch)>,
    /// Keeps the stack on disk (`session`); none until the offer to restore the last one is
    /// answered, and none in screenshot mode.
    session: Option<crate::session::Writer>,
    session_dir: Option<PathBuf>,
    /// Reading what the last run left, at the start.
    session_job: Option<Receiver<Option<crate::session::Stack>>>,
    /// What the last run left unsaved, offered to be restored.
    session_offer: Option<crate::session::Stack>,
    /// The stack as last handed to the session writer: pages (id, image, brightness,
    /// contrast), the selected page, whether unsaved.
    session_sent: SessionKey,
    /// Pages changed since they were last saved as PDF or sent on.
    unsaved: bool,
    /// The window asks whether to close with unsaved pages; `closing` once that is answered.
    close_asked: bool,
    closing: bool,
    /// How far the preview is zoomed in, and for which page (its id): another page starts
    /// at the whole page again.
    zoom: crate::zoom::View,
    zoom_page: Option<u64>,
    /// The page at full size, loaded when the preview is zoomed in: what it was made from
    /// (page id, the image, brightness, contrast) and the texture.
    zoom_texture: Option<(u64, usize, i32, i32, egui::TextureHandle)>,
    /// The document's title, keywords and password, for the next PDF (Details window).
    doc_title: String,
    doc_keywords: String,
    /// Kept for this run of the app only, never saved.
    doc_password: String,
    details_open: bool,
    /// Reading the selected page's text (Tesseract), and the text read, shown in a window.
    text_job: Option<Receiver<Result<String, String>>>,
    page_text: Option<String>,
    /// Payment details found in that text, and their GiroCode once drawn.
    page_payment: Option<(crate::payment::Payment, Option<egui::TextureHandle>)>,
    /// The PDFs saved, searchable (`archive`), where it is kept, and what is searched for.
    archive: crate::archive::Archive,
    archive_path: Option<PathBuf>,
    archive_query: String,
    /// Reading existing PDFs into the archive: their path, date and text, and what failed.
    archive_job: Option<Receiver<ArchiveAdded>>,
    /// For each archived document, another that is the same; worked out when the archive is
    /// shown and forgotten when it changes.
    archive_duplicates: Option<Vec<Option<usize>>>,
    archive_only_duplicates: bool,
    /// Making archived PDFs without text searchable: asked first, then one result per file
    /// (its path and text, or why not), out of how many.
    archive_ocr_ask: bool,
    archive_ocr: Option<(Receiver<ArchiveOcrResult>, usize, usize)>,
    /// Something to know that is no error (an info banner above the view).
    notice: Option<String>,
    /// Whether the window has the focus; notifications only come when it hasn't.
    focused: bool,
    /// How many copies the copier and Print make.
    copies: u32,
    /// The printers CUPS knows and its default, read at the start.
    printers: (Vec<String>, Option<String>),
    /// The address being typed in Settings to add a network scanner.
    new_address: String,
    /// The stack is cleared once the PDF job that is running has delivered (one-click scan).
    clear_after_pdf: bool,

    scan: Option<ScanHandle>,
    pending_scan: PendingScan,
    cancel: CancelToken,
    status: String,
    error: Option<String>,
    scanning: bool,
    progress_pages: usize,

    config: Config,
    profile_name: String,
    make_default: bool,
    view: View,

    tool_status: Vec<pdf::ToolStatus>,
    update: UpdateState,
    update_job: Option<Receiver<UpdateState>>,
    /// Where install.sh put this copy; `None` = can't update itself.
    install_dir: Option<PathBuf>,
    paperless_dir: Option<PathBuf>,
    target_dir: Option<PathBuf>,
    ocr_enabled: bool,
    ocr_language: String,
    filename_schema: String,

    temp_root: PathBuf,
    screenshot_path: Option<PathBuf>,
    frame_count: u32,
    screenshot_requested: bool,
    /// Loaded on the first frame (loading textures while the app is being created hangs).
    logo: Option<egui::TextureHandle>,
}

/// The app icon, built into the binary (shown top left in the sidebar).
const LOGO_PNG: &[u8] = include_bytes!("../../assets/logo/hicolor/128x128/apps/papercrab.png");

impl ScanApp {
    pub fn new(cc: &eframe::CreationContext<'_>, screenshot_path: Option<PathBuf>) -> Self {
        theme::install(&cc.egui_ctx);
        let (config, config_error) = match Config::load() {
            Ok(config) => (config, None),
            Err(e) => (Config::default(), Some(e.to_string())),
        };
        let backend =
            crate::scanner::platform_backend(config.network_scanners, &config.network_addresses);
        crate::i18n::set_language(&config.language);
        let tool_status = pdf::check_tools();
        let temp_root = make_temp_dir().unwrap_or_else(|_| std::env::temp_dir().join("papercrab"));

        let mut app = Self {
            backend,
            devices: Vec::new(),
            selected_device: None,
            device_options: None,
            loader: None,
            pending_profile: config.default_profile().cloned(),
            pdf_job: None,
            import_job: None,
            source_value: None,
            mode_value: None,
            color_mode: ColorMode::Gray,
            resolution: 300,
            source_kind: SourceKind::Flatbed,
            duplex: DuplexMode::Off,
            remove_blank_pages: config.remove_blank_pages,
            advanced: Vec::new(),
            pages: Vec::new(),
            selected_page: None,
            marked: Default::default(),
            next_page_id: 1,
            pending_fronts: Vec::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            adjusting: false,
            quick: None,
            crop: None,
            session: None,
            session_dir: None,
            session_job: None,
            session_offer: None,
            session_sent: Default::default(),
            unsaved: false,
            close_asked: false,
            closing: false,
            zoom: Default::default(),
            zoom_page: None,
            zoom_texture: None,
            doc_title: String::new(),
            doc_keywords: String::new(),
            doc_password: String::new(),
            details_open: false,
            text_job: None,
            page_text: None,
            page_payment: None,
            button_watch: None,
            archive_path: screenshot_path
                .is_none()
                .then(crate::archive::default_path)
                .flatten(),
            archive: Default::default(),
            archive_query: String::new(),
            archive_job: None,
            archive_duplicates: None,
            archive_only_duplicates: false,
            archive_ocr_ask: false,
            archive_ocr: None,
            notice: None,
            focused: true,
            copies: 1,
            printers: if crate::outbox::CAN_PRINT && screenshot_path.is_none() {
                crate::outbox::printers()
            } else {
                Default::default()
            },
            new_address: String::new(),
            clear_after_pdf: false,
            scan: None,
            pending_scan: PendingScan::None,
            cancel: CancelToken::new(),
            status: t("Ready").into(),
            error: config_error,
            scanning: false,
            progress_pages: 0,
            profile_name: String::new(),
            make_default: false,
            view: View::Scan,
            tool_status,
            update: UpdateState::Idle,
            update_job: None,
            install_dir: update::install_dir(),
            paperless_dir: config.paperless_consume_dir.clone(),
            target_dir: config.target_dir.clone(),
            ocr_enabled: config.ocr_enabled,
            ocr_language: config.ocr_language.clone(),
            filename_schema: config.filename_schema.clone(),
            temp_root,
            config,
            screenshot_path,
            frame_count: 0,
            screenshot_requested: false,
            logo: None,
        };
        app.reload_devices();
        if let Some(path) = &app.archive_path {
            app.archive = crate::archive::Archive::load(path);
        }
        if app.screenshot_path.is_none() {
            if let Some(dir) = crate::session::default_dir() {
                let from = dir.clone();
                app.session_job = Some(spawn_job(move || crate::session::load(&from)));
                app.session_dir = Some(dir);
            }
        }
        if app.config.check_updates && app.screenshot_path.is_none() {
            app.check_for_update();
        }
        app
    }

    /// The last run's unsaved pages, read at the start: offered, or the writer starts at once.
    fn poll_session(&mut self) {
        let Some(rx) = &self.session_job else {
            return;
        };
        match rx.try_recv() {
            Ok(Some(stack)) => {
                self.session_job = None;
                self.session_offer = Some(stack);
            }
            Ok(None) | Err(TryRecvError::Disconnected) => {
                self.session_job = None;
                self.start_session();
            }
            Err(TryRecvError::Empty) => {}
        }
    }

    fn start_session(&mut self) {
        if let Some(dir) = &self.session_dir {
            self.session = Some(crate::session::Writer::start(dir.clone()));
        }
    }

    /// Takes the last run's pages back, in front of any scanned since.
    fn restore_session(&mut self) {
        let Some(stack) = self.session_offer.take() else {
            return;
        };
        self.checkpoint();
        let first = self.next_page_id;
        let restored: Vec<Page> = stack
            .pages
            .into_iter()
            .enumerate()
            .map(|(n, page)| Page {
                // New ids, so they can't clash with pages scanned meanwhile.
                id: first + n as u64,
                image: page.image,
                ink: page.ink,
                dpi: page.dpi,
                brightness: page.brightness,
                contrast: page.contrast,
                issues: Vec::new(),
                texture: None,
            })
            .collect();
        self.next_page_id = first + restored.len() as u64;
        let count = restored.len();
        self.pages.splice(0..0, restored);
        self.selected_page = stack.selected.or(Some(0));
        self.status = tf!("{} page(s) restored.", count);
        self.start_session();
    }

    fn discard_session(&mut self) {
        self.session_offer = None;
        if let Some(dir) = &self.session_dir {
            crate::session::clear(dir);
        }
        self.start_session();
    }

    /// Hands the stack to the session writer when it changed. A change to the pages makes
    /// them unsaved; saving or sending them as PDF clears that (`poll_pdf_job`).
    fn sync_session(&mut self) {
        let pages: Vec<(u64, usize, i32, i32)> = self
            .pages
            .iter()
            .map(|p| {
                (
                    p.id,
                    Arc::as_ptr(&p.image) as usize,
                    p.brightness,
                    p.contrast,
                )
            })
            .collect();
        if pages != self.session_sent.0 {
            self.unsaved = !pages.is_empty();
        }
        let Some(writer) = &self.session else {
            return;
        };
        let now = (pages, self.selected_page, self.unsaved);
        if now == self.session_sent {
            return;
        }
        self.session_sent = now;
        writer.save(crate::session::Stack {
            pages: self
                .pages
                .iter()
                .map(|p| crate::session::Page {
                    id: p.id,
                    image: p.image.clone(),
                    ink: p.ink,
                    dpi: p.dpi,
                    brightness: p.brightness,
                    contrast: p.contrast,
                })
                .collect(),
            selected: self.selected_page,
            unsaved: self.unsaved,
        });
    }

    /// Closing the window: with unsaved pages it asks first. The session is written out
    /// before the app ends.
    fn handle_close(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        if self.unsaved && !self.pages.is_empty() && !self.closing {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close_asked = true;
            return;
        }
        if let Some(writer) = self.session.take() {
            writer.finish();
        }
    }

    /// The offer to restore the last run's pages, above the view.
    fn restore_banner(&mut self, ui: &mut egui::Ui) {
        let Some(stack) = &self.session_offer else {
            return;
        };
        let count = stack.pages.len();
        let mut answer = None;
        Frame::new()
            .fill(ACCENT_DARK)
            .stroke(Stroke::new(1.0, ACCENT))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(12, 9))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(tf!(
                            "{} page(s) from last time weren't saved as PDF.",
                            count
                        ))
                        .size(12.0),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(theme::secondary(t("Discard"))).clicked() {
                            answer = Some(false);
                        }
                        if ui.add(theme::primary(t("Restore"))).clicked() {
                            answer = Some(true);
                        }
                    });
                });
            });
        ui.add_space(12.0);
        match answer {
            Some(true) => self.restore_session(),
            Some(false) => self.discard_session(),
            None => {}
        }
    }

    /// Asks before archived PDFs are replaced by searchable versions.
    fn archive_ocr_question_ui(&mut self, ctx: &egui::Context) {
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

    /// Asks whether to close with pages that aren't saved yet.
    fn close_question_ui(&mut self, ctx: &egui::Context) {
        if !self.close_asked {
            return;
        }
        let mut answer = None;
        egui::Modal::new(Id::unique("close-question")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(
                RichText::new(tf!("{} page(s) aren't saved as PDF yet.", self.pages.len()))
                    .size(15.0)
                    .strong(),
            );
            ui.add_space(6.0);
            wrapped_label(
                ui,
                RichText::new(t(
                    "They are kept, and Papercrab offers them again when you open it next time.",
                ))
                .color(MUTED),
            );
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.add(theme::primary(t("Close"))).clicked() {
                    answer = Some(true);
                }
                if ui.add(theme::secondary(t("Keep working"))).clicked() {
                    answer = Some(false);
                }
            });
        });
        match answer {
            Some(true) => {
                self.close_asked = false;
                self.closing = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Some(false) => self.close_asked = false,
            None => {}
        }
    }

    /// The network scanner settings changed: search again with them.
    fn network_changed(&mut self) {
        self.backend = crate::scanner::platform_backend(
            self.config.network_scanners,
            &self.config.network_addresses,
        );
        if let Err(error) = self.config.save() {
            self.error = Some(error.to_string());
        }
        self.reload_devices();
    }

    fn check_for_update(&mut self) {
        if self.update_job.is_some() {
            return;
        }
        let channel = self.config.update_channel;
        self.update = UpdateState::Checking;
        self.update_job = Some(spawn_job(move || match update::check(channel) {
            Ok(Some(release)) => UpdateState::Available(release),
            Ok(None) => UpdateState::UpToDate,
            Err(error) => UpdateState::Failed(error),
        }));
    }

    fn install_update(&mut self, release: Release) {
        if self.update_job.is_some() {
            return;
        }
        self.update = UpdateState::Installing(release.version.clone());
        self.update_job = Some(spawn_job(move || match update::install(&release) {
            Ok(()) => UpdateState::Installed(release.version),
            Err(error) => UpdateState::Failed(error),
        }));
    }

    fn poll_update(&mut self) {
        let Some(rx) = &self.update_job else {
            return;
        };
        match rx.try_recv() {
            Ok(state) => {
                self.update_job = None;
                self.update = state;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.update_job = None;
                self.update = UpdateState::Failed(t("The update ended unexpectedly.").into());
            }
        }
    }

    fn set_update_channel(&mut self, channel: Channel) {
        if self.config.update_channel == channel {
            return;
        }
        self.config.update_channel = channel;
        if let Err(error) = self.config.save() {
            self.error = Some(error.to_string());
        }
        if matches!(
            self.update,
            UpdateState::Installing(_) | UpdateState::Installed(_)
        ) {
            return;
        }
        // A check still running asks for the old channel; its answer is replaced below.
        self.update_job = None;
        self.check_for_update();
    }

    fn reload_devices(&mut self) {
        if self.scanning {
            return;
        }
        let backend = self.backend.clone();
        self.loader = Some(spawn_job(move || Loaded::Devices(backend.list_devices())));
        self.status = t("Searching for scanners…").into();
    }

    fn poll_loader(&mut self) {
        let Some(rx) = &self.loader else {
            return;
        };
        match rx.try_recv() {
            Ok(Loaded::Devices(result)) => {
                self.loader = None;
                self.on_devices_loaded(result);
            }
            Ok(Loaded::Options(name, result)) => {
                self.loader = None;
                // Inzwischen ein anderes Gerät gewählt? Dann ist das Ergebnis veraltet.
                if self.selected_device.as_deref() == Some(name.as_str()) {
                    self.on_options_loaded(result);
                }
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => self.loader = None,
        }
    }

    fn on_devices_loaded(&mut self, result: Result<Vec<Device>, crate::error::ScanError>) {
        let previous_key = self.current_device().map(Device::match_key);
        match result {
            Ok(devices) => {
                self.devices = devices;
                let profile_device = self.pending_profile.as_ref().and_then(|profile| {
                    match_device(
                        &self.devices,
                        &DeviceSelector {
                            match_key: Some(profile.match_key.clone()),
                            backend: Some(profile.device_backend.clone()),
                            name: None,
                        },
                    )
                });
                self.selected_device = previous_key
                    .as_ref()
                    .and_then(|key| self.devices.iter().find(|d| &d.match_key() == key))
                    .or(profile_device)
                    .or_else(|| self.devices.first())
                    .map(|d| d.name.clone());
                if self.devices.is_empty() {
                    self.status =
                        t("No scanner found. Switch the device on and search again.").into();
                    self.device_options = None;
                } else {
                    self.status = tf!("{} scanner(s) found.", self.devices.len());
                    self.refresh_options();
                }
            }
            Err(e) => {
                self.error = Some(e.to_string());
                self.status = t("Scanner search failed").into();
                self.devices.clear();
                self.selected_device = None;
                self.device_options = None;
            }
        }
    }

    fn current_device(&self) -> Option<&Device> {
        self.selected_device
            .as_ref()
            .and_then(|name| self.devices.iter().find(|d| &d.name == name))
    }

    fn refresh_options(&mut self) {
        let Some(device) = self.current_device().cloned() else {
            self.device_options = None;
            return;
        };
        // Optionen des alten Geräts sofort verwerfen, damit kein Scan mit fremden Werten startet.
        self.device_options = None;
        let backend = self.backend.clone();
        self.loader = Some(spawn_job(move || {
            let result = backend.query_options(&device);
            Loaded::Options(device.name, result)
        }));
        self.status = t("Reading scanner options…").into();
    }

    fn on_options_loaded(&mut self, result: Result<DeviceOptions, crate::error::ScanError>) {
        match result {
            Ok(options) => {
                self.status = t("Ready").into();
                let preferred = if options.has_duplex_source() {
                    SourceKind::AdfDuplex
                } else if options.has_adf() {
                    SourceKind::AdfSimplex
                } else {
                    SourceKind::Flatbed
                };
                self.source_kind = preferred;
                self.source_value = options
                    .source_value_for(preferred)
                    .or_else(|| options.source_values().first().cloned());
                self.color_mode = prefer_color(options.color_modes());
                self.mode_value = options
                    .mode_value_for(self.color_mode)
                    .or_else(|| first_mode(&options));
                self.resolution = nearest_res(options.resolutions(), 300)
                    .or_else(|| options.current_resolution())
                    .unwrap_or(300);
                self.duplex = if preferred == SourceKind::AdfDuplex {
                    DuplexMode::Real
                } else {
                    DuplexMode::Off
                };
                self.advanced.clear();
                self.device_options = Some(options);
                // Profil (Standardprofil beim Start oder gerade gewählt) für genau dieses Gerät?
                if let Some(profile) = self.pending_profile.take() {
                    if self.current_device().map(Device::match_key).as_deref()
                        == Some(profile.match_key.as_str())
                    {
                        self.apply_profile_values(&profile);
                    }
                }
            }
            Err(e) => {
                self.pending_profile = None;
                self.error = Some(e.to_string());
                self.status = t("Scanner options unreadable").into();
            }
        }
    }

    /// Wählt das Gerät des Profils und übernimmt dessen Werte, sobald die Optionen gelesen sind.
    fn apply_profile(&mut self, profile: &DeviceProfile) {
        let selector = DeviceSelector {
            match_key: Some(profile.match_key.clone()),
            backend: Some(profile.device_backend.clone()),
            name: None,
        };
        match match_device(&self.devices, &selector).cloned() {
            Some(device) => {
                self.selected_device = Some(device.name.clone());
                self.pending_profile = Some(profile.clone());
                self.refresh_options();
            }
            None => {
                self.error = Some(tf!(
                    "Device of profile “{}” is not connected – values applied to the current device.",
                    profile.name
                ));
                self.apply_profile_values(profile);
            }
        }
    }

    fn apply_profile_values(&mut self, profile: &DeviceProfile) {
        if let Some(value) = &profile.source_value {
            self.source_value = Some(value.clone());
            self.source_kind = classify_source_value(value);
        } else {
            self.source_kind =
                source_kind_from_label(&profile.source_kind).unwrap_or(self.source_kind);
            self.source_value = self
                .device_options
                .as_ref()
                .and_then(|o| o.source_value_for(self.source_kind))
                .or_else(|| self.source_value.clone());
        }
        if let Some(value) = &profile.mode_value {
            self.mode_value = Some(value.clone());
            self.color_mode = classify_color_mode(value);
        } else {
            self.color_mode = color_mode_from_label(&profile.color_mode).unwrap_or(self.color_mode);
            self.mode_value = self
                .device_options
                .as_ref()
                .and_then(|o| o.mode_value_for(self.color_mode))
                .or_else(|| self.mode_value.clone());
        }
        if let Some(resolution) = profile.resolution {
            self.resolution = resolution;
        }
        self.duplex = match self.source_kind {
            SourceKind::AdfDuplex => DuplexMode::Real,
            SourceKind::AdfSimplex | SourceKind::Flatbed | SourceKind::Unknown => DuplexMode::Off,
        };
        self.advanced = profile
            .extra
            .iter()
            .map(|o| (o.name.clone(), o.value.clone()))
            .collect();
        self.profile_name = profile.name.clone();
        self.make_default = self.config.default_profile.as_deref() == Some(profile.name.as_str());
        self.status = tf!("Profile “{}” loaded.", profile.name);
    }

    fn source_option_name(&self) -> Option<String> {
        self.device_options
            .as_ref()
            .and_then(|o| o.source_option().map(|x| x.name.clone()))
    }

    fn mode_option_name(&self) -> Option<String> {
        self.device_options
            .as_ref()
            .and_then(|o| o.mode_option().map(|x| x.name.clone()))
    }

    fn resolution_option_name(&self) -> Option<String> {
        self.device_options
            .as_ref()
            .and_then(|o| o.resolution_option().map(|x| x.name.clone()))
    }

    fn set_source_kind(&mut self, kind: SourceKind) {
        self.source_kind = kind;
        self.source_value = self
            .device_options
            .as_ref()
            .and_then(|o| o.source_value_for(kind))
            .or_else(|| self.source_value.clone());
        self.duplex = match kind {
            SourceKind::AdfDuplex => DuplexMode::Real,
            SourceKind::Flatbed => DuplexMode::Off,
            SourceKind::AdfSimplex if self.duplex == DuplexMode::Real => DuplexMode::Off,
            _ => self.duplex,
        };
    }

    fn set_duplex(&mut self, mode: DuplexMode) {
        self.duplex = mode;
        match mode {
            DuplexMode::Real => self.set_source_kind(SourceKind::AdfDuplex),
            DuplexMode::TwoPass => self.set_source_kind(SourceKind::AdfSimplex),
            DuplexMode::Off => {
                if self.source_kind == SourceKind::AdfDuplex {
                    if let Some(value) = self
                        .device_options
                        .as_ref()
                        .and_then(|o| o.source_value_for(SourceKind::AdfSimplex))
                    {
                        self.source_kind = SourceKind::AdfSimplex;
                        self.source_value = Some(value);
                    }
                }
            }
        }
    }

    fn build_request(&self, kind: PendingScan) -> Option<ScanRequest> {
        let device = self.current_device()?.clone();
        let output_dir = self
            .temp_root
            .join(format!("scan-{}", chrono::Utc::now().timestamp_millis()));
        let _ = std::fs::create_dir_all(&output_dir);

        let source_value =
            if matches!(kind, PendingScan::Backs) || self.duplex == DuplexMode::TwoPass {
                self.device_options
                    .as_ref()
                    .and_then(|o| o.source_value_for(SourceKind::AdfSimplex))
                    .or_else(|| self.source_value.clone())
            } else if self.duplex == DuplexMode::Real {
                self.device_options
                    .as_ref()
                    .and_then(|o| o.source_value_for(SourceKind::AdfDuplex))
                    .or_else(|| self.source_value.clone())
            } else {
                self.source_value.clone()
            };
        let source_kind = source_value
            .as_deref()
            .map(classify_source_value)
            .unwrap_or(self.source_kind);
        let batch = matches!(source_kind, SourceKind::AdfSimplex | SourceKind::AdfDuplex);
        let core_names = [
            self.source_option_name(),
            self.mode_option_name(),
            self.resolution_option_name(),
        ];
        let extra = self
            .advanced
            .iter()
            .filter(|(name, _)| {
                !name.trim().is_empty()
                    && !core_names
                        .iter()
                        .flatten()
                        .any(|core| core.eq_ignore_ascii_case(name.trim()))
            })
            .map(|(name, value)| OptionOverride {
                name: name.trim().to_string(),
                value: value.clone(),
            })
            .collect();

        Some(ScanRequest {
            device,
            source_value,
            source_option_name: self.source_option_name(),
            mode_value: self.mode_value.clone(),
            mode_option_name: self.mode_option_name(),
            resolution: Some(self.resolution),
            resolution_option_name: self.resolution_option_name(),
            extra,
            output_dir,
            batch,
        })
    }

    fn start_scan(&mut self, kind: PendingScan) {
        if self.scanning {
            return;
        }
        if self.loader.is_some() {
            self.error =
                Some(t("Please wait a moment: the scanner is still being queried.").into());
            return;
        }
        self.error = None;
        if kind == PendingScan::Fronts {
            self.quick = None;
        }
        // The watch has to let go of the scanner before the scan opens it.
        if let Some((_, watch)) = self.button_watch.take() {
            watch.stop();
        }
        self.pending_scan = kind;
        let Some(request) = self.build_request(kind) else {
            self.error = Some(t("No scanner selected.").into());
            return;
        };
        self.cancel = CancelToken::new();
        let tidy = crate::image_ops::Tidy {
            straighten: self.config.straighten,
            trim_borders: self.config.trim_borders,
        };
        let handle = spawn_scan(self.backend.clone(), request, self.cancel.clone(), tidy);
        self.scan = Some(handle);
        self.scanning = true;
        self.progress_pages = 0;
        self.status = match kind {
            PendingScan::Fronts | PendingScan::None => t("Opening scanner…").into(),
            PendingScan::Backs => t("Scanning back sides…").into(),
            PendingScan::MorePage => t("Scanning another page…").into(),
        };
    }

    /// Whether the selected scanner reports buttons that can start a scan.
    fn scanner_has_buttons(&self) -> bool {
        self.device_options
            .as_ref()
            .is_some_and(|options| !crate::scanner::buttons::buttons(&options.raw).is_empty())
    }

    /// Keeps the button watch in step with what is going on, and starts a scan on a press:
    /// with one click to the PDF where a folder is set for that, else a plain scan.
    fn poll_scan_button(&mut self, ctx: &egui::Context) {
        let device = self.current_device().map(|d| d.name.clone());
        let wanted = self.config.scan_button
            && !self.scanning
            && self.loader.is_none()
            && self.scanner_has_buttons();
        match (&self.button_watch, device) {
            (Some((watched, watch)), Some(device)) if wanted && *watched == device => {
                if watch.pressed.try_iter().count() > 0 {
                    if self.quick_delivery().is_some() {
                        self.start_quick_scan();
                    } else {
                        self.start_scan(PendingScan::Fronts);
                    }
                }
                ctx.request_repaint_after(std::time::Duration::from_millis(300));
            }
            (None, Some(name)) if wanted => {
                if let Some(device) = self.current_device().cloned() {
                    let watch = crate::scanner::buttons::watch(
                        self.backend.clone(),
                        device,
                        crate::scanner::buttons::INTERVAL,
                    );
                    self.button_watch = Some((name, watch));
                }
            }
            // Not wanted any more, or another scanner was selected: dropping it ends it.
            _ => self.button_watch = None,
        }
    }

    /// Where a one-click scan delivers: Paperless if its folder is set, else the target folder.
    fn quick_delivery(&self) -> Option<Delivery> {
        self.paperless_dir
            .clone()
            .map(Delivery::Paperless)
            .or_else(|| self.target_dir.clone().map(Delivery::Folder))
    }

    /// Scans and, when the scan is done, makes the PDF and delivers it without further clicks.
    fn start_quick_scan(&mut self) {
        if let Some(delivery) = self.quick_delivery() {
            self.start_scan_then(delivery);
        }
    }

    /// Scans, and when the scan is done delivers it as `delivery` says.
    fn start_scan_then(&mut self, delivery: Delivery) {
        self.start_scan(PendingScan::Fronts);
        if self.scanning {
            self.quick = Some(delivery);
        }
    }

    /// The copier: scans and prints, on the printer chosen in Settings.
    fn start_copy(&mut self) {
        let printer = self.config.printer.clone();
        self.start_scan_then(Delivery::Print(printer, self.copies));
    }

    /// After a scan: a one-click scan goes on to the PDF, unless the back sides of a two-pass
    /// duplex scan are still to come.
    fn after_scan(&mut self, kind: PendingScan) {
        let backs_to_come = kind == PendingScan::Fronts && !self.pending_fronts.is_empty();
        if self.quick.is_none() || backs_to_come || self.pages.is_empty() {
            return;
        }
        if let Some(delivery) = self.quick.take() {
            self.start_pdf_job(self.config.filename_for_now(), delivery);
            self.clear_after_pdf = self.pdf_job.is_some();
        }
    }

    fn cancel_scan(&mut self) {
        if let Some(handle) = &self.scan {
            handle.cancel.cancel();
        }
        self.status = t("Cancelling scan…").into();
    }

    fn poll_scan(&mut self) {
        let Some(handle) = self.scan.take() else {
            return;
        };
        while let Ok(event) = handle.events.try_recv() {
            self.handle_event(event);
        }
        match handle.result.try_recv() {
            Ok(outcome) => {
                self.scanning = false;
                let kind = self.pending_scan;
                self.pending_scan = PendingScan::None;
                let _ = handle.thread.join();
                match outcome {
                    ScanOutcome::Ok { pages, unreadable } => {
                        let count = pages.len();
                        self.on_scan_finished(kind, pages);
                        // A one-click scan goes on to the PDF: the notification comes then.
                        if self.quick.is_none() {
                            self.notify(t("Scan done"), &tf!("{} page(s) scanned.", count));
                        }
                        self.after_scan(kind);
                        if !unreadable.is_empty() {
                            self.error = Some(tf!(
                                "{} page(s) could not be read: {}",
                                unreadable.len(),
                                unreadable.join("; ")
                            ));
                        }
                    }
                    ScanOutcome::Err(error) => {
                        self.quick = None;
                        if !matches!(error, crate::error::ScanError::Cancelled) {
                            self.notify(t("Scan failed"), &error.to_string());
                            self.error = Some(error.to_string());
                            self.status = t("Scan failed").into();
                        } else {
                            self.status = t("Scan cancelled").into();
                        }
                    }
                }
            }
            Err(TryRecvError::Empty) => self.scan = Some(handle),
            Err(TryRecvError::Disconnected) => {
                self.scanning = false;
                self.error = Some(t("The scan thread ended unexpectedly.").into());
                self.status = t("Scan failed").into();
            }
        }
    }

    fn handle_event(&mut self, event: ScanEvent) {
        match event {
            ScanEvent::Progress(text) => self.status = text,
            ScanEvent::Page { index, .. } => {
                self.progress_pages = index + 1;
                self.status = tf!("Page {} scanned…", index + 1);
            }
        }
    }

    fn on_scan_finished(&mut self, kind: PendingScan, scanned: Vec<ScannedPage>) {
        // Leerseiten bleiben hier drin (nur markiert): Beim Verzahnen müssen Vorder- und
        // Rückseiten paarweise passen. Gefiltert wird erst beim PDF-Erstellen.
        let mut new_pages: Vec<Page> = scanned
            .into_iter()
            .map(|page| {
                let id = self.next_page_id;
                self.next_page_id += 1;
                Page {
                    id,
                    image: Arc::new(page.image),
                    ink: page.ink,
                    dpi: page.dpi,
                    brightness: 0,
                    contrast: 0,
                    issues: page.issues,
                    texture: None,
                }
            })
            .collect();
        // In a stack from the feeder, a page of another length than the rest.
        let from_feeder = matches!(kind, PendingScan::Fronts | PendingScan::Backs)
            && self.source_kind != SourceKind::Flatbed;
        if from_feeder {
            let heights: Vec<u32> = new_pages.iter().map(|p| p.image.height()).collect();
            for (page, odd) in new_pages
                .iter_mut()
                .zip(crate::quality::length_outliers(&heights))
            {
                if odd {
                    page.issues.push(crate::quality::Issue::LengthDiffers);
                }
            }
        }
        let doubtful = new_pages.iter().filter(|p| !p.issues.is_empty()).count();
        if !new_pages.is_empty() {
            self.checkpoint();
        }
        if new_pages.is_empty() {
            self.error = Some(t("No readable pages were produced.").into());
            self.status = t("No pages").into();
            return;
        }
        match kind {
            PendingScan::Backs => {
                // Vorderseiten so nehmen, wie sie jetzt im Stapel liegen (evtl. gedreht/gelöscht);
                // ältere Seiten davor bleiben erhalten.
                let front_ids = std::mem::take(&mut self.pending_fronts);
                let (fronts, mut rest): (Vec<Page>, Vec<Page>) = std::mem::take(&mut self.pages)
                    .into_iter()
                    .partition(|page| front_ids.contains(&page.id));
                let front_count = fronts.len();
                let back_count = new_pages.len();
                let first = rest.len();
                rest.extend(interleave(&fronts, &new_pages));
                self.pages = rest;
                self.selected_page = Some(first);
                self.status = if front_count == back_count {
                    tf!("Duplex interleaved: {} pages.", self.pages.len())
                } else {
                    tf!(
                        "Duplex interleaved: {} pages. Note: {} fronts and {} backs.",
                        self.pages.len(),
                        front_count,
                        back_count
                    )
                };
            }
            PendingScan::Fronts => {
                if self.duplex == DuplexMode::TwoPass {
                    self.pending_fronts = new_pages.iter().map(|page| page.id).collect();
                    self.selected_page = Some(self.pages.len());
                    self.pages.append(&mut new_pages);
                    self.status = t("Fronts done. Flip the stack and scan the back sides.").into();
                } else {
                    self.pages.append(&mut new_pages);
                    self.selected_page.get_or_insert(0);
                    self.status = tf!("{} page(s) in the stack.", self.pages.len());
                }
            }
            PendingScan::MorePage | PendingScan::None => {
                self.pages.append(&mut new_pages);
                self.selected_page.get_or_insert(0);
                self.status = tf!("{} page(s) in the stack.", self.pages.len());
            }
        }
        if doubtful > 0 {
            self.status = format!(
                "{} {}",
                self.status,
                tf!("{} page(s) need a look.", doubtful)
            );
        }
    }

    fn is_blank(&self, page: &Page) -> bool {
        crate::scanner::blank::is_blank(page.ink, self.config.blank_threshold_percent)
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            pages: self.pages.clone(),
            selected_page: self.selected_page,
            pending_fronts: self.pending_fronts.clone(),
        }
    }

    fn restore(&mut self, snapshot: Snapshot) {
        self.marked.clear();
        self.pages = snapshot.pages;
        self.selected_page = snapshot.selected_page;
        self.pending_fronts = snapshot.pending_fronts;
    }

    /// Remembers the page stack before it changes, so the change can be undone.
    fn checkpoint(&mut self) {
        self.undo.push(self.snapshot());
        if self.undo.len() > UNDO_STEPS {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn undo(&mut self) {
        if self.scanning {
            return;
        }
        if let Some(snapshot) = self.undo.pop() {
            self.redo.push(self.snapshot());
            self.restore(snapshot);
            self.status = t("Undone.").into();
        }
    }

    fn redo(&mut self) {
        if self.scanning {
            return;
        }
        if let Some(snapshot) = self.redo.pop() {
            self.undo.push(self.snapshot());
            self.restore(snapshot);
            self.status = t("Redone.").into();
        }
    }

    /// What a screen reader says for a page's thumbnail.
    fn page_name(&self, index: usize) -> String {
        let name = tf!("Page {} of {}", index + 1, self.pages.len());
        let mut name = if self.is_blank(&self.pages[index]) {
            format!("{name}, {}", t("blank"))
        } else {
            name
        };
        for issue in &self.pages[index].issues {
            name = format!("{name}, {}", issue.describe());
        }
        name
    }

    fn page_ids(&self) -> Vec<u64> {
        self.pages.iter().map(|page| page.id).collect()
    }

    /// The pages an action applies to: those picked together, or the selected one.
    fn target_pages(&self) -> Vec<usize> {
        crate::selection::targets(&self.marked, self.selected_page, &self.page_ids())
    }

    /// A click on a page; Ctrl and Shift pick several (see `selection::click`).
    fn click_page(&mut self, index: usize, modifiers: egui::Modifiers) {
        let ids = self.page_ids();
        crate::selection::click(
            &mut self.marked,
            &mut self.selected_page,
            &ids,
            index,
            modifiers.command,
            modifiers.shift,
        );
    }

    fn select_all(&mut self) {
        if self.pages.len() > 1 {
            self.marked = self.page_ids().into_iter().collect();
        }
    }

    fn rotate_selected(&mut self, clockwise: bool) {
        let targets = self.target_pages();
        if targets.is_empty() {
            return;
        }
        self.checkpoint();
        for index in targets {
            let page = &mut self.pages[index];
            page.image = Arc::new(if clockwise {
                page.image.rotate90()
            } else {
                page.image.rotate270()
            });
            page.texture = None;
        }
    }

    fn select_neighbour(&mut self, step: isize) {
        if self.pages.is_empty() {
            return;
        }
        let last = self.pages.len() as isize - 1;
        let index = self.selected_page.map_or(0, |i| i as isize + step);
        self.selected_page = Some(index.clamp(0, last) as usize);
        self.marked.clear();
    }

    fn delete_selected(&mut self) {
        let targets = self.target_pages();
        let Some(&first) = targets.first() else {
            return;
        };
        self.checkpoint();
        let mut index = 0;
        self.pages.retain(|_| {
            index += 1;
            !targets.contains(&(index - 1))
        });
        self.marked.clear();
        self.selected_page = if self.pages.is_empty() {
            None
        } else {
            Some(first.min(self.pages.len() - 1))
        };
    }

    /// Moves the page at `from` to where the page at `to` is; a page of the group picked
    /// together takes the whole group along.
    fn move_page(&mut self, from: usize, to: usize) {
        if from == to || from >= self.pages.len() {
            return;
        }
        let moving = match self.target_pages() {
            group if group.contains(&from) => group,
            _ => vec![from],
        };
        if moving.contains(&to) {
            return;
        }
        self.checkpoint();
        let (pages, landed) =
            crate::selection::move_group(std::mem::take(&mut self.pages), &moving, to);
        self.pages = pages;
        self.selected_page = Some(landed);
    }

    fn page_texture(&mut self, ctx: &egui::Context, index: usize) -> Option<egui::TextureHandle> {
        let page = self.pages.get_mut(index)?;
        if page.texture.is_none() {
            let color = if page.brightness == 0 && page.contrast == 0 {
                dynimage_to_colorimage(&page.image)
            } else {
                // Adjusting the small preview copy keeps the sliders quick.
                let small = page.image.thumbnail(PREVIEW_MAX_SIDE, PREVIEW_MAX_SIDE);
                dynimage_to_colorimage(&crate::image_ops::adjust(
                    &small,
                    page.brightness,
                    page.contrast,
                ))
            };
            page.texture = Some(ctx.load_texture(
                format!("scan-page-{}", page.id),
                color,
                egui::TextureOptions::LINEAR,
            ));
        }
        page.texture.clone()
    }

    /// The pages for the PDFs: one list per document (several when the stack is split at blank
    /// sheets), without blank pages if those are to be removed.
    fn pdf_documents(&self) -> Result<Vec<Vec<PdfPage>>, String> {
        if self.pages.is_empty() {
            return Err(t("Scan at least one page first.").into());
        }
        let blank: Vec<bool> = self.pages.iter().map(|page| self.is_blank(page)).collect();
        let documents = if self.config.split_at_blank {
            let sides = if self.duplex == DuplexMode::Off { 1 } else { 2 };
            crate::scanner::blank::split_at_blank_sheets(&blank, sides)
        } else {
            vec![(0..self.pages.len()).collect()]
        };
        let documents: Vec<Vec<PdfPage>> = documents
            .into_iter()
            .map(|pages| {
                pages
                    .into_iter()
                    .filter(|&i| !(self.remove_blank_pages && blank[i]))
                    .map(|i| {
                        let page = &self.pages[i];
                        (page.image.clone(), page.dpi, page.brightness, page.contrast)
                    })
                    .collect::<Vec<_>>()
            })
            .filter(|pages| !pages.is_empty())
            .collect();
        if documents.is_empty() {
            return Err(t("No pages left after the blank-page filter.").into());
        }
        Ok(documents)
    }

    /// Makes the PDFs in the background and puts each where `delivery` says. `output_name` is
    /// the file name; several documents get -1, -2, … added.
    fn start_pdf_job(&mut self, output_name: String, delivery: Delivery) {
        let documents = match self.pdf_documents() {
            Ok(documents) => documents,
            Err(error) => {
                self.error = Some(error);
                return;
            }
        };
        let mut options = self.pdf_options();
        // The recognized text goes into the archive; a name from it only where no name was
        // picked by hand.
        options.want_text = options.ocr_enabled;
        let name_from_content =
            self.config.name_from_content && !matches!(delivery, Delivery::File(_));
        // Paperless can't read a protected PDF.
        if matches!(delivery, Delivery::Paperless(_)) {
            options.password = None;
        }
        // On paper, neither the text layer nor a password help, and OCR takes time.
        if matches!(delivery, Delivery::Print(..)) {
            (options.ocr_enabled, options.pdfa, options.password) = (false, false, None);
        }
        let job_dir = self
            .temp_root
            .join(format!("pdf-{}", chrono::Utc::now().timestamp_millis()));
        self.status = if options.ocr_enabled {
            t("Creating PDF, running text recognition…").into()
        } else {
            t("Creating PDF…").into()
        };
        self.pdf_job = Some(spawn_job(move || {
            let result = (|| {
                std::fs::create_dir_all(&job_dir).map_err(|e| e.to_string())?;
                if let Delivery::Images(output) = &delivery {
                    // Every page of the stack, whichever document it would go to.
                    let pages: Vec<_> = documents
                        .iter()
                        .flatten()
                        .map(|(image, dpi, brightness, contrast)| {
                            (
                                crate::image_ops::adjust(image, *brightness, *contrast),
                                *dpi,
                            )
                        })
                        .collect();
                    let files = pdf::export_images(&pages, output, options.quality)
                        .map_err(|e| e.to_string())?;
                    let message = tf!(
                        "{} image(s) saved, the first: {}",
                        files.len(),
                        files[0].display()
                    );
                    return Ok(PdfDone {
                        message,
                        files,
                        kept: Vec::new(),
                    });
                }
                let count = documents.len();
                let mut files = Vec::with_capacity(count);
                let mut kept = Vec::new();
                for (n, document) in documents.iter().enumerate() {
                    let number = (count > 1).then_some(n + 1);
                    let pages: Vec<_> = document
                        .iter()
                        .map(|(image, dpi, brightness, contrast)| {
                            (
                                crate::image_ops::adjust(image, *brightness, *contrast),
                                *dpi,
                            )
                        })
                        .collect();
                    let mut pdf_path = pdf::numbered(&job_dir.join(&output_name), number);
                    let text =
                        pdf::create_pdf(&pages, &pdf_path, &options).map_err(|e| e.to_string())?;
                    let content_name = text.as_deref().filter(|_| name_from_content);
                    if let Some(name) = content_name.and_then(pdf::name_from_text) {
                        let named = job_dir.join(name);
                        std::fs::rename(&pdf_path, &named).map_err(|e| e.to_string())?;
                        pdf_path = named;
                    }
                    files.push(match &delivery {
                        Delivery::File(output) => {
                            let output = pdf::numbered(output, number);
                            std::fs::copy(&pdf_path, &output)
                                .map_err(|e| format!("{}: {e}", output.display()))?;
                            output
                        }
                        // Never over a file that is there: a number is added instead.
                        Delivery::Paperless(dir) | Delivery::Folder(dir) => {
                            pdf::send_to_paperless(&pdf_path, dir).map_err(|e| e.to_string())?
                        }
                        Delivery::Print(printer, copies) => {
                            crate::outbox::print(&pdf_path, printer.as_deref(), *copies)?;
                            pdf_path.clone()
                        }
                        Delivery::Mail(dir) => {
                            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                            pdf::send_to_paperless(&pdf_path, dir).map_err(|e| e.to_string())?
                        }
                        Delivery::Images(_) => unreachable!("handled above"),
                    });
                    if matches!(delivery, Delivery::File(_) | Delivery::Folder(_)) {
                        let file = files.last().expect("just added").clone();
                        kept.push((file, text.unwrap_or_default()));
                    }
                }
                let message = match (&delivery, files.as_slice()) {
                    (Delivery::File(_) | Delivery::Folder(_), [file]) => {
                        tf!("PDF saved: {}", file.display())
                    }
                    (Delivery::File(_) | Delivery::Folder(_), files) => tf!(
                        "{} PDFs saved, the first: {}",
                        files.len(),
                        files[0].display()
                    ),
                    (Delivery::Images(_), _) => unreachable!("handled above"),
                    (Delivery::Print(..), _) => tf!("{} PDF(s) sent to the printer.", files.len()),
                    (Delivery::Mail(_), _) => {
                        let subject = files[0]
                            .file_stem()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        crate::outbox::email(&files, &subject)?;
                        tf!("{} PDF(s) handed to the mail program.", files.len())
                    }
                    (Delivery::Paperless(_), [file]) => {
                        tf!("Sent to Paperless: {}", file.display())
                    }
                    (Delivery::Paperless(_), files) => {
                        tf!("{} PDFs sent to Paperless.", files.len())
                    }
                };
                Ok(PdfDone {
                    message,
                    files,
                    kept,
                })
            })();
            let _ = std::fs::remove_dir_all(&job_dir);
            result
        }));
    }

    fn poll_pdf_job(&mut self) {
        let Some(rx) = &self.pdf_job else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok(PdfDone {
                message,
                files,
                kept,
            })) => {
                self.pdf_job = None;
                self.notify(t("Done"), &message);
                self.status = message;
                if !kept.is_empty() {
                    let now = chrono::Utc::now().timestamp();
                    let count = kept.len();
                    for (path, text) in kept {
                        self.archive.add(path, now, &text);
                    }
                    // Newest first: the ones just added are at the top.
                    let twins: Vec<String> = (0..count)
                        .filter_map(|i| self.archive.duplicate_of(i))
                        .map(|twin| {
                            let entry = &self.archive.entries[twin];
                            let date = chrono::DateTime::from_timestamp(entry.saved, 0)
                                .map(|d| {
                                    d.with_timezone(&chrono::Local)
                                        .format("%Y-%m-%d")
                                        .to_string()
                                })
                                .unwrap_or_default();
                            format!("{} ({date})", entry.path.display())
                        })
                        .collect();
                    if !twins.is_empty() {
                        self.notice = Some(tf!(
                            "This looks like a document you saved before: {}",
                            twins.join(", ")
                        ));
                    }
                    self.save_archive();
                }
                self.unsaved = false;
                // Title and keywords were this document's; the password stays for the next.
                self.doc_title.clear();
                self.doc_keywords.clear();
                // Printed copies and mail attachments are no files the user keeps.
                if !files.iter().any(|f| f.starts_with(&self.temp_root)) {
                    self.config.remember_files(&files);
                }
                if let Err(error) = self.config.save() {
                    self.error = Some(error.to_string());
                }
                // A one-click scan is delivered: the stack is free for the next one.
                if std::mem::take(&mut self.clear_after_pdf) {
                    self.checkpoint();
                    self.pages.clear();
                    self.selected_page = None;
                    self.pending_fronts.clear();
                }
            }
            Ok(Err(error)) => {
                self.pdf_job = None;
                self.clear_after_pdf = false;
                self.notify(t("PDF failed"), &error);
                self.error = Some(error);
                self.status = t("PDF failed").into();
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.pdf_job = None;
                self.error = Some(t("PDF creation ended unexpectedly.").into());
            }
        }
    }

    fn pdf_options(&self) -> PdfOptions {
        PdfOptions {
            ocr_enabled: self.ocr_enabled,
            ocr_language: self.ocr_language.clone(),
            title: Some(self.doc_title.clone()),
            author: Some(self.config.pdf_author.clone()),
            keywords: Some(self.doc_keywords.clone()),
            password: Some(self.doc_password.clone()),
            quality: self.config.pdf_quality,
            pdfa: self.config.pdfa,
            rotate_pages: self.config.rotate_pages,
            want_text: false,
        }
    }

    fn save_pdf_dialog(&mut self) {
        self.error = None;
        if self.pdf_job.is_some() {
            return;
        }
        if let Err(error) = self.pdf_documents().map(|_| ()) {
            self.error = Some(error);
            return;
        }
        let suggested = self.config.filename_for_now();
        let dir = self
            .target_dir
            .clone()
            .unwrap_or_else(|| PathBuf::from("."));
        let Some(mut output) = rfd::FileDialog::new()
            .set_title(t("Save PDF"))
            .set_directory(&dir)
            .set_file_name(&suggested)
            .add_filter("PDF", &["pdf"])
            .save_file()
        else {
            return;
        };
        if output.extension().is_none() {
            output.set_extension("pdf");
        }
        self.start_pdf_job(suggested, Delivery::File(output));
    }

    /// A desktop notification, when the window is in the background and they are wanted.
    fn notify(&self, title: &str, body: &str) {
        if self.config.notifications && !self.focused && self.screenshot_path.is_none() {
            crate::notify::show(title, body);
        }
    }

    /// Makes every archived PDF without text searchable, one after the other.
    fn start_archive_ocr(&mut self) {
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

    fn poll_archive_ocr(&mut self) {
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

    fn save_archive(&mut self) {
        self.archive_duplicates = None;
        if let Some(path) = &self.archive_path {
            if let Err(error) = self.archive.save(path) {
                self.error = Some(format!("{}: {error}", path.display()));
            }
        }
    }

    /// Asks for a folder and adds the PDFs in it (and the folders in it) to the archive, with
    /// their text.
    fn add_folder_to_archive(&mut self) {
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

    fn poll_archive_job(&mut self) {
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

    fn archive_view(&mut self, ui: &mut egui::Ui, height: f32) {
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

    /// Prints the stack: one PDF per document, on the printer chosen in Settings.
    fn print_pages(&mut self) {
        if self.pdf_job.is_none() {
            let printer = self.config.printer.clone();
            self.start_pdf_job(
                self.config.filename_for_now(),
                Delivery::Print(printer, self.copies),
            );
        }
    }

    /// Makes the PDF and opens a new message with it attached.
    fn email_pages(&mut self) {
        if self.pdf_job.is_none() {
            let dir = self.temp_root.join("mail");
            self.start_pdf_job(self.config.filename_for_now(), Delivery::Mail(dir));
        }
    }

    /// Asks where, and saves the pages as image files (PNG, JPEG or TIFF by the name's ending).
    fn save_images_dialog(&mut self) {
        self.error = None;
        if self.pdf_job.is_some() {
            return;
        }
        if let Err(error) = self.pdf_documents().map(|_| ()) {
            self.error = Some(error);
            return;
        }
        let suggested = PathBuf::from(self.config.filename_for_now()).with_extension("png");
        let dir = self
            .target_dir
            .clone()
            .unwrap_or_else(|| PathBuf::from("."));
        let Some(mut output) = rfd::FileDialog::new()
            .set_title(t("Save pages as images"))
            .set_directory(&dir)
            .set_file_name(suggested.to_string_lossy())
            .add_filter("PNG", &["png"])
            .add_filter("JPEG", &["jpg", "jpeg"])
            .add_filter("TIFF", &["tif", "tiff"])
            .save_file()
        else {
            return;
        };
        let known = output.extension().is_some_and(|e| {
            ["png", "jpg", "jpeg", "tif", "tiff"]
                .iter()
                .any(|known| e.eq_ignore_ascii_case(known))
        });
        if !known {
            output.set_extension("png");
        }
        self.start_pdf_job(self.config.filename_for_now(), Delivery::Images(output));
    }

    /// Reads the selected page's text in the background (as it looks with its brightness and
    /// contrast) and shows it in a window.
    fn read_page_text(&mut self) {
        let Some(page) = self.selected_page.and_then(|i| self.pages.get(i)) else {
            return;
        };
        if self.text_job.is_some() {
            return;
        }
        let (image, brightness, contrast) = (page.image.clone(), page.brightness, page.contrast);
        let language = self.ocr_language.clone();
        self.status = t("Reading the page's text…").into();
        self.text_job = Some(spawn_job(move || {
            let page = crate::image_ops::adjust(&image, brightness, contrast);
            pdf::read_text(&page, &language).map_err(|e| e.to_string())
        }));
    }

    fn poll_text_job(&mut self) {
        let Some(rx) = &self.text_job else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok(text)) => {
                self.text_job = None;
                self.status = t("Ready").into();
                self.page_payment = crate::payment::find(&text).map(|payment| (payment, None));
                self.page_text = Some(if text.is_empty() {
                    t("No text found on this page.").into()
                } else {
                    text
                });
            }
            Ok(Err(error)) => {
                self.text_job = None;
                self.error = Some(error);
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => self.text_job = None,
        }
    }

    /// The windows over the main view: the document's details and a page's text.
    fn windows_ui(&mut self, ctx: &egui::Context) {
        let mut open = self.details_open;
        egui::Window::new(t("Document details"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(360.0)
            .show(ctx, |ui| {
                egui::Grid::new("details").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                    let label = ui.label(t("Title"));
                    ui.add(egui::TextEdit::singleline(&mut self.doc_title).desired_width(240.0))
                        .labelled_by(label.id);
                    ui.end_row();
                    let label = ui.label(t("Keywords"));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.doc_keywords)
                            .desired_width(240.0)
                            .hint_text(t("invoice, 2026")),
                    )
                    .labelled_by(label.id);
                    ui.end_row();
                    let label = ui.label(t("Author"));
                    if ui
                        .add(egui::TextEdit::singleline(&mut self.config.pdf_author).desired_width(240.0))
                        .labelled_by(label.id)
                        .lost_focus()
                    {
                        let _ = self.config.save();
                    }
                    ui.end_row();
                    let label = ui.label(t("Password"));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.doc_password)
                            .password(true)
                            .desired_width(240.0),
                    )
                    .labelled_by(label.id);
                    ui.end_row();
                });
                ui.add_space(6.0);
                wrapped_label(
                    ui,
                    RichText::new(t("Title and keywords go into the next PDF's properties and are cleared after it. The author is remembered. A password protects the PDFs you save until you close the app or clear it; PDFs sent to Paperless are never protected, and it is never stored."))
                        .size(10.5)
                        .color(MUTED),
                );
            });
        self.details_open = open;

        let mut close = false;
        if let Some(text) = &mut self.page_text {
            let mut open = true;
            let payment = &mut self.page_payment;
            egui::Window::new(t("Text on this page"))
                .open(&mut open)
                .collapsible(false)
                .default_size([460.0, 420.0])
                .show(ctx, |ui| {
                    if let Some((payment, code)) = payment {
                        payment_ui(ui, payment, code);
                        ui.separator();
                    }
                    if ui.button(t("Copy all")).clicked() {
                        ui.ctx().copy_text(text.clone());
                    }
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        // Editable so it can be selected and copied in parts; changes go nowhere.
                        named(
                            ui.add(
                                egui::TextEdit::multiline(text)
                                    .desired_width(f32::INFINITY)
                                    .desired_rows(16),
                            ),
                            egui::Role::TextInput,
                            t("Text on this page"),
                        );
                    });
                });
            close = !open;
        }
        if close {
            self.page_text = None;
            self.page_payment = None;
        }
    }

    fn send_to_paperless(&mut self) {
        self.error = None;
        if self.pdf_job.is_some() {
            return;
        }
        let Some(consume) = self.paperless_dir.clone() else {
            self.error = Some(t("No Paperless consume folder set.").into());
            return;
        };
        let suggested = self.config.filename_for_now();
        self.start_pdf_job(suggested, Delivery::Paperless(consume));
    }

    /// Asks for image or PDF files and adds their pages to the stack.
    fn add_files_dialog(&mut self) {
        let mut dialog = rfd::FileDialog::new()
            .set_title(t("Add pages from files"))
            .add_filter(t("Images and PDFs"), crate::import::EXTENSIONS);
        if let Some(dir) = &self.target_dir {
            dialog = dialog.set_directory(dir);
        }
        if let Some(files) = dialog.pick_files() {
            self.import_files(files);
        }
    }

    /// Reads the files in the background; their pages join the stack when it is done.
    fn import_files(&mut self, mut files: Vec<PathBuf>) {
        if files.is_empty() || self.import_job.is_some() || self.scanning {
            return;
        }
        files.sort();
        self.error = None;
        self.status = tf!("Reading {} file(s)…", files.len());
        let dpi = self.resolution;
        self.import_job = Some(spawn_job(move || crate::import::load(&files, dpi)));
    }

    fn poll_import(&mut self) {
        let Some(rx) = &self.import_job else {
            return;
        };
        match rx.try_recv() {
            Ok((pages, failed)) => {
                self.import_job = None;
                if !pages.is_empty() {
                    self.on_scan_finished(PendingScan::None, pages);
                } else {
                    self.status = t("No pages added.").into();
                }
                if !failed.is_empty() {
                    self.error = Some(tf!(
                        "{} file(s) could not be read: {}",
                        failed.len(),
                        failed.join("; ")
                    ));
                }
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => self.import_job = None,
        }
    }

    /// Straightens the selected page (as the scan does when that is switched on).
    fn straighten_selected(&mut self) {
        let tilted: Vec<(usize, f32)> = self
            .target_pages()
            .into_iter()
            .map(|index| {
                (
                    index,
                    crate::image_ops::skew_degrees(&self.pages[index].image),
                )
            })
            .filter(|(_, skew)| *skew != 0.0)
            .collect();
        if tilted.is_empty() {
            self.status = t("Nothing to straighten.").into();
            return;
        }
        self.checkpoint();
        for &(index, skew) in &tilted {
            let page = &mut self.pages[index];
            page.image = Arc::new(crate::image_ops::rotate(&page.image, -skew));
            page.ink = crate::scanner::blank::ink_fraction(&page.image);
            page.texture = None;
        }
        self.status = match tilted[..] {
            [(_, skew)] => tf!("Straightened by {}°.", format!("{:.1}", skew.abs())),
            _ => tf!("{} pages straightened.", tilted.len()),
        };
    }

    fn sync_config(&mut self) {
        self.config.target_dir = self.target_dir.clone();
        self.config.paperless_consume_dir = self.paperless_dir.clone();
        self.config.ocr_enabled = self.ocr_enabled;
        self.config.ocr_language = self.ocr_language.clone();
        self.config.filename_schema = self.filename_schema.clone();
        self.config.remove_blank_pages = self.remove_blank_pages;
    }

    fn save_settings(&mut self) {
        self.sync_config();
        match self.config.save() {
            Ok(()) => self.status = t("Settings saved.").into(),
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn save_profile(&mut self) {
        let Some(device) = self.current_device().cloned() else {
            self.error = Some(t("No scanner selected for a profile.").into());
            return;
        };
        let name = if self.profile_name.trim().is_empty() {
            format!(
                "{} {} – {} – {} dpi {}",
                device.vendor,
                device.model,
                self.source_kind.label(),
                self.resolution,
                self.color_mode.label()
            )
            .trim()
            .to_string()
        } else {
            self.profile_name.trim().to_string()
        };
        let profile = DeviceProfile {
            name: name.clone(),
            device_vendor: device.vendor.clone(),
            device_model: device.model.clone(),
            device_backend: device.backend.clone(),
            match_key: device.match_key(),
            source_value: self.source_value.clone(),
            source_option_name: self.source_option_name(),
            source_kind: self.source_kind.label_de().to_string(),
            mode_value: self.mode_value.clone(),
            mode_option_name: self.mode_option_name(),
            color_mode: self.color_mode.label_de().to_string(),
            resolution: Some(self.resolution),
            resolution_option_name: self.resolution_option_name(),
            extra: self
                .advanced
                .iter()
                .filter(|(name, _)| !name.trim().is_empty())
                .map(|(name, value)| OptionOverride {
                    name: name.clone(),
                    value: value.clone(),
                })
                .collect(),
        };
        self.config.upsert_profile(profile);
        if self.make_default {
            self.config.default_profile = Some(name.clone());
        }
        self.sync_config();
        match self.config.save() {
            Ok(()) => {
                self.profile_name = name.clone();
                self.status = tf!("Profile “{}” saved.", name);
            }
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn delete_profile(&mut self) {
        let name = self.profile_name.trim().to_string();
        if name.is_empty() {
            return;
        }
        self.config.profiles.retain(|profile| profile.name != name);
        if self.config.default_profile.as_deref() == Some(name.as_str()) {
            self.config.default_profile = None;
        }
        self.profile_name.clear();
        self.make_default = false;
        match self.config.save() {
            Ok(()) => self.status = t("Profile deleted.").into(),
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn override_value(&self, name: &str) -> Option<String> {
        self.advanced
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
    }

    fn set_override(&mut self, name: &str, value: String) {
        if let Some((_, current)) = self
            .advanced
            .iter_mut()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
        {
            *current = value;
        } else {
            self.advanced.push((name.to_string(), value));
        }
    }

    fn handle_screenshot(&mut self, ctx: &egui::Context) {
        self.frame_count = self.frame_count.saturating_add(1);
        if let Some(path) = self.screenshot_path.clone() {
            // Nach ~120 Bildern; läuft die Scannersuche noch, etwas länger warten (höchstens 600).
            let ready =
                self.frame_count >= 120 && (self.loader.is_none() || self.frame_count >= 600);
            if ready && !self.screenshot_requested {
                self.screenshot_requested = true;
                ctx.request_screenshot(move |image| {
                    let [w, h] = image.size.map(|n| n as u32);
                    let saved = image::save_buffer(
                        &path,
                        image.as_raw(),
                        w,
                        h,
                        image::ExtendedColorType::Rgba8,
                    );
                    if let Err(error) = &saved {
                        eprintln!("Could not save screenshot: {error}");
                    }
                    std::process::exit(saved.is_err() as i32);
                });
            }
            ctx.request_repaint();
        }
    }

    /// Keyboard shortcuts; none while a text field has the keyboard.
    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, Modifiers};
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let cmd = Modifiers::COMMAND;
        let pressed = |modifiers, key| ctx.input_mut(|i| i.consume_key(modifiers, key));
        // The longer combination first: Ctrl+Z also matches while Shift is held.
        if pressed(cmd | Modifiers::SHIFT, Key::Z) || pressed(cmd, Key::Y) {
            self.redo();
        } else if pressed(cmd, Key::Z) {
            self.undo();
        } else if pressed(cmd, Key::S) {
            if !self.pages.is_empty() {
                self.save_pdf_dialog();
            }
        } else if pressed(cmd | Modifiers::SHIFT, Key::Enter) {
            if !self.scanning && self.current_device().is_some() {
                self.start_quick_scan();
            }
        } else if pressed(cmd, Key::Enter) {
            if !self.scanning && self.current_device().is_some() {
                self.start_scan(PendingScan::Fronts);
            }
        } else if pressed(Modifiers::NONE, Key::Escape) {
            if self.scanning {
                self.cancel_scan();
            } else if self.crop.take().is_none() {
                self.marked.clear();
            }
        } else if self.crop.is_some() && pressed(Modifiers::NONE, Key::Enter) {
            self.apply_crop();
        } else if pressed(cmd, Key::A) {
            self.select_all();
        } else if pressed(Modifiers::NONE, Key::F5) {
            self.reload_devices();
        } else if pressed(Modifiers::NONE, Key::Delete) {
            self.delete_selected();
        } else if pressed(Modifiers::SHIFT, Key::R) {
            self.rotate_selected(false);
        } else if pressed(Modifiers::NONE, Key::R) {
            self.rotate_selected(true);
        } else if pressed(Modifiers::NONE, Key::ArrowLeft) {
            self.select_neighbour(-1);
        } else if pressed(Modifiers::NONE, Key::ArrowRight) {
            self.select_neighbour(1);
        } else {
            for (key, view) in [
                (Key::Num1, View::Scan),
                (Key::Num2, View::Pages),
                (Key::Num3, View::Profiles),
                (Key::Num4, View::Archive),
                (Key::Num5, View::Settings),
            ] {
                if pressed(cmd, key) {
                    self.view = view;
                }
            }
        }
    }

    fn busy(&self) -> bool {
        self.scanning
            || self.loader.is_some()
            || self.pdf_job.is_some()
            || self.import_job.is_some()
            || self.text_job.is_some()
            || self.archive_job.is_some()
            || self.archive_ocr.is_some()
    }
}

impl eframe::App for ScanApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.focused = ctx.input(|i| i.viewport().focused).unwrap_or(true);
        self.poll_scan();
        self.poll_loader();
        self.poll_pdf_job();
        self.poll_update();
        self.poll_import();
        self.poll_text_job();
        self.poll_archive_job();
        self.poll_archive_ocr();
        self.poll_session();
        self.sync_session();
        self.handle_close(&ctx);
        self.poll_scan_button(&ctx);
        self.handle_shortcuts(&ctx);
        // Files dropped on the window join the stack.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        });
        self.import_files(dropped);
        if self.update_job.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        if self.busy() {
            // Hintergrundarbeit läuft: regelmäßig nachsehen, sonst nur bei Eingaben neu zeichnen.
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        paint_background(ui);

        egui::Panel::left("navigation")
            .default_size(232.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(theme::SIDEBAR)
                    .inner_margin(Margin::same(16)),
            )
            .show(ui, |ui| self.sidebar_ui(ui));

        egui::CentralPanel::default()
            // Room between the sidebar, the window's edge and the content.
            .frame(Frame::NONE.inner_margin(Margin {
                left: 22,
                right: 22,
                top: 0,
                bottom: 12,
            }))
            .show(ui, |ui| {
                ui.add_space(20.0);
                self.header_ui(ui);
                ui.add_space(12.0);
                self.restore_banner(ui);
                if let Some(notice) = self.notice.clone() {
                    if notice_banner(ui, &notice) {
                        self.notice = None;
                    }
                    ui.add_space(12.0);
                }
                if let Some(error) = &self.error {
                    error_banner(ui, error);
                    ui.add_space(12.0);
                }

                let footer_height = 70.0;
                let body_height = (ui.available_height() - footer_height - 10.0).max(220.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), body_height),
                    Layout::top_down(Align::Min),
                    |ui| match self.view {
                        View::Scan => self.scan_view(ui, body_height),
                        View::Pages => self.pages_view(ui, body_height),
                        View::Profiles => self.profiles_view(ui, body_height),
                        View::Archive => self.archive_view(ui, body_height),
                        View::Settings => self.settings_view(ui, body_height),
                    },
                );
                ui.add_space(10.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), footer_height - 10.0),
                    Layout::right_to_left(Align::Center),
                    |ui| self.footer_ui(ui),
                );
            });

        self.windows_ui(&ctx);
        self.close_question_ui(&ctx);
        self.archive_ocr_question_ui(&ctx);
        self.handle_screenshot(&ctx);
    }
}

impl ScanApp {
    fn sidebar_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let logo = self.logo.get_or_insert_with(|| {
                let png = image::load_from_memory(LOGO_PNG).expect("built-in logo is a valid PNG");
                ui.ctx().load_texture(
                    "papercrab-logo",
                    dynimage_to_colorimage(&png),
                    egui::TextureOptions::LINEAR,
                )
            });
            ui.add(egui::Image::new(&*logo).fit_to_exact_size(Vec2::splat(44.0)));
            ui.vertical(|ui| {
                ui.label(RichText::new("Papercrab").size(19.0).strong());
                ui.label(
                    RichText::new(t("Documents, captured cleanly."))
                        .size(10.5)
                        .color(MUTED),
                );
            });
        });
        ui.add_space(26.0);
        ui.label(RichText::new(t("WORKSPACE")).size(9.5).color(FAINT));
        ui.add_space(6.0);

        for (view, icon, label) in [
            (View::Scan, Icon::Scan, t("Scan")),
            (View::Pages, Icon::Pages, t("Pages")),
            (View::Profiles, Icon::Profiles, t("Profiles")),
            (View::Archive, Icon::Archive, t("Archive")),
            (View::Settings, Icon::Settings, t("Settings")),
        ] {
            nav_button(ui, icon, label, self.view == view, || self.view = view);
        }

        ui.add_space(18.0);
        let missing = self.tool_status.iter().filter(|tool| !tool.present).count();
        if missing > 0 {
            theme::soft_card().show(ui, |ui| {
                ui.set_width(190.0);
                ui.horizontal(|ui| {
                    icons::show(ui, Icon::Warning, 16.0, YELLOW);
                    ui.label(
                        RichText::new(tf!("{} system notice(s)", missing))
                            .size(11.0)
                            .color(YELLOW),
                    );
                });
                ui.label(
                    RichText::new(t("Details in Settings"))
                        .size(10.0)
                        .color(MUTED),
                );
            });
        }

        if let UpdateState::Available(release) = &self.update {
            ui.add_space(8.0);
            let label = tf!("Update {} available", release.version);
            let card = theme::soft_card().show(ui, |ui| {
                ui.set_width(190.0);
                ui.horizontal(|ui| {
                    icons::show(ui, Icon::Refresh, 16.0, MINT);
                    wrapped_label(ui, RichText::new(label).size(11.0).color(MINT));
                });
                ui.label(
                    RichText::new(t("Details in Settings"))
                        .size(10.0)
                        .color(MUTED),
                );
            });
            if card.response.interact(Sense::click()).clicked() {
                self.view = View::Settings;
            }
        }

        self.recent_ui(ui);

        ui.allocate_space(Vec2::new(1.0, (ui.available_height() - 146.0).max(12.0)));
        theme::soft_card().show(ui, |ui| {
            ui.set_width(190.0);
            ui.horizontal(|ui| {
                ui.add_space(2.0);
                ui.painter().circle_filled(
                    ui.cursor().min + Vec2::new(4.0, 8.0),
                    4.0,
                    if self.devices.is_empty() { FAINT } else { MINT },
                );
                ui.add_space(12.0);
                ui.label(RichText::new("SCANNER").size(9.5).color(MUTED));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icon_button(ui, Icon::Refresh, t("Reload devices")) {
                        self.reload_devices();
                    }
                });
            });
            let label = self
                .current_device()
                .map(|device| {
                    format!("{} {}", device.vendor, device.model)
                        .trim()
                        .to_string()
                })
                .filter(|label| !label.is_empty())
                .unwrap_or_else(|| t("Not connected").into());
            ui.label(RichText::new(label).size(12.5).strong());
            ui.label(
                RichText::new(
                    self.current_device()
                        .map(|device| device.backend.clone())
                        .unwrap_or_else(|| tf!("{} ready", crate::scanner::SYSTEM)),
                )
                .size(10.5)
                .color(MUTED),
            );
        });
    }

    /// The PDFs saved last: click opens one, the menu shows its folder.
    fn recent_ui(&mut self, ui: &mut egui::Ui) {
        // As many as fit above the scanner card.
        let room = ((ui.available_height() - 146.0 - 44.0) / 22.0)
            .floor()
            .max(0.0) as usize;
        let files: Vec<PathBuf> = self
            .config
            .recent_files
            .iter()
            .take(room)
            .cloned()
            .collect();
        if files.is_empty() {
            return;
        }
        ui.add_space(18.0);
        ui.label(RichText::new(t("RECENT")).size(9.5).color(FAINT));
        ui.add_space(2.0);
        let mut open = None;
        let mut forget = None;
        for file in &files {
            let name = file
                .file_name()
                .unwrap_or(file.as_os_str())
                .to_string_lossy();
            let entry = ui
                .add(
                    egui::Label::new(RichText::new(truncate(&name, 28)).size(11.5).color(MUTED))
                        .sense(Sense::click()),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(file.display().to_string());
            if entry.clicked() {
                open = Some(file.clone());
            }
            entry.context_menu(|ui| {
                if ui.button(t("Open")).clicked() {
                    open = Some(file.clone());
                    ui.close();
                }
                if ui.button(t("Show in folder")).clicked() {
                    open = file.parent().map(|dir| dir.to_path_buf());
                    ui.close();
                }
                if ui.button(t("Remove from this list")).clicked() {
                    forget = Some(file.clone());
                    ui.close();
                }
            });
        }
        if let Some(path) = open {
            if !path.exists() {
                self.error = Some(tf!("{} is no longer there.", path.display()));
                forget = Some(path);
            } else if let Err(error) = crate::open_in_system(&path) {
                self.error = Some(format!("{}: {error}", path.display()));
            }
        }
        if let Some(path) = forget {
            self.config.recent_files.retain(|f| *f != path);
            let _ = self.config.save();
        }
    }

    fn header_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(self.view.title()).size(25.0).strong());
                ui.label(RichText::new(self.view.subtitle()).size(12.0).color(MUTED));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.busy() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new(&self.status).size(11.5).color(MINT));
                    });
                } else {
                    status_pill(ui, MINT, MINT_DARK, &self.status);
                }
                if ui.add(theme::secondary(t("Reload"))).clicked() {
                    self.reload_devices();
                }
            });
        });
    }

    fn scan_view(&mut self, ui: &mut egui::Ui, height: f32) {
        ui.horizontal_top(|ui| {
            let left_width = 326.0;
            ui.allocate_ui_with_layout(
                Vec2::new(left_width, height),
                Layout::top_down(Align::Min),
                |ui| self.setup_card(ui, left_width, height),
            );
            ui.add_space(14.0);
            let right_width = ui.available_width().max(300.0);
            ui.allocate_ui_with_layout(
                Vec2::new(right_width, height),
                Layout::top_down(Align::Min),
                |ui| self.preview_card(ui, right_width, height),
            );
        });
    }

    fn setup_card(&mut self, ui: &mut egui::Ui, width: f32, height: f32) {
        theme::card().show(ui, |ui| {
            ui.set_width((width - 32.0).max(0.0));
            ui.set_min_height((height - 32.0).max(0.0));
            egui::ScrollArea::vertical()
                .id_salt("scan-setup")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    theme::section_title(
                        ui,
                        t("Set up scan"),
                        Some(t("Everything is read directly from the scanner.")),
                    );
                    ui.add_space(10.0);
                    ui.label(RichText::new(t("Device")).size(11.0).color(MUTED));
                    let selected = self.current_device().map(Device::label).unwrap_or_else(|| {
                        if self.loader.is_some() {
                            t("Searching for scanners…")
                        } else {
                            t("No scanner found")
                        }
                        .into()
                    });
                    let mut changed = false;
                    egui::ComboBox::from_id_salt("device-select")
                        .width(ui.available_width())
                        .selected_text(truncate(&selected, 38))
                        .show_ui(ui, |ui| {
                            for device in &self.devices {
                                if ui
                                    .selectable_value(
                                        &mut self.selected_device,
                                        Some(device.name.clone()),
                                        device.label(),
                                    )
                                    .changed()
                                {
                                    changed = true;
                                }
                            }
                        });
                    if changed {
                        self.pending_profile = self.current_device().and_then(|device| {
                            self.config
                                .profile_for_device(&device.vendor, &device.model)
                                .cloned()
                        });
                        self.refresh_options();
                    }

                    ui.add_space(14.0);
                    ui.label(RichText::new(t("Source")).size(11.0).color(MUTED));
                    let sources = self
                        .device_options
                        .as_ref()
                        .map(|options| options.source_values())
                        .unwrap_or_default();
                    if sources.is_empty() {
                        ui.label(
                            RichText::new(t("The device reports no source."))
                                .size(11.5)
                                .color(FAINT),
                        );
                    }
                    for value in sources {
                        let kind = classify_source_value(&value);
                        let selected = self.source_value.as_deref() == Some(value.as_str());
                        let label = format!("{}  ·  {}", value, kind.label());
                        if ui
                            .add(
                                egui::Button::new(RichText::new(label).size(11.5))
                                    .fill(if selected { ACCENT_DARK } else { INPUT })
                                    .stroke(if selected {
                                        Stroke::new(1.0, ACCENT)
                                    } else {
                                        Stroke::new(1.0, BORDER_SOFT)
                                    })
                                    .corner_radius(CornerRadius::same(8))
                                    .min_size(Vec2::new(ui.available_width(), 36.0)),
                            )
                            .clicked()
                        {
                            self.source_value = Some(value);
                            self.set_source_kind(kind);
                        }
                    }

                    ui.add_space(14.0);
                    ui.label(RichText::new(t("Color mode")).size(11.0).color(MUTED));
                    let modes = self
                        .device_options
                        .as_ref()
                        .map(|options| options.color_modes())
                        .unwrap_or_else(|| vec![ColorMode::Gray]);
                    ui.horizontal(|ui| {
                        for mode in modes {
                            if choice_button(ui, mode.label(), self.color_mode == mode, true) {
                                self.color_mode = mode;
                                self.mode_value = self
                                    .device_options
                                    .as_ref()
                                    .and_then(|options| options.mode_value_for(mode))
                                    .or_else(|| self.mode_value.clone());
                            }
                        }
                    });

                    ui.add_space(12.0);
                    let resolution_label =
                        ui.label(RichText::new(t("Resolution")).size(11.0).color(MUTED));
                    let resolutions = self
                        .device_options
                        .as_ref()
                        .map(|options| options.resolutions())
                        .unwrap_or_default();
                    if resolutions.is_empty() {
                        ui.add(egui::Slider::new(&mut self.resolution, 50..=1200).text("dpi"))
                            .labelled_by(resolution_label.id);
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            for resolution in resolutions.iter().take(8) {
                                if choice_button(
                                    ui,
                                    &format!("{resolution}"),
                                    self.resolution == *resolution,
                                    true,
                                ) {
                                    self.resolution = *resolution;
                                }
                            }
                        });
                        ui.label(RichText::new("dpi").size(10.0).color(FAINT));
                    }

                    ui.add_space(12.0);
                    ui.label(RichText::new("Duplex").size(11.0).color(MUTED));
                    let has_duplex = self
                        .device_options
                        .as_ref()
                        .map(|options| options.has_duplex_source())
                        .unwrap_or(false);
                    let has_simplex = self
                        .device_options
                        .as_ref()
                        .map(|options| options.source_value_for(SourceKind::AdfSimplex).is_some())
                        .unwrap_or(false);
                    ui.horizontal(|ui| {
                        if choice_button(ui, t("Off"), self.duplex == DuplexMode::Off, true) {
                            self.set_duplex(DuplexMode::Off);
                        }
                        if choice_button(
                            ui,
                            t("2 passes"),
                            self.duplex == DuplexMode::TwoPass,
                            has_simplex,
                        ) {
                            self.set_duplex(DuplexMode::TwoPass);
                        }
                        if choice_button(
                            ui,
                            t("Device"),
                            self.duplex == DuplexMode::Real,
                            has_duplex,
                        ) {
                            self.set_duplex(DuplexMode::Real);
                        }
                    });
                    if !has_duplex {
                        wrapped_label(
                            ui,
                            RichText::new(t(
                                "No duplex source detected – two passes are possible.",
                            ))
                            .size(10.5)
                            .color(MUTED),
                        );
                    }

                    ui.add_space(10.0);
                    if ui
                        .checkbox(
                            &mut self.remove_blank_pages,
                            t("Remove blank pages automatically"),
                        )
                        .changed()
                    {
                        self.sync_config();
                    }

                    ui.add_space(14.0);
                    if self.scanning {
                        // Seitenzahl im Einzug ist vorher unbekannt: laufender Balken plus Zähler.
                        ui.add(
                            egui::ProgressBar::new(0.0)
                                .animate(true)
                                .text(tf!("{} page(s) scanned", self.progress_pages))
                                .corner_radius(CornerRadius::same(3)),
                        );
                        ui.add_space(6.0);
                        if ui.add(theme::danger(t("Stop scan"))).clicked() {
                            self.cancel_scan();
                        }
                    } else {
                        let scan_text = if self.source_kind == SourceKind::Flatbed {
                            t("Scan page")
                        } else {
                            t("Scan stack")
                        };
                        if ui
                            .add_enabled(self.current_device().is_some(), theme::primary(scan_text))
                            .clicked()
                        {
                            self.start_scan(PendingScan::Fronts);
                        }
                        // One click from paper to PDF: scan, make the PDF, deliver it.
                        let (quick_text, quick_hint) = match self.quick_delivery() {
                            Some(Delivery::Paperless(_)) => (
                                t("Scan and send to Paperless"),
                                t("Scans, makes the PDF and sends it to Paperless, without further clicks."),
                            ),
                            Some(_) => (
                                t("Scan and save"),
                                t("Scans, makes the PDF and saves it in the target folder, without further clicks."),
                            ),
                            None => (
                                t("Scan and save"),
                                t("Set a Paperless or target folder in Settings to scan and save with one click."),
                            ),
                        };
                        // The one-click scan and the copier share a row under the scan button.
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(
                                    self.current_device().is_some() && self.quick_delivery().is_some(),
                                    theme::secondary(quick_text),
                                )
                                .on_hover_text(quick_hint)
                                .on_disabled_hover_text(quick_hint)
                                .clicked()
                            {
                                self.start_quick_scan();
                            }
                            if crate::outbox::CAN_PRINT {
                                let printer = self
                                    .config
                                    .printer
                                    .clone()
                                    .or_else(|| self.printers.1.clone());
                                let hint = match &printer {
                                    Some(printer) => tf!("Scans and prints on {}, like a copier.", printer),
                                    None => t("No printer found. Set one up in your system's printer settings.").to_string(),
                                };
                                if ui
                                    .add_enabled(
                                        self.current_device().is_some() && printer.is_some(),
                                        theme::secondary(t("Copy")),
                                    )
                                    .on_hover_text(&hint)
                                    .on_disabled_hover_text(&hint)
                                    .clicked()
                                {
                                    self.start_copy();
                                }
                                named(
                                    ui.add(
                                        egui::DragValue::new(&mut self.copies)
                                            .range(1..=99)
                                            .suffix(t(" ×")),
                                    ),
                                    egui::Role::SpinButton,
                                    t("Copies"),
                                )
                                .on_hover_text(t("Copies"));
                            }
                        });
                    }

                    if self.source_kind == SourceKind::Flatbed
                        && !self.scanning
                        && !self.pages.is_empty()
                        && ui.add(theme::secondary(t("+ Another page"))).clicked()
                    {
                        self.start_scan(PendingScan::MorePage);
                    }
                    if self.duplex == DuplexMode::TwoPass
                        && !self.pending_fronts.is_empty()
                        && !self.scanning
                    {
                        ui.add_space(6.0);
                        if ui.add(theme::secondary(t("Scan back sides"))).clicked() {
                            self.start_scan(PendingScan::Backs);
                        }
                        ui.label(
                            RichText::new(t("Flip the stack, then scan the back sides."))
                                .size(10.5)
                                .color(MINT),
                        );
                    }
                });
        });
    }

    fn preview_card(&mut self, ui: &mut egui::Ui, width: f32, height: f32) {
        theme::card().show(ui, |ui| {
            ui.set_width((width - 32.0).max(0.0));
            ui.set_min_height((height - 32.0).max(0.0));
            ui.horizontal(|ui| {
                ui.label(RichText::new(t("Preview")).size(15.0).strong());
                ui.label(
                    RichText::new(tf!("{} page(s)", self.pages.len()))
                        .size(11.0)
                        .color(MUTED),
                );
                if self.marked.len() > 1 {
                    ui.label(
                        RichText::new(tf!("{} selected", self.marked.len()))
                            .size(11.0)
                            .color(ACCENT),
                    );
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icon_button(ui, Icon::RotateRight, t("Rotate clockwise (R)")) {
                        self.rotate_selected(true);
                    }
                    if icon_button(
                        ui,
                        Icon::RotateLeft,
                        t("Rotate counter-clockwise (Shift+R)"),
                    ) {
                        self.rotate_selected(false);
                    }
                    if icon_button(ui, Icon::Trash, t("Delete page (Del)")) {
                        self.delete_selected();
                    }
                    ui.add_space(6.0);
                    if icon_button(ui, Icon::Redo, t("Redo (Ctrl+Y)")) {
                        self.redo();
                    }
                    if icon_button(ui, Icon::Undo, t("Undo (Ctrl+Z)")) {
                        self.undo();
                    }
                });
            });
            ui.add_space(8.0);

            let filmstrip_height = 132.0;
            // Brightness, contrast and straighten: one row, two where the card is narrow.
            let tools_height = if width < 560.0 { 62.0 } else { 34.0 };
            let image_height =
                (ui.available_height() - filmstrip_height - tools_height - 82.0).max(180.0);
            Frame::new()
                .fill(INPUT)
                .stroke(Stroke::new(1.0, BORDER_SOFT))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width((width - 54.0).max(0.0));
                    ui.set_height((image_height - 20.0).max(0.0));
                    if let Some(index) = self.selected_page {
                        if let Some(texture) = self.page_texture(ui.ctx(), index) {
                            let available = ui.available_size();
                            let aspect = texture.size()[0] as f32 / texture.size()[1].max(1) as f32;
                            let mut size = available;
                            if size.x / size.y > aspect {
                                size.x = size.y * aspect;
                            } else {
                                size.y = size.x / aspect;
                            }
                            // Another page, or cropping (its frame is in fractions of the whole
                            // page): back to the whole page.
                            let id = self.pages[index].id;
                            if self.zoom_page != Some(id) || self.crop.is_some() {
                                self.zoom = Default::default();
                                self.zoom_page = Some(id);
                            }
                            let texture = if self.zoom.zoom > 1.5 {
                                self.full_texture(ui.ctx(), index)
                            } else {
                                self.zoom_texture = None;
                                texture
                            };
                            let [left, top, right, bottom] = self.zoom.shown();
                            let shown = ui
                                .vertical_centered(|ui| {
                                    ui.add(
                                        egui::Image::new(&texture)
                                            .uv(egui::Rect::from_min_max(
                                                egui::pos2(left, top),
                                                egui::pos2(right, bottom),
                                            ))
                                            .fit_to_exact_size(size)
                                            .corner_radius(CornerRadius::same(4)),
                                    )
                                })
                                .inner
                                .rect;
                            if self.crop.is_some() {
                                self.crop_frame_ui(ui, index, shown);
                            } else {
                                self.zoom_ui(ui, shown);
                            }
                            let page = tf!("Page {} of {}", index + 1, self.pages.len());
                            ui.label(
                                RichText::new(if self.zoom.is_zoomed() {
                                    format!("{page} · {} %", (self.zoom.zoom * 100.0).round())
                                } else {
                                    page
                                })
                                .size(10.5)
                                .color(MUTED),
                            )
                            .on_hover_text(t("Scroll over the page to zoom in, drag to move it, double-click for the whole page."));
                            for issue in &self.pages[index].issues {
                                ui.horizontal(|ui| {
                                    icons::show(ui, Icon::Warning, 12.0, YELLOW);
                                    ui.label(RichText::new(issue.describe()).size(10.5).color(YELLOW));
                                });
                            }
                        }
                    } else {
                        empty_preview(ui);
                    }
                });

            if width < 560.0 {
                ui.horizontal(|ui| self.page_sliders_ui(ui));
                ui.horizontal(|ui| self.page_buttons_ui(ui));
            } else {
                ui.horizontal(|ui| {
                    self.page_sliders_ui(ui);
                    self.page_buttons_ui(ui);
                });
            }
            ui.add_space(10.0);
            self.filmstrip_ui(ui, filmstrip_height);
        });
    }

    /// The selected page at full size, for the zoomed-in preview (the usual texture is a small
    /// copy). Made once per page and look, and as large as the graphics card takes.
    fn full_texture(&mut self, ctx: &egui::Context, index: usize) -> egui::TextureHandle {
        let page = &self.pages[index];
        let key = (
            page.id,
            Arc::as_ptr(&page.image) as usize,
            page.brightness,
            page.contrast,
        );
        if let Some((id, image, brightness, contrast, texture)) = &self.zoom_texture {
            if (*id, *image, *brightness, *contrast) == key {
                return texture.clone();
            }
        }
        let limit = ctx.input(|i| i.max_texture_side).min(8192) as u32;
        let adjusted = crate::image_ops::adjust(&page.image, page.brightness, page.contrast);
        let fitted = if adjusted.width().max(adjusted.height()) > limit {
            adjusted.thumbnail(limit, limit)
        } else {
            adjusted
        };
        let rgba = fitted.to_rgba8();
        let color = egui::ColorImage::from_rgba_unmultiplied(
            [rgba.width() as usize, rgba.height() as usize],
            rgba.as_raw(),
        );
        let texture = ctx.load_texture("scan-page-full", color, egui::TextureOptions::LINEAR);
        self.zoom_texture = Some((key.0, key.1, key.2, key.3, texture.clone()));
        texture
    }

    /// Zooming the preview at `shown`: the wheel (or a pinch) zooms where the pointer is, a
    /// drag moves the page, a double click shows the whole page again.
    fn zoom_ui(&mut self, ui: &mut egui::Ui, shown: egui::Rect) {
        let response = ui.interact(shown, Id::unique("preview-zoom"), Sense::click_and_drag());
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, t("Page preview")));
        if response.double_clicked() {
            self.zoom = Default::default();
            return;
        }
        if let Some(pointer) = response.hover_pos() {
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            let factor = (scroll * 0.004).exp() * pinch;
            if factor != 1.0 {
                let at = [
                    ((pointer.x - shown.left()) / shown.width()).clamp(0.0, 1.0),
                    ((pointer.y - shown.top()) / shown.height()).clamp(0.0, 1.0),
                ];
                self.zoom = self.zoom.zoomed(factor, at);
            }
        }
        if self.zoom.is_zoomed() {
            let by = response.drag_delta();
            if by != Vec2::ZERO {
                self.zoom = self
                    .zoom
                    .dragged([by.x / shown.width(), by.y / shown.height()]);
            }
            response.on_hover_cursor(egui::CursorIcon::Grab);
        }
    }

    /// Splits the selected page into the items lying apart on it (receipts, cards), one page
    /// each, in its place.
    fn split_selected(&mut self) {
        let Some(index) = self.selected_page.filter(|&i| i < self.pages.len()) else {
            return;
        };
        let page = self.pages[index].clone();
        let items = crate::image_ops::items_on_glass(&page.image, page.dpi);
        if items.len() < 2 {
            self.status = t("Only one item found on this page.").into();
            return;
        }
        self.checkpoint();
        let parts: Vec<Page> = items
            .iter()
            .map(|&[x, y, w, h]| {
                let image = page.image.crop_imm(x, y, w, h);
                let id = self.next_page_id;
                self.next_page_id += 1;
                Page {
                    id,
                    ink: crate::scanner::blank::ink_fraction(&image),
                    image: Arc::new(image),
                    issues: Vec::new(),
                    texture: None,
                    ..page.clone()
                }
            })
            .collect();
        self.status = tf!("Split into {} pages.", parts.len());
        self.marked.clear();
        self.pages.splice(index..=index, parts);
    }

    /// While cropping: lets a frame be dragged over the page shown at `shown` and draws it.
    fn crop_frame_ui(&mut self, ui: &mut egui::Ui, index: usize, shown: egui::Rect) {
        let id = self.pages[index].id;
        let Some((page, frame)) = &mut self.crop else {
            return;
        };
        // Another page was selected: the frame was for the old one.
        if *page != id {
            self.crop = None;
            return;
        }
        let drag = ui
            .interact(shown, Id::unique("crop-frame"), Sense::drag())
            .on_hover_text(t("Drag a frame on the page"))
            .on_hover_cursor(egui::CursorIcon::Crosshair);
        let fraction = |pos: egui::Pos2| {
            [
                ((pos.x - shown.left()) / shown.width()).clamp(0.0, 1.0),
                ((pos.y - shown.top()) / shown.height()).clamp(0.0, 1.0),
            ]
        };
        if let Some(pos) = drag.interact_pointer_pos() {
            let [x, y] = fraction(pos);
            if drag.drag_started() {
                *frame = Some([x, y, x, y]);
            } else if let Some(frame) = frame {
                (frame[2], frame[3]) = (x, y);
            }
        }
        let painter = ui.painter_at(shown);
        let Some(f) = *frame else {
            // Nothing drawn yet: the whole page is dimmed a little, as a hint.
            painter.rect_filled(shown, 0, Color32::from_black_alpha(60));
            return;
        };
        let at = |x: f32, y: f32| {
            egui::pos2(
                shown.left() + x * shown.width(),
                shown.top() + y * shown.height(),
            )
        };
        let kept = egui::Rect::from_two_pos(at(f[0], f[1]), at(f[2], f[3]));
        // What will be cut off is dimmed: four bands around the frame.
        let dim = Color32::from_black_alpha(150);
        for band in [
            egui::Rect::from_min_max(shown.min, egui::pos2(shown.right(), kept.top())),
            egui::Rect::from_min_max(egui::pos2(shown.left(), kept.bottom()), shown.max),
            egui::Rect::from_min_max(egui::pos2(shown.left(), kept.top()), kept.left_bottom()),
            egui::Rect::from_min_max(kept.right_top(), egui::pos2(shown.right(), kept.bottom())),
        ] {
            painter.rect_filled(band, 0, dim);
        }
        painter.rect_stroke(kept, 0, Stroke::new(1.5, ACCENT), egui::StrokeKind::Inside);
    }

    /// Cuts the selected page down to the frame drawn in the preview.
    fn apply_crop(&mut self) {
        let Some((id, Some(frame))) = self.crop.take() else {
            return;
        };
        let Some(index) = self.pages.iter().position(|page| page.id == id) else {
            return;
        };
        let Some(cut) = crate::image_ops::crop_to(&self.pages[index].image, frame) else {
            self.status = t("The frame is too small.").into();
            return;
        };
        self.checkpoint();
        let page = &mut self.pages[index];
        page.image = Arc::new(cut);
        page.ink = crate::scanner::blank::ink_fraction(&page.image);
        page.texture = None;
        self.status = t("Page cropped.").into();
    }

    /// Brightness and contrast of the selected page.
    fn page_sliders_ui(&mut self, ui: &mut egui::Ui) {
        let Some(index) = self.selected_page.filter(|&i| i < self.pages.len()) else {
            return;
        };
        let (mut brightness, mut contrast) =
            (self.pages[index].brightness, self.pages[index].contrast);
        ui.spacing_mut().slider_width = 84.0;
        let small = |text: &str| RichText::new(text).size(10.5).color(MUTED);
        let label = ui.label(small(t("Brightness")));
        let b = ui
            .add(egui::Slider::new(&mut brightness, -100..=100).show_value(false))
            .labelled_by(label.id);
        let label = ui.label(small(t("Contrast")));
        let c = ui
            .add(egui::Slider::new(&mut contrast, -100..=100).show_value(false))
            .labelled_by(label.id);
        if b.changed() || c.changed() {
            // One undo step for a whole move of the slider.
            if !self.adjusting {
                self.checkpoint();
                self.adjusting = true;
            }
            let page = &mut self.pages[index];
            page.brightness = brightness;
            page.contrast = contrast;
            page.texture = None;
        }
        if !ui.input(|i| i.pointer.any_down()) {
            self.adjusting = false;
        }
    }

    /// Resetting or sharing the selected page's brightness and contrast, and straightening it.
    fn page_buttons_ui(&mut self, ui: &mut egui::Ui) {
        let Some(index) = self.selected_page.filter(|&i| i < self.pages.len()) else {
            return;
        };
        let (brightness, contrast) = (self.pages[index].brightness, self.pages[index].contrast);
        let small = |text: &str| RichText::new(text).size(10.5).color(MUTED);
        let adjusted = brightness != 0 || contrast != 0;
        if ui
            .add_enabled(adjusted, egui::Button::new(small(t("Reset"))))
            .clicked()
        {
            self.checkpoint();
            let page = &mut self.pages[index];
            (page.brightness, page.contrast, page.texture) = (0, 0, None);
        }
        if ui
            .add_enabled(
                self.pages.len() > 1,
                egui::Button::new(small(t("All pages"))),
            )
            .on_hover_text(t("Use this page's brightness and contrast for every page"))
            .clicked()
        {
            self.checkpoint();
            for page in &mut self.pages {
                (page.brightness, page.contrast, page.texture) = (brightness, contrast, None);
            }
        }
        if ui
            .add(egui::Button::new(small(t("Straighten"))))
            .on_hover_text(t("Turn a tilted page so its text lines run level"))
            .clicked()
        {
            self.straighten_selected();
        }
        if ui
            .add(egui::Button::new(small(t("Split"))))
            .on_hover_text(t("Several receipts or cards scanned at once become one page each. They have to lie at least a centimetre apart."))
            .clicked()
        {
            self.split_selected();
        }
        if ui
            .add_enabled(self.text_job.is_none(), egui::Button::new(small(t("Text"))))
            .on_hover_text(t("Read the text on this page, to look at or copy"))
            .clicked()
        {
            self.read_page_text();
        }
        match self.crop {
            None => {
                if ui
                    .add(egui::Button::new(small(t("Crop"))))
                    .on_hover_text(t("Draw a frame on the page in the preview, then apply it"))
                    .clicked()
                {
                    self.crop = Some((self.pages[index].id, None));
                }
            }
            Some((_, frame)) => {
                if ui
                    .add_enabled(
                        frame.is_some(),
                        egui::Button::new(RichText::new(t("Apply crop")).size(10.5).color(ACCENT)),
                    )
                    .on_disabled_hover_text(t("Draw a frame on the page in the preview first"))
                    .clicked()
                {
                    self.apply_crop();
                }
                if ui.add(egui::Button::new(small(t("Cancel")))).clicked() {
                    self.crop = None;
                }
            }
        }
    }

    fn filmstrip_ui(&mut self, ui: &mut egui::Ui, height: f32) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("PAGES")).size(9.5).color(FAINT));
            ui.label(RichText::new(t("Drag to reorder")).size(10.0).color(FAINT));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(
                        self.import_job.is_none() && !self.scanning,
                        egui::Button::new(RichText::new(t("+ Add files")).size(10.5)),
                    )
                    .on_hover_text(t(
                        "Add images or PDFs as pages. You can also drop them on the window.",
                    ))
                    .clicked()
                {
                    self.add_files_dialog();
                }
            });
        });
        if self.pages.is_empty() {
            ui.add_space(12.0);
            ui.label(
                RichText::new(t("Your thumbnails appear here."))
                    .size(11.5)
                    .color(FAINT),
            );
            return;
        }
        let mut move_to = None;
        let mut select = None;
        egui::ScrollArea::horizontal()
            .id_salt("filmstrip")
            .max_height(height)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for index in 0..self.pages.len() {
                        let Some(texture) = self.page_texture(ui.ctx(), index) else {
                            continue;
                        };
                        let selected = self.selected_page == Some(index);
                        let marked = self.marked.contains(&self.pages[index].id);
                        let id = Id::unique(("filmstrip", self.pages[index].id));
                        ui.dnd_drag_source(id, index, |ui| {
                            let frame = Frame::new()
                                .fill(if marked { ACCENT_DARK } else { CARD_HIGH })
                                .stroke(if selected {
                                    Stroke::new(2.0, ACCENT)
                                } else if marked {
                                    Stroke::new(1.0, ACCENT)
                                } else {
                                    Stroke::new(1.0, BORDER)
                                })
                                .corner_radius(CornerRadius::same(7))
                                .inner_margin(Margin::same(4));
                            let (_, dropped) = ui.dnd_drop_zone::<usize, _>(frame, |ui| {
                                ui.vertical(|ui| {
                                    ui.add(
                                        egui::Image::new(&texture)
                                            .fit_to_exact_size(Vec2::new(68.0, 88.0))
                                            .corner_radius(CornerRadius::same(3)),
                                    );
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(if self.is_blank(&self.pages[index]) {
                                                tf!("{} · blank", index + 1)
                                            } else {
                                                (index + 1).to_string()
                                            })
                                            .size(10.0)
                                            .color(if selected { ACCENT } else { MUTED }),
                                        );
                                        if !self.pages[index].issues.is_empty() {
                                            icons::show(ui, Icon::Warning, 11.0, YELLOW);
                                        }
                                    });
                                });
                            });
                            if let Some(from) = dropped {
                                move_to = Some((*from, index));
                            }
                            let label = self.page_name(index);
                            let tile = ui.interact(
                                ui.min_rect(),
                                Id::unique(("filmstrip-select", index)),
                                Sense::click(),
                            );
                            tile.widget_info(|| {
                                egui::WidgetInfo::selected(
                                    egui::Role::Button,
                                    true,
                                    selected || marked,
                                    &label,
                                )
                            });
                            if tile.clicked() {
                                select = Some((index, ui.input(|i| i.modifiers)));
                            }
                        });
                        ui.add_space(6.0);
                    }
                });
            });
        if let Some((index, modifiers)) = select {
            self.click_page(index, modifiers);
        }
        if let Some((from, to)) = move_to {
            self.move_page(from, to);
        }
    }

    fn pages_view(&mut self, ui: &mut egui::Ui, height: f32) {
        ui.horizontal_top(|ui| {
            let preview_width = 360.0;
            let grid_width = (ui.available_width() - preview_width - 14.0).max(320.0);
            // Its own top-down area, or the grid takes the whole row and pushes the preview out.
            ui.allocate_ui_with_layout(
                Vec2::new(grid_width, height),
                Layout::top_down(Align::Min),
                |ui| {
                    theme::card().show(ui, |ui| {
                        ui.set_width((grid_width - 32.0).max(0.0));
                        ui.set_height((height - 32.0).max(0.0));
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(t("All pages")).size(15.0).strong());
                            ui.label(
                                RichText::new(tf!("{} in the stack", self.pages.len()))
                                    .size(11.0)
                                    .color(MUTED),
                            );
                        });
                        ui.add_space(10.0);
                        if self.pages.is_empty() {
                            ui.add_space(40.0);
                            ui.vertical_centered(|ui| {
                                icons::show(ui, Icon::Pages, 42.0, FAINT);
                                ui.label(RichText::new(t("No pages yet")).size(15.0).strong());
                                ui.label(
                                    RichText::new(t("Start a scan in the “Scan” section."))
                                        .color(MUTED),
                                );
                                if ui.add(theme::primary(t("Go to scan"))).clicked() {
                                    self.view = View::Scan;
                                }
                            });
                        } else {
                            let mut move_to = None;
                            egui::ScrollArea::vertical()
                                .id_salt("page-grid")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    // Rows of as many tiles as fit: a wrapping layout only
                                    // notices a tile is too wide after placing it.
                                    let columns = ((ui.available_width() / 142.0) as usize).max(1);
                                    let indices: Vec<usize> = (0..self.pages.len()).collect();
                                    for row in indices.chunks(columns) {
                                        ui.horizontal_top(|ui| {
                                            for &index in row {
                                                let Some(texture) =
                                                    self.page_texture(ui.ctx(), index)
                                                else {
                                                    continue;
                                                };
                                                let selected = self.selected_page == Some(index);
                                                let marked =
                                                    self.marked.contains(&self.pages[index].id);
                                                let id = Id::unique(("grid", self.pages[index].id));
                                                ui.dnd_drag_source(id, index, |ui| {
                                                    let (_, dropped) = ui
                                                        .dnd_drop_zone::<usize, _>(
                                                            Frame::new()
                                                                .fill(if selected || marked {
                                                                    ACCENT_DARK
                                                                } else {
                                                                    INPUT
                                                                })
                                                                .stroke(if selected {
                                                                    Stroke::new(2.0, ACCENT)
                                                                } else if marked {
                                                                    Stroke::new(1.0, ACCENT)
                                                                } else {
                                                                    Stroke::new(1.0, BORDER_SOFT)
                                                                })
                                                                .corner_radius(CornerRadius::same(
                                                                    9,
                                                                ))
                                                                .inner_margin(Margin::same(7)),
                                                            |ui| {
                                                                ui.vertical(|ui| {
                                                                    ui.add(
                                                                        egui::Image::new(&texture)
                                                                            .fit_to_exact_size(
                                                                                Vec2::new(
                                                                                    112.0, 146.0,
                                                                                ),
                                                                            )
                                                                            .corner_radius(
                                                                                CornerRadius::same(
                                                                                    4,
                                                                                ),
                                                                            ),
                                                                    );
                                                                    ui.label(
                                                                        RichText::new(tf!(
                                                                            "Page {}",
                                                                            index + 1
                                                                        ))
                                                                        .size(11.0)
                                                                        .color(if selected {
                                                                            ACCENT
                                                                        } else {
                                                                            MUTED
                                                                        }),
                                                                    );
                                                                    if let Some(issue) = self.pages
                                                                        [index]
                                                                        .issues
                                                                        .first()
                                                                    {
                                                                        ui.label(
                                                                            RichText::new(
                                                                                issue.describe(),
                                                                            )
                                                                            .size(9.5)
                                                                            .color(YELLOW),
                                                                        );
                                                                    }
                                                                    if self.is_blank(
                                                                        &self.pages[index],
                                                                    ) {
                                                                        ui.label(
                                                                            RichText::new(t(
                                                                                "detected as blank",
                                                                            ))
                                                                            .size(9.5)
                                                                            .color(YELLOW),
                                                                        );
                                                                    }
                                                                });
                                                            },
                                                        );
                                                    if let Some(from) = dropped {
                                                        move_to = Some((*from, index));
                                                    }
                                                    let label = self.page_name(index);
                                                    let tile = ui.interact(
                                                        ui.min_rect(),
                                                        Id::unique(("grid-select", index)),
                                                        Sense::click(),
                                                    );
                                                    tile.widget_info(|| {
                                                        egui::WidgetInfo::selected(
                                                            egui::Role::Button,
                                                            true,
                                                            selected || marked,
                                                            &label,
                                                        )
                                                    });
                                                    if tile.clicked() {
                                                        let modifiers = ui.input(|i| i.modifiers);
                                                        self.click_page(index, modifiers);
                                                    }
                                                });
                                                ui.add_space(10.0);
                                            }
                                        });
                                        ui.add_space(10.0);
                                    }
                                });
                            if let Some((from, to)) = move_to {
                                self.move_page(from, to);
                            }
                        }
                    })
                },
            );
            ui.add_space(14.0);
            ui.allocate_ui_with_layout(
                Vec2::new(preview_width, height),
                Layout::top_down(Align::Min),
                |ui| self.preview_card(ui, preview_width, height),
            );
        });
    }

    fn profiles_view(&mut self, ui: &mut egui::Ui, height: f32) {
        ui.horizontal_top(|ui| {
            let list_width: f32 = 300.0;
            theme::card().show(ui, |ui| {
                ui.set_width((list_width - 32.0).max(0.0));
                ui.set_height((height - 32.0).max(0.0));
                ui.label(RichText::new(t("Saved profiles")).size(15.0).strong());
                ui.add_space(10.0);
                if self.config.profiles.is_empty() {
                    ui.label(RichText::new(t("No profiles saved yet.")).color(MUTED));
                }
                let profiles = self.config.profiles.clone();
                for profile in profiles {
                    let selected = self.profile_name == profile.name;
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(&profile.name).size(12.0).color(if selected {
                                    ACCENT
                                } else {
                                    TEXT
                                }),
                            )
                            .fill(if selected { ACCENT_DARK } else { INPUT })
                            .stroke(if selected {
                                Stroke::new(1.0, ACCENT)
                            } else {
                                Stroke::new(1.0, BORDER_SOFT)
                            })
                            .corner_radius(CornerRadius::same(9))
                            .min_size(Vec2::new(ui.available_width(), 54.0)),
                        )
                        .clicked()
                    {
                        self.apply_profile(&profile);
                    }
                    ui.add_space(6.0);
                }
                ui.add_space(8.0);
                if ui.add(theme::secondary(t("+ New profile"))).clicked() {
                    self.profile_name.clear();
                    self.make_default = false;
                    self.status = t("New profile prepared.").into();
                }
            });
            ui.add_space(14.0);
            let form_width = ui.available_width();
            theme::card().show(ui, |ui| {
                ui.set_width((form_width - 32.0).max(0.0));
                ui.set_height((height - 32.0).max(0.0));
                egui::ScrollArea::vertical()
                    .id_salt("profile-form")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        theme::section_title(
                            ui,
                            t("Edit profile"),
                            Some(t("The device is recognized by vendor and model.")),
                        );
                        ui.add_space(12.0);
                        let label = ui.label(t("Name"));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.profile_name)
                                .desired_width(f32::INFINITY)
                                .hint_text(t("e.g. Brother – Feeder – 300 dpi Grayscale")),
                        )
                        .labelled_by(label.id);
                        ui.add_space(14.0);
                        if let Some(device) = self.current_device() {
                            theme::soft_card().show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new(device.label()).strong());
                                ui.label(
                                    RichText::new(tf!("Recognized as {}", device.match_key()))
                                        .size(10.5)
                                        .color(MUTED),
                                );
                            });
                            ui.add_space(14.0);
                        }
                        egui::Grid::new("profile-summary")
                            .num_columns(2)
                            .spacing([16.0, 10.0])
                            .show(ui, |ui| {
                                summary_row(ui, t("Source"), self.source_kind.label());
                                summary_row(ui, t("Color mode"), self.color_mode.label());
                                summary_row(
                                    ui,
                                    t("Resolution"),
                                    &format!("{} dpi", self.resolution),
                                );
                                summary_row(ui, "Duplex", self.duplex.label());
                            });
                        ui.add_space(16.0);
                        ui.checkbox(&mut self.make_default, t("Use as default profile"));
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ui.add(theme::primary(t("Save profile"))).clicked() {
                                self.save_profile();
                            }
                            if !self.profile_name.trim().is_empty()
                                && self
                                    .config
                                    .profiles
                                    .iter()
                                    .any(|profile| profile.name == self.profile_name)
                                && ui.add(theme::danger(t("Delete"))).clicked()
                            {
                                self.delete_profile();
                            }
                        });
                        ui.add_space(16.0);
                        wrapped_label(
                            ui,
                            RichText::new(t(
                                "Tip: set source, color mode and resolution in the “Scan” section.",
                            ))
                            .size(11.0)
                            .color(MUTED),
                        );
                    });
            });
        });
    }

    fn settings_view(&mut self, ui: &mut egui::Ui, _height: f32) {
        egui::ScrollArea::vertical()
            .id_salt("settings")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    let left_width = (ui.available_width() * 0.54).clamp(320.0, 560.0);
                    // Cards in a horizontal row need their own top-down layout, or their content
                    // runs sideways and pushes the second card to zero width.
                    ui.allocate_ui_with_layout(Vec2::new(left_width, 0.0), Layout::top_down(Align::Min), |ui| theme::card().show(ui, |ui| {
                        ui.set_width((left_width - 32.0).max(0.0));
                        theme::section_title(ui, t("Language"), Some(t("Language of the app.")));
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            for (code, name) in crate::i18n::languages() {
                                if choice_button(ui, name, self.config.language == code, true) && self.config.language != code {
                                    self.config.language = code.into();
                                    crate::i18n::set_language(code);
                                    self.status = t("Language changed.").into();
                                    if let Err(error) = self.config.save() {
                                        self.error = Some(error.to_string());
                                    }
                                }
                            }
                        });
                        ui.add_space(20.0);
                        theme::section_title(ui, t("PDF & output"), Some(t("Save searchable PDFs or send them straight to Paperless.")));
                        ui.add_space(14.0);
                        ui.checkbox(&mut self.ocr_enabled, t("Enable OCR (searchable PDF)"));
                        ui.horizontal(|ui| {
                            let label = ui.label(t("Language"));
                            ui.add(egui::TextEdit::singleline(&mut self.ocr_language).desired_width(90.0).hint_text("deu"))
                                .labelled_by(label.id);
                        });
                        ui.label(RichText::new(t("Tesseract language code, e.g. eng or eng+deu.")).size(10.5).color(MUTED));
                        ui.add_enabled(self.ocr_enabled, egui::Checkbox::new(&mut self.config.rotate_pages, t("Turn pages the right way up")))
                            .on_hover_text(t("Pages scanned upside down or sideways are turned by the text on them. Needs OCR."));
                        ui.add_enabled(self.ocr_enabled, egui::Checkbox::new(&mut self.config.name_from_content, t("Name PDFs after their content")))
                            .on_hover_text(t("PDFs sent to Paperless or saved with one click are named after their date and first line, like 2026-03-12_Stadtwerke_Musterstadt.pdf. Needs OCR."));
                        ui.checkbox(&mut self.config.pdfa, t("Archival format (PDF/A)"))
                            .on_hover_text(t("PDF/A is made for long-term archives. With OCR, PDFs are PDF/A already; without it, this needs ocrmypdf too."));
                        ui.horizontal(|ui| {
                            ui.label(t("Quality"));
                            for (quality, label) in [
                                (pdf::Quality::Small, t("Small file")),
                                (pdf::Quality::Normal, t("Normal")),
                                (pdf::Quality::High, t("High")),
                            ] {
                                if choice_button(ui, label, self.config.pdf_quality == quality, true) {
                                    self.config.pdf_quality = quality;
                                }
                            }
                        });
                        if crate::outbox::CAN_PRINT {
                            ui.horizontal(|ui| {
                                ui.label(t("Printer"));
                                let (printers, default) = &self.printers;
                                let shown = match &self.config.printer {
                                    Some(printer) => printer.clone(),
                                    None => match default {
                                        Some(default) => tf!("System default ({})", default),
                                        None => t("System default").to_string(),
                                    },
                                };
                                egui::ComboBox::from_id_salt("printer")
                                    .selected_text(shown)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut self.config.printer, None, t("System default"));
                                        for printer in printers {
                                            ui.selectable_value(&mut self.config.printer, Some(printer.clone()), printer);
                                        }
                                    });
                            });
                        }
                        ui.add_space(10.0);
                        let label = ui.label(t("File name pattern"));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.filename_schema)
                                .desired_width(f32::INFINITY)
                                .hint_text("scan_%Y-%m-%d_%H%M%S.pdf"),
                        )
                        .labelled_by(label.id);
                        ui.add_space(12.0);
                        folder_row(ui, t("Target folder"), &mut self.target_dir, t("Choose target folder"));
                        folder_row(ui, t("Paperless consume"), &mut self.paperless_dir, t("Choose consume folder"));
                        ui.add_space(12.0);
                        ui.add_space(8.0);
                        theme::section_title(ui, t("Pages"), Some(t("What happens to pages after scanning and when the PDF is made.")));
                        ui.add_space(10.0);
                        ui.checkbox(&mut self.config.straighten, t("Straighten tilted pages"));
                        ui.checkbox(&mut self.config.trim_borders, t("Trim the dark border beside the sheet"));
                        ui.checkbox(&mut self.config.split_at_blank, t("Start a new PDF at each blank sheet"));
                        ui.label(RichText::new(t("Put a blank sheet between documents in the stack: each becomes its own PDF. In duplex both sides of the sheet have to be blank.")).size(10.5).color(MUTED));
                        ui.add_space(6.0);
                        ui.checkbox(&mut self.remove_blank_pages, t("Remove blank pages automatically"));
                        ui.horizontal(|ui| {
                            let label = ui.label(t("Blank up to"));
                            ui.add(
                                egui::Slider::new(&mut self.config.blank_threshold_percent, 0.005..=1.0)
                                    .logarithmic(true)
                                    .fixed_decimals(3)
                                    .suffix(" %"),
                            )
                            .labelled_by(label.id);
                        });
                        ui.label(RichText::new(t("Share of a page that may be dark and still count as blank. Raise it if blank pages with shadows or show-through are kept, lower it if pages with little text are dropped.")).size(10.5).color(MUTED));
                        ui.add_space(14.0);
                        if ui.add(theme::primary(t("Save settings"))).clicked() {
                            self.save_settings();
                        }
                    }));
                    ui.add_space(14.0);
                    // Leaves the scroll bar its room at the right edge.
                    let right_width = (ui.available_width() - 12.0).max(280.0);
                    ui.allocate_ui_with_layout(Vec2::new(right_width, 0.0), Layout::top_down(Align::Min), |ui| {
                    theme::card().show(ui, |ui| {
                        ui.set_width((right_width - 32.0).max(0.0));
                        theme::section_title(ui, "System", Some(t("External tools for scanning and PDF.")));
                        ui.add_space(12.0);
                        for tool in &self.tool_status {
                            ui.horizontal(|ui| {
                                let (color, text) = if tool.present {
                                    (MINT, t("ready"))
                                } else {
                                    (YELLOW, t("missing"))
                                };
                                ui.painter().circle_filled(ui.cursor().min + Vec2::new(4.0, 10.0), 4.0, color);
                                ui.add_space(14.0);
                                ui.label(RichText::new(tool.name).strong());
                                ui.label(RichText::new(text).size(11.0).color(color));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(RichText::new(tool.package).size(10.5).color(MUTED));
                                });
                            });
                            if !tool.present {
                                wrapped_label(ui, RichText::new(&tool.hint).size(10.5).color(YELLOW));
                            }
                            ui.add_space(8.0);
                        }
                        if cfg!(target_os = "linux") {
                            wrapped_label(
                                ui,
                                RichText::new(t("Wayland file dialogs need xdg-desktop-portal and a matching portal backend."))
                                    .size(10.5)
                                    .color(MUTED),
                            );
                        }
                        ui.add_space(8.0);
                        if ui
                            .checkbox(&mut self.config.network_scanners, t("Find network scanners without a driver"))
                            .changed()
                        {
                            self.network_changed();
                        }
                        wrapped_label(
                            ui,
                            RichText::new(if cfg!(target_os = "linux") {
                                t("AirScan/eSCL scanners, found on the network directly. Usually not needed here: SANE's airscan backend finds the same scanners.")
                            } else {
                                t("AirScan/eSCL scanners, found on the network directly. Most network scanners and multifunction printers speak it.")
                            })
                            .size(10.5)
                            .color(MUTED),
                        );
                        ui.add_space(8.0);
                        if ui
                            .checkbox(&mut self.config.notifications, t("Notify me when a scan or PDF is done"))
                            .on_hover_text(t("A desktop notification, only while Papercrab is in the background."))
                            .changed()
                        {
                            if let Err(error) = self.config.save() {
                                self.error = Some(error.to_string());
                            }
                        }
                        if ui
                            .checkbox(&mut self.config.scan_button, t("Start a scan with the button on the scanner"))
                            .changed()
                        {
                            if let Err(error) = self.config.save() {
                                self.error = Some(error.to_string());
                            }
                        }
                        wrapped_label(
                            ui,
                            RichText::new(if self.device_options.is_some() && !self.scanner_has_buttons() {
                                t("The selected scanner doesn't report its buttons, so this has no effect with it.")
                            } else {
                                t("For scanners whose SANE driver reports their buttons. The scanner is asked every second or two while the app is open.")
                            })
                            .size(10.5)
                            .color(MUTED),
                        );
                        ui.add_space(8.0);
                        let address_label = ui.label(RichText::new(t("Add a network scanner by its address")).size(11.5));
                        let mut changed = false;
                        ui.horizontal(|ui| {
                            let field = ui
                                .add(
                                    egui::TextEdit::singleline(&mut self.new_address)
                                        .desired_width((ui.available_width() - 70.0).max(80.0))
                                        .hint_text("192.168.1.20"),
                                )
                                .labelled_by(address_label.id);
                            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            if ui.button(t("Add")).clicked() || enter {
                                match crate::scanner::escl::normalize_address(&self.new_address) {
                                    Some(address) => {
                                        if !self.config.network_addresses.contains(&address) {
                                            self.config.network_addresses.push(address);
                                            changed = true;
                                        }
                                        self.new_address.clear();
                                    }
                                    None => self.error = Some(t("That is not a scanner address. Enter its IP address or host name, like 192.168.1.20.").into()),
                                }
                            }
                        });
                        let mut remove = None;
                        for (index, address) in self.config.network_addresses.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(address).size(10.5).color(MUTED));
                                if ui.small_button("×").on_hover_text(t("Remove")).clicked() {
                                    remove = Some(index);
                                }
                            });
                        }
                        if let Some(index) = remove {
                            self.config.network_addresses.remove(index);
                            changed = true;
                        }
                        if changed {
                            self.network_changed();
                        }
                        wrapped_label(
                            ui,
                            RichText::new(t("For AirScan/eSCL scanners that aren't found on their own, such as one in another part of the network."))
                                .size(10.5)
                                .color(MUTED),
                        );
                    });
                    ui.add_space(14.0);
                    theme::card().show(ui, |ui| {
                        ui.set_width((right_width - 32.0).max(0.0));
                        self.updates_ui(ui);
                    });
                    ui.add_space(14.0);
                    theme::card().show(ui, |ui| {
                        ui.set_width((right_width - 32.0).max(0.0));
                        theme::section_title(ui, t("Keyboard shortcuts"), None);
                        ui.add_space(8.0);
                        let ctrl = if cfg!(target_os = "macos") { "Cmd" } else { t("Ctrl") };
                        let shift = t("Shift");
                        egui::Grid::new("shortcuts").num_columns(2).spacing([18.0, 5.0]).show(ui, |ui| {
                        for (keys, action) in [
                            (format!("{ctrl}+Enter"), t("Scan")),
                            (format!("{ctrl}+{shift}+Enter"), t("Scan and save")),
                            ("Esc".to_string(), t("Stop scan")),
                            (format!("{ctrl}+S"), t("Save as PDF")),
                            (t("Left / Right").to_string(), t("Previous / next page")),
                            (format!("{ctrl}+{} / {shift}+{}", t("click"), t("click")), t("Pick several pages")),
                            (format!("{ctrl}+A"), t("Pick all pages")),
                            (format!("R / {shift}+R"), t("Rotate page")),
                            (t("Del").to_string(), t("Delete page")),
                            (format!("{ctrl}+Z / {ctrl}+Y"), t("Undo / redo")),
                            (format!("{ctrl}+1 … 5"), t("Switch section")),
                            ("F5".to_string(), t("Reload scanners")),
                        ] {
                            summary_row(ui, action, &keys);
                        }
                        });
                    });
                    });
                });
                ui.add_space(14.0);
                theme::card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    theme::section_title(
                        ui,
                        t("Advanced original options"),
                        Some(t("All extra options straight from the scanner – also for unknown devices.")),
                    );
                    ui.add_space(12.0);
                    self.advanced_options_ui(ui);
                });
            });
    }

    fn updates_ui(&mut self, ui: &mut egui::Ui) {
        theme::section_title(
            ui,
            t("Updates"),
            Some(&tf!("Version {}", update::current_version())),
        );
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            for (channel, label) in [
                (Channel::Stable, t("Stable")),
                (Channel::Nightly, "Nightly"),
            ] {
                if choice_button(ui, label, self.config.update_channel == channel, true) {
                    self.set_update_channel(channel);
                }
            }
        });
        wrapped_label(
            ui,
            RichText::new(match self.config.update_channel {
                Channel::Stable => t("Tested releases."),
                Channel::Nightly => {
                    t("A build of the newest changes, every night there are some. Can have bugs.")
                }
            })
            .size(10.5)
            .color(MUTED),
        );
        ui.add_space(8.0);
        if ui
            .checkbox(
                &mut self.config.check_updates,
                t("Check for updates at start"),
            )
            .changed()
        {
            if let Err(error) = self.config.save() {
                self.error = Some(error.to_string());
            }
        }
        ui.add_space(10.0);

        match self.update.clone() {
            UpdateState::Idle => {}
            UpdateState::Checking => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(t("Looking for updates…"));
                });
            }
            UpdateState::UpToDate => {
                ui.label(RichText::new(t("Papercrab is up to date.")).color(MINT));
            }
            UpdateState::Available(release) => {
                ui.label(
                    RichText::new(tf!("Version {} is available.", release.version))
                        .strong()
                        .color(MINT),
                );
                ui.add_space(6.0);
                if self.install_dir.is_some() {
                    if ui
                        .add(theme::primary(&tf!("Update to {}", release.version)))
                        .clicked()
                    {
                        self.install_update(release);
                    }
                } else {
                    wrapped_label(
                        ui,
                        RichText::new(t(
                            "This copy wasn't put in place by the installer, so it can't update itself. Get the new version here:",
                        ))
                        .size(10.5)
                        .color(MUTED),
                    );
                    ui.hyperlink(update::RELEASES_PAGE);
                }
            }
            UpdateState::Installing(version) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tf!("Installing {}…", version));
                });
            }
            UpdateState::Installed(version) => {
                ui.label(
                    RichText::new(tf!("Version {} is installed.", version))
                        .strong()
                        .color(MINT),
                );
                ui.add_space(6.0);
                if let Some(dir) = self.install_dir.clone() {
                    let restart = ui.add_enabled(
                        !self.scanning && self.pdf_job.is_none(),
                        theme::primary(t("Restart now")),
                    );
                    if restart.clicked() {
                        match update::restart(&dir) {
                            Ok(()) => {
                                // The pages are kept and offered again after the restart.
                                self.closing = true;
                                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close)
                            }
                            Err(error) => self.error = Some(error),
                        }
                    }
                    if !self.pages.is_empty() {
                        wrapped_label(
                            ui,
                            RichText::new(t("Scanned pages not saved as PDF are offered again after the restart."))
                                .size(10.5)
                                .color(YELLOW),
                        );
                    }
                }
            }
            UpdateState::Failed(error) => {
                wrapped_label(ui, RichText::new(error).size(10.5).color(CORAL));
            }
        }
        let idle = self.update_job.is_none() && !matches!(self.update, UpdateState::Installed(_));
        ui.add_space(8.0);
        if ui
            .add_enabled(idle, theme::secondary(t("Check now")))
            .clicked()
        {
            self.check_for_update();
        }
    }

    fn advanced_options_ui(&mut self, ui: &mut egui::Ui) {
        let Some(options) = self.device_options.clone() else {
            ui.label(RichText::new(t("No scanner options loaded.")).color(MUTED));
            return;
        };
        let core = [
            self.source_option_name().unwrap_or_default().to_lowercase(),
            self.mode_option_name().unwrap_or_default().to_lowercase(),
            self.resolution_option_name()
                .unwrap_or_default()
                .to_lowercase(),
        ];
        let mut shown = 0;
        for option in &options.options {
            if core
                .iter()
                .any(|name| !name.is_empty() && name == &option.name.to_lowercase())
            {
                continue;
            }
            shown += 1;
            ui.push_id(&option.name, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(if option.description.is_empty() {
                            &option.name
                        } else {
                            &option.description
                        })
                        .size(11.5)
                        .strong(),
                    );
                    ui.label(
                        RichText::new(format!("--{}", option.name))
                            .size(10.0)
                            .color(FAINT),
                    );
                });
                match &option.value {
                    OptionValue::Choice { values, current } => {
                        let mut value = self
                            .override_value(&option.name)
                            .or_else(|| current.clone())
                            .unwrap_or_default();
                        let combo = egui::ComboBox::from_id_salt(&option.name)
                            .selected_text(if value.is_empty() {
                                t("Default")
                            } else {
                                &value
                            })
                            .width(ui.available_width().min(360.0));
                        combo.show_ui(ui, |ui| {
                            for choice in values {
                                ui.selectable_value(&mut value, choice.clone(), choice);
                            }
                        });
                        if value != current.clone().unwrap_or_default() {
                            self.set_override(&option.name, value);
                        }
                    }
                    OptionValue::Boolean { current, on, off } => {
                        let mut enabled = self
                            .override_value(&option.name)
                            .map(|value| value.eq_ignore_ascii_case(on))
                            .unwrap_or(*current);
                        if named(
                            ui.checkbox(&mut enabled, ""),
                            egui::Role::CheckBox,
                            &option.name,
                        )
                        .changed()
                        {
                            self.set_override(
                                &option.name,
                                if enabled { on.clone() } else { off.clone() },
                            );
                        }
                    }
                    OptionValue::Range {
                        min,
                        max,
                        step,
                        current,
                        integer,
                        ..
                    } => {
                        let mut value = self
                            .override_value(&option.name)
                            .and_then(|value| value.parse::<f64>().ok())
                            .or(*current)
                            .unwrap_or(*min);
                        let value_text = if *integer {
                            format!("{value:.0}")
                        } else {
                            format!("{value:.2}")
                        };
                        let slider = egui::Slider::new(&mut value, *min..=*max)
                            .step_by(step.unwrap_or(if *integer { 1.0 } else { 0.1 }))
                            .text(value_text);
                        if named(ui.add(slider), egui::Role::Slider, &option.name).changed() {
                            self.set_override(&option.name, format_value(value, *integer));
                        }
                    }
                    OptionValue::Text { current } => {
                        let mut value = self
                            .override_value(&option.name)
                            .or_else(|| current.clone())
                            .unwrap_or_default();
                        if named(
                            ui.add(egui::TextEdit::singleline(&mut value).desired_width(360.0)),
                            egui::Role::TextInput,
                            &option.name,
                        )
                        .changed()
                        {
                            self.set_override(&option.name, value);
                        }
                    }
                    OptionValue::Inactive => {
                        ui.label(
                            RichText::new(t("Currently inactive on the scanner."))
                                .size(10.5)
                                .color(FAINT),
                        );
                    }
                }
            });
            ui.add_space(10.0);
        }
        if shown == 0 {
            ui.label(RichText::new(t("No extra options available.")).color(MUTED));
        }
        ui.collapsing(t("Raw options from the scanner"), |ui| {
            egui::ScrollArea::vertical()
                .max_height(220.0)
                .show(ui, |ui| {
                    named(
                        ui.add(
                            egui::TextEdit::multiline(&mut options.raw.clone())
                                .font(egui::TextStyle::Monospace),
                        ),
                        egui::Role::TextInput,
                        t("Raw options from the scanner"),
                    );
                });
        });
    }

    fn footer_ui(&mut self, ui: &mut egui::Ui) {
        Frame::new()
            .fill(CARD)
            .stroke(Stroke::new(1.0, BORDER_SOFT))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(tf!("{} page(s)", self.pages.len()))
                            .size(13.0)
                            .strong(),
                    );
                    let blanks = self.pages.iter().filter(|page| self.is_blank(page)).count();
                    if blanks > 0 {
                        ui.label(
                            RichText::new(tf!("{} detected as blank", blanks))
                                .size(11.0)
                                .color(YELLOW),
                        );
                    }
                    if self.ocr_enabled {
                        status_pill(ui, MINT, MINT_DARK, t("OCR on"));
                    }
                    if !self.doc_password.is_empty() {
                        status_pill(ui, YELLOW, CARD_HIGH, t("Password"));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_enabled(
                                !self.pages.is_empty()
                                    && self.paperless_dir.is_some()
                                    && self.pdf_job.is_none(),
                                theme::primary(t("Send to Paperless")),
                            )
                            .clicked()
                        {
                            self.send_to_paperless();
                        }
                        if ui
                            .add_enabled(
                                !self.pages.is_empty() && self.pdf_job.is_none(),
                                theme::secondary(t("Save as PDF")),
                            )
                            .clicked()
                        {
                            self.save_pdf_dialog();
                        }
                        let ready = !self.pages.is_empty() && self.pdf_job.is_none();
                        ui.add_enabled_ui(ready, |ui| {
                            ui.menu_button(t("More…"), |ui| {
                                if crate::outbox::CAN_PRINT
                                    && ui
                                        .button(tf!("Print ({} copies)", self.copies))
                                        .on_hover_text(t("Prints the pages; the printer and the number of copies are set in Settings and on the scan page."))
                                        .clicked()
                                {
                                    self.print_pages();
                                    ui.close();
                                }
                                if ui
                                    .button(t("Send by email"))
                                    .on_hover_text(if cfg!(windows) {
                                        t("Makes the PDF and shows it in its folder, to drag into a message.")
                                    } else {
                                        t("Makes the PDF and opens a new message in your mail program with it attached.")
                                    })
                                    .clicked()
                                {
                                    self.email_pages();
                                    ui.close();
                                }
                                if ui
                                    .button(t("Save as images"))
                                    .on_hover_text(t("One PNG, JPEG or TIFF file per page"))
                                    .clicked()
                                {
                                    self.save_images_dialog();
                                    ui.close();
                                }
                            });
                        });
                        if ui
                            .add(theme::secondary(t("Details…")))
                            .on_hover_text(t("Title, keywords, author and password of the PDF"))
                            .clicked()
                        {
                            self.details_open = true;
                        }
                    });
                });
            });
    }
}

fn paint_background(ui: &mut egui::Ui) {
    let rect = ui.max_rect();
    let painter = ui.painter();
    painter.rect_filled(rect, 0, BG);
    painter.circle_filled(
        rect.right_top() + Vec2::new(40.0, 30.0),
        260.0,
        Color32::from_rgba_unmultiplied(76, 92, 170, 20),
    );
    painter.circle_filled(
        rect.left_bottom() + Vec2::new(160.0, 80.0),
        220.0,
        Color32::from_rgba_unmultiplied(46, 132, 120, 12),
    );
}

fn nav_button(ui: &mut egui::Ui, icon: Icon, label: &str, selected: bool, mut click: impl FnMut()) {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(196.0, 40.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let fill = if selected {
        ACCENT_DARK
    } else if response.hovered() {
        CARD
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if selected {
        Stroke::new(1.0, Color32::from_rgb(67, 81, 132))
    } else {
        Stroke::NONE
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(9),
        fill,
        stroke,
        egui::StrokeKind::Inside,
    );
    let icon_rect =
        egui::Rect::from_min_size(rect.left_top() + Vec2::new(12.0, 11.0), Vec2::splat(18.0));
    let mut icon_ui = ui.new_child(egui::UiBuilder::new().max_rect(icon_rect));
    icons::show(
        &mut icon_ui,
        icon,
        18.0,
        if selected { ACCENT } else { MUTED },
    );
    ui.painter().text(
        rect.left_center() + Vec2::new(42.0, 0.0),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(12.5),
        if selected { TEXT } else { MUTED },
    );
    if response.clicked() {
        click();
    }
}

/// Names a control for screen readers where no visible label is tied to it.
fn named(response: egui::Response, kind: egui::Role, label: &str) -> egui::Response {
    let enabled = response.enabled();
    response.widget_info(|| egui::WidgetInfo::labeled(kind, enabled, label));
    response
}

/// Kleiner Knopf mit gezeichnetem Icon (die Schrift hat keine Pfeil-/Papierkorb-Zeichen).
fn icon_button(ui: &mut egui::Ui, icon: Icon, hint: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    let response = response
        .on_hover_text(hint)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(7), CARD_HIGH);
    }
    let mut icon_ui = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(5.0)));
    icons::show(
        &mut icon_ui,
        icon,
        18.0,
        if response.hovered() { TEXT } else { MUTED },
    );
    response.clicked()
}

fn choice_button(ui: &mut egui::Ui, label: &str, selected: bool, enabled: bool) -> bool {
    let response = ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(label).size(11.0).color(if selected {
            TEXT
        } else {
            MUTED
        }))
        .fill(if selected { ACCENT_DARK } else { INPUT })
        .stroke(if selected {
            Stroke::new(1.0, ACCENT)
        } else {
            Stroke::new(1.0, BORDER_SOFT)
        })
        .corner_radius(CornerRadius::same(7))
        .min_size(Vec2::new(34.0, 30.0)),
    );
    response.clicked()
}

fn status_pill(ui: &mut egui::Ui, color: Color32, background: Color32, text: &str) {
    let text = truncate(text, 42);
    let response = ui.add(
        egui::Button::new(RichText::new(text).size(10.5).color(color))
            .fill(background)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(255))
            .min_size(Vec2::new(28.0, 26.0)),
    );
    let _ = response;
}

fn wrapped_label(ui: &mut egui::Ui, text: RichText) {
    ui.add(egui::Label::new(text).wrap());
}

/// The payment details found on a page: each to copy, and the GiroCode for a banking app.
fn payment_ui(
    ui: &mut egui::Ui,
    payment: &crate::payment::Payment,
    code: &mut Option<egui::TextureHandle>,
) {
    ui.label(RichText::new(t("Payment details")).size(14.0).strong());
    wrapped_label(
        ui,
        RichText::new(t(
            "Read from the scan: check them against the paper before you pay.",
        ))
        .size(10.5)
        .color(YELLOW),
    );
    ui.add_space(6.0);
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            egui::Grid::new("payment")
                .num_columns(3)
                .spacing([10.0, 4.0])
                .show(ui, |ui| {
                    let amount = payment
                        .amount
                        .as_ref()
                        .map(|a| format!("{} €", a.replace('.', ",")));
                    for (label, value) in [
                        (t("Payee"), payment.payee.clone()),
                        ("IBAN", payment.iban.clone()),
                        ("BIC", payment.bic.clone()),
                        (t("Amount"), amount),
                        (t("Reference"), payment.reference.clone()),
                        (t("Due"), payment.due.clone()),
                    ] {
                        let Some(value) = value else {
                            continue;
                        };
                        ui.label(RichText::new(label).size(11.0).color(MUTED));
                        ui.label(RichText::new(&value).size(11.5));
                        if ui
                            .small_button(t("Copy"))
                            .on_hover_text(tf!("Copy {}", label))
                            .clicked()
                        {
                            ui.ctx().copy_text(value);
                        }
                        ui.end_row();
                    }
                });
        });
        let Some(payload) = crate::payment::epc_payload(payment) else {
            return;
        };
        let texture = code.get_or_insert_with(|| {
            let (side, dark) = crate::payment::qr_pixels(&payload, 4).unwrap_or((1, vec![false]));
            let pixels = dark
                .iter()
                .map(|&d| if d { Color32::BLACK } else { Color32::WHITE })
                .collect();
            ui.ctx().load_texture(
                "girocode",
                egui::ColorImage::new([side, side], pixels),
                egui::TextureOptions::NEAREST,
            )
        });
        ui.vertical(|ui| {
            named(
                ui.add(egui::Image::new(&*texture).fit_to_exact_size(Vec2::splat(150.0))),
                egui::Role::Image,
                t("GiroCode for your banking app"),
            );
            ui.label(
                RichText::new(t("GiroCode: scan it with your banking app"))
                    .size(10.0)
                    .color(MUTED),
            );
        });
    });
}

/// Something to know that is no error; true when it was dismissed.
fn notice_banner(ui: &mut egui::Ui, message: &str) -> bool {
    let mut dismissed = false;
    Frame::new()
        .fill(ACCENT_DARK)
        .stroke(Stroke::new(1.0, ACCENT))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    dismissed = ui.small_button("×").on_hover_text(t("Dismiss")).clicked();
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        wrapped_label(ui, RichText::new(message).size(11.5));
                    });
                });
            });
        });
    dismissed
}

fn error_banner(ui: &mut egui::Ui, message: &str) {
    Frame::new()
        .fill(CORAL_DARK)
        .stroke(Stroke::new(1.0, Color32::from_rgb(104, 51, 48)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                icons::show(ui, Icon::Warning, 17.0, CORAL);
                wrapped_label(
                    ui,
                    RichText::new(message)
                        .size(11.5)
                        .color(Color32::from_rgb(255, 210, 205)),
                );
            });
        });
}

fn empty_preview(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
    let painter = ui.painter_at(rect);
    let center = rect.center() - Vec2::new(0.0, 22.0);
    let paper = egui::Rect::from_center_size(center, Vec2::new(126.0, 166.0));
    painter.rect_filled(
        paper.translate(Vec2::new(10.0, -8.0)),
        8,
        Color32::from_rgb(43, 51, 68),
    );
    painter.rect_filled(
        paper.translate(Vec2::new(5.0, -4.0)),
        8,
        Color32::from_rgb(61, 70, 89),
    );
    painter.rect_filled(paper, 8, Color32::from_rgb(237, 240, 245));
    for (index, width) in [82.0, 96.0, 72.0, 88.0, 52.0].into_iter().enumerate() {
        let y = center.y - 48.0 + index as f32 * 18.0;
        painter.line_segment(
            [
                Pos2::new(center.x - 43.0, y),
                Pos2::new(center.x - 43.0 + width, y),
            ],
            Stroke::new(3.0, Color32::from_rgb(173, 182, 198)),
        );
    }
    painter.text(
        rect.center() + Vec2::new(0.0, 88.0),
        egui::Align2::CENTER_CENTER,
        t("No pages yet"),
        egui::FontId::proportional(15.0),
        TEXT,
    );
    painter.text(
        rect.center() + Vec2::new(0.0, 112.0),
        egui::Align2::CENTER_CENTER,
        t("Scan a stack – your pages appear here."),
        egui::FontId::proportional(11.0),
        MUTED,
    );
}

fn folder_row(ui: &mut egui::Ui, label: &str, path: &mut Option<PathBuf>, title: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(11.5));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add(theme::secondary("…")).clicked() {
                if let Some(selected) = rfd::FileDialog::new().set_title(title).pick_folder() {
                    *path = Some(selected);
                }
            }
            let text = path
                .as_ref()
                .map(|path| truncate(&path.display().to_string(), 42))
                .unwrap_or_else(|| t("Not set").into());
            ui.label(RichText::new(text).size(10.5).color(if path.is_some() {
                MUTED
            } else {
                FAINT
            }));
        });
    });
}

fn summary_row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.label(RichText::new(label).size(11.0).color(MUTED));
    ui.label(RichText::new(value).size(11.5));
    ui.end_row();
}

fn prefer_color(modes: Vec<ColorMode>) -> ColorMode {
    if modes.contains(&ColorMode::Gray) {
        ColorMode::Gray
    } else if modes.contains(&ColorMode::Color) {
        ColorMode::Color
    } else if modes.contains(&ColorMode::Lineart) {
        ColorMode::Lineart
    } else {
        ColorMode::Gray
    }
}

fn first_mode(options: &DeviceOptions) -> Option<String> {
    options
        .mode_option()
        .and_then(|option| match &option.value {
            OptionValue::Choice { values, .. } => values.first().cloned(),
            _ => None,
        })
}

fn nearest_res(list: Vec<u32>, target: u32) -> Option<u32> {
    list.into_iter()
        .min_by_key(|resolution| (*resolution as i64 - target as i64).abs())
}

fn source_kind_from_label(label: &str) -> Option<SourceKind> {
    match label.to_lowercase().as_str() {
        "flachbett" => Some(SourceKind::Flatbed),
        "einzug einseitig" => Some(SourceKind::AdfSimplex),
        "einzug duplex" => Some(SourceKind::AdfDuplex),
        _ => None,
    }
}

fn color_mode_from_label(label: &str) -> Option<ColorMode> {
    match label.to_lowercase().as_str() {
        "farbe" => Some(ColorMode::Color),
        "graustufen" => Some(ColorMode::Gray),
        "s/w" => Some(ColorMode::Lineart),
        _ => None,
    }
}

fn format_value(value: f64, integer: bool) -> String {
    if integer {
        format!("{value:.0}")
    } else {
        format!("{value}")
    }
}

fn truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let mut out = text
            .chars()
            .take(max_chars.saturating_sub(1))
            .collect::<String>();
        out.push('…');
        out
    }
}

use eframe::egui::Pos2;

/// Anzeige-Textur, verkleinert: volle Scanauflösung (1200 dpi ≈ 10000 px) sprengt die
/// maximale GPU-Texturgröße und kostet pro Seite Dutzende MB Grafikspeicher.
const PREVIEW_MAX_SIDE: u32 = 1600;

fn dynimage_to_colorimage(image: &image::DynamicImage) -> egui::ColorImage {
    let rgba = if image.width().max(image.height()) > PREVIEW_MAX_SIDE {
        image
            .thumbnail(PREVIEW_MAX_SIDE, PREVIEW_MAX_SIDE)
            .to_rgba8()
    } else {
        image.to_rgba8()
    };
    let size = [rgba.width() as usize, rgba.height() as usize];
    let pixels = rgba
        .pixels()
        .map(|pixel| {
            egui::Color32::from_rgba_unmultiplied(pixel.0[0], pixel.0[1], pixel.0[2], pixel.0[3])
        })
        .collect();
    egui::ColorImage::new(size, pixels)
}

#[cfg(test)]
mod accessibility {
    use super::*;
    use egui::accesskit::{Action, Role};

    /// Runs the whole app without a window, in each section with pages in the stack, and
    /// lists every control a screen reader would find without a name.
    fn unnamed_controls() -> Vec<String> {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        // A screenshot path keeps the app off the network and the session on disk.
        let mut app = ScanApp::new(&cc, Some(PathBuf::from("/nonexistent/papercrab-test.png")));
        let page = |gray: u8| ScannedPage {
            image: image::DynamicImage::ImageLuma8(image::GrayImage::from_pixel(
                60,
                80,
                image::Luma([gray]),
            )),
            ink: 0.1,
            dpi: 100,
            issues: vec![crate::quality::Issue::Blurry],
        };
        app.on_scan_finished(PendingScan::None, vec![page(30), page(250)]);
        app.archive
            .add("/scans/invoice.pdf".into(), 0, "Invoice 2026");
        let mut frame = eframe::Frame::_new_kittest();
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 900.0),
            )),
            ..Default::default()
        };
        let mut unnamed = Vec::new();
        for view in [
            View::Scan,
            View::Pages,
            View::Profiles,
            View::Archive,
            View::Settings,
        ] {
            app.view = view;
            // A couple of frames: layouts settle in the second.
            let mut output = None;
            for _ in 0..3 {
                let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut frame));
                // No graphics card to upload textures to.
                out.textures_delta.clear();
                output = Some(out);
            }
            let update = output
                .and_then(|o| o.platform_output.accesskit_update)
                .expect("the app hands screen readers its controls");
            let text_of = |id: &egui::accesskit::NodeId| {
                update
                    .nodes
                    .iter()
                    .find(|(other, _)| other == id)
                    .and_then(|(_, n)| n.label().or(n.value()))
                    .is_some_and(|text| !text.trim().is_empty())
            };
            for (_, node) in &update.nodes {
                // A field's content is no name: "deu" doesn't say it is the OCR language.
                // A visible label tied to it (labelled_by) is.
                let named = node.label().is_some_and(|l| !l.trim().is_empty())
                    || node.labelled_by().iter().any(text_of)
                    || (node.role() != Role::TextInput
                        && node.value().is_some_and(|v| !v.trim().is_empty()));
                // Scroll bars are named by what they scroll.
                let control = (node.supports_action(Action::Click)
                    || matches!(
                        node.role(),
                        Role::Button
                            | Role::TextInput
                            | Role::Slider
                            | Role::SpinButton
                            | Role::CheckBox
                    ))
                    && node.role() != Role::ScrollBar;
                if control && !named {
                    let at = node
                        .bounds()
                        .map(|b| {
                            format!(
                                " at {:.0},{:.0} {:.0}×{:.0}",
                                b.x0,
                                b.y0,
                                b.x1 - b.x0,
                                b.y1 - b.y0
                            )
                        })
                        .unwrap_or_default();
                    unnamed.push(format!("{view:?}: {:?}{at}", node.role()));
                }
            }
        }
        unnamed.sort();
        unnamed.dedup();
        unnamed
    }

    #[test]
    fn every_control_has_a_name() {
        let unnamed = unnamed_controls();
        assert!(
            unnamed.is_empty(),
            "controls without a name:\n{}",
            unnamed.join("\n")
        );
    }
}
