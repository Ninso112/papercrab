//! Fehlertypen. GUI zeigt verständliche Meldungen.

use thiserror::Error;

/// Fehler beim Scannen / Gerätezugriff.
#[derive(Debug, Error)]
pub enum ScanError {
    #[error("{}{}", crate::i18n::t("Scanner not found: ", "Scanner nicht gefunden: "), .0)]
    DeviceNotFound(String),

    #[error(
        "{}",
        crate::i18n::t(
            "Feeder empty – no pages in the document feeder",
            "Einzug leer – keine Seiten im Automatikzuführer"
        )
    )]
    EmptyFeeder,

    #[error(
        "{}",
        crate::i18n::t("Paper jam in the feeder", "Papierstau im Einzug")
    )]
    PaperJam,

    #[error("{}", crate::i18n::t("Scan cancelled", "Scan abgebrochen"))]
    Cancelled,

    #[error("{}{}", crate::i18n::t("Device busy or unreachable: ", "Gerät belegt oder nicht erreichbar: "), .0)]
    DeviceBusy(String),

    #[error("{}{}", crate::i18n::t("scanimage error: ", "scanimage-Fehler: "), .0)]
    Scanimage(String),

    #[error("{}", tf!("Program '{}' not found. Please install it (Arch: pacman -S {}).", "Programm '{}' nicht gefunden. Bitte installieren (Arch: pacman -S {}).", .0, .1))]
    ToolMissing(String, String),

    #[error("{}{}", crate::i18n::t("I/O error: ", "Ein-/Ausgabefehler: "), .0)]
    Io(#[from] std::io::Error),
}

impl ScanError {
    /// Kurztext für die GUI.
    pub fn user_message(&self) -> String {
        self.to_string()
    }
}

/// Fehler beim PDF-Erstellen.
#[derive(Debug, Error)]
pub enum PdfError {
    #[error("{}", tf!("Program '{}' not found. Please install it (Arch: pacman -S {}).", "Programm '{}' nicht gefunden. Bitte installieren (Arch: pacman -S {}).", .0, .1))]
    ToolMissing(String, String),

    #[error("{}{}", crate::i18n::t("img2pdf error: ", "img2pdf-Fehler: "), .0)]
    Img2Pdf(String),

    #[error("{}{}", crate::i18n::t("ocrmypdf error: ", "ocrmypdf-Fehler: "), .0)]
    OcrMyPdf(String),

    #[error("{}", crate::i18n::t("No pages to save", "Keine Seiten zum Speichern"))]
    NoPages,

    #[error("{}{}", crate::i18n::t("I/O error: ", "Ein-/Ausgabefehler: "), .0)]
    Io(#[from] std::io::Error),

    #[error("{0}")]
    Other(String),
}

/// Konfigurationsfehler.
#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("{}{}", crate::i18n::t("Could not read config: ", "Konnte Config nicht lesen: "), .0)]
    Read(String),

    #[error("{}{}", crate::i18n::t("Could not write config: ", "Konnte Config nicht schreiben: "), .0)]
    Write(String),

    #[error("{}{}", crate::i18n::t("Invalid config syntax: ", "Config-Syntax ungültig: "), .0)]
    Parse(String),
}

/// Klassifiziert scanimage-stderr/stdout in einen `ScanError`.
pub fn classify_scanimage_message(msg: &str) -> ScanError {
    let lower = msg.to_lowercase();
    if lower.contains("document feeder out of documents")
        || lower.contains("no documents")
        || lower.contains("feeder empty")
        || lower.contains("no paper")
        || lower.contains("out of documents")
        || lower.contains("no documents in the feeder")
        || lower.contains("adf empty")
    {
        return ScanError::EmptyFeeder;
    }
    if lower.contains("paper jam") || lower.contains("papierstau") || lower.contains("jam") {
        return ScanError::PaperJam;
    }
    if lower.contains("no such device")
        || lower.contains("not found")
        || lower.contains("couldn't open")
        || lower.contains("could not open")
        || lower.contains("invalid argument") && lower.contains("device")
        || lower.contains("failed to open")
        || lower.contains("i/o error")
    {
        return ScanError::DeviceNotFound(msg.trim().to_string());
    }
    if lower.contains("device busy") || lower.contains("resource busy") || lower.contains("in use")
    {
        return ScanError::DeviceBusy(msg.trim().to_string());
    }
    if lower.contains("cancelled") || lower.contains("canceled") || lower.contains("interrupt") {
        return ScanError::Cancelled;
    }
    ScanError::Scanimage(msg.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_empty_feeder() {
        assert!(matches!(
            classify_scanimage_message("scanimage: sane_start: Document feeder out of documents"),
            ScanError::EmptyFeeder
        ));
    }

    #[test]
    fn classifies_paper_jam() {
        assert!(matches!(
            classify_scanimage_message("scanimage: sane_start: Paper jam"),
            ScanError::PaperJam
        ));
    }

    #[test]
    fn classifies_device_not_found() {
        assert!(matches!(
            classify_scanimage_message("scanimage: sane_open: no such device"),
            ScanError::DeviceNotFound(_)
        ));
    }
}
