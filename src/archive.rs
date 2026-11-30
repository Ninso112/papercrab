//! A searchable list of the PDFs Papercrab saved: each with its text (from OCR, or read from
//! an existing PDF with `pdftotext`), kept in `~/.local/share/papercrab/archive.json`. The
//! search looks for every word typed in a document's name, text and tags.

use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The text kept per document; enough for a search over letters and invoices.
const MAX_TEXT: usize = 200_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub path: PathBuf,
    /// When it was saved or added, seconds since 1970.
    pub saved: i64,
    #[serde(default)]
    pub text: String,
    /// Words to file it under: "Steuer 2026", "Versicherung".
    #[serde(default)]
    pub tags: Vec<String>,
}

impl Entry {
    pub fn name(&self) -> String {
        self.path
            .file_name()
            .unwrap_or(self.path.as_os_str())
            .to_string_lossy()
            .into_owned()
    }

    /// Who it is from: the first line of its text with a few letters on it (a letter's
    /// sender), shortened. Empty without text.
    pub fn sender(&self) -> String {
        self.text
            .lines()
            .map(str::trim)
            .find(|line| line.chars().filter(|c| c.is_alphabetic()).count() >= 4)
            .map(|line| {
                let short: String = line.chars().take(40).collect();
                short.trim().to_string()
            })
            .unwrap_or_default()
    }

    /// The year it is from: the first date in its text, or else the day it was saved.
    pub fn year(&self) -> i32 {
        crate::pdf::date_in(&self.text)
            .and_then(|date| date.get(..4)?.parse().ok())
            .unwrap_or_else(|| {
                chrono::DateTime::from_timestamp(self.saved, 0)
                    .map(|d| chrono::Datelike::year(&d.with_timezone(&chrono::Local)))
                    .unwrap_or(1970)
            })
    }
}

/// What a search found: the entry (its index) and a bit of text around the first word.
#[derive(Debug, PartialEq)]
pub struct Hit {
    pub index: usize,
    pub snippet: String,
}

#[derive(Default)]
pub struct Archive {
    pub entries: Vec<Entry>,
    /// Name and text of each entry in lower case, for searching.
    haystacks: Vec<String>,
}

/// `~/.local/share/papercrab/archive.json` (and the like on Windows and macOS).
pub fn default_path() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|b| {
        b.data_local_dir()
            .join(crate::config::APP_NAME)
            .join("archive.json")
    })
}

fn haystack(entry: &Entry) -> String {
    let name = entry
        .path
        .file_name()
        .map(|n| n.to_string_lossy())
        .unwrap_or_default();
    format!("{name}\n{}\n{}", entry.tags.join("\n"), entry.text).to_lowercase()
}

/// Cuts at a character boundary, never inside one.
fn cut(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

impl Archive {
    pub fn load(path: &Path) -> Self {
        let entries: Vec<Entry> = std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let haystacks = entries.iter().map(haystack).collect();
        Self { entries, haystacks }
    }

    /// Writes the archive whole and renames it into place, so a crash leaves the old one.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let temp = path.with_extension("json.new");
        std::fs::write(&temp, serde_json::to_vec(&self.entries)?)?;
        std::fs::rename(temp, path)
    }

    /// Adds a document, or updates it when its path is in the archive already (saved again
    /// over the old file). Newest first.
    pub fn add(&mut self, path: PathBuf, saved: i64, text: &str) {
        // Saved again over the old file: it keeps its tags.
        let tags = self
            .entries
            .iter()
            .find(|e| e.path == path)
            .map(|e| e.tags.clone())
            .unwrap_or_default();
        self.remove(&path);
        let entry = Entry {
            path,
            saved,
            text: cut(text.trim(), MAX_TEXT).to_string(),
            tags,
        };
        self.haystacks.insert(0, haystack(&entry));
        self.entries.insert(0, entry);
    }

    pub fn remove(&mut self, path: &Path) {
        if let Some(index) = self.entries.iter().position(|e| e.path == path) {
            self.entries.remove(index);
            self.haystacks.remove(index);
        }
    }

    /// The documents that have every word of `query` in their name or text, newest first.
    /// An empty query finds all of them.
    pub fn search(&self, query: &str) -> Vec<Hit> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        self.haystacks
            .iter()
            .enumerate()
            .filter(|(_, hay)| words.iter().all(|w| hay.contains(w.as_str())))
            .map(|(index, _)| Hit {
                index,
                snippet: words
                    .first()
                    .map(|w| snippet(&self.entries[index].text, w))
                    .unwrap_or_default(),
            })
            .collect()
    }
}

/// Some text around the first place `word` (lower case) is in `text`, on one line.
fn snippet(text: &str, word: &str) -> String {
    const AROUND: usize = 60;
    let lower = text.to_lowercase();
    // Lower case can change a text's length (rarely); then the start is as good as it gets.
    let Some(at) = lower.find(word).filter(|_| lower.len() == text.len()) else {
        return cut(text, AROUND * 2)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
    };
    let mut start = at.saturating_sub(AROUND);
    while !text.is_char_boundary(start) {
        start -= 1;
    }
    let end = (at + word.len() + AROUND).min(text.len());
    let piece = cut(&text[start..], end - start);
    let flat = piece.split_whitespace().collect::<Vec<_>>().join(" ");
    let before = if start > 0 { "…" } else { "" };
    let after = if end < text.len() { "…" } else { "" };
    format!("{before}{flat}{after}")
}

/// The words of a text, lower case, letters and digits only.
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// What two texts are compared by: every run of three words, and the numbers in them.
struct Fingerprint {
    runs: HashSet<u64>,
    numbers: HashSet<String>,
    words: usize,
}

fn fingerprint(text: &str) -> Fingerprint {
    let words = words(text);
    let runs = words
        .windows(3)
        .map(|run| {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            run.hash(&mut hasher);
            hasher.finish()
        })
        .collect();
    // Amounts, dates, invoice and customer numbers: what tells two letters of the same kind
    // apart. Short numbers (page 1, line 2) don't.
    let numbers = words
        .iter()
        .filter(|w| w.len() >= 3 && w.chars().all(|c| c.is_ascii_digit()))
        .cloned()
        .collect();
    Fingerprint {
        runs,
        numbers,
        words: words.len(),
    }
}

fn overlap<T: Eq + Hash>(a: &HashSet<T>, b: &HashSet<T>) -> f64 {
    let union = a.union(b).count();
    if union == 0 {
        return 1.0;
    }
    a.intersection(b).count() as f64 / union as f64
}

/// Whether two texts are the same document read twice: nearly the same words in the same
/// order, and nearly the same numbers. Two invoices from the same sender share their words,
/// but not their dates, amounts and numbers. Texts too short to tell are never the same.
fn same_document(a: &Fingerprint, b: &Fingerprint) -> bool {
    const MIN_WORDS: usize = 40;
    a.words >= MIN_WORDS
        && b.words >= MIN_WORDS
        && overlap(&a.runs, &b.runs) >= 0.75
        && overlap(&a.numbers, &b.numbers) >= 0.8
}

impl Archive {
    /// Another document in the archive that is the same as the one at `index`: scanned or
    /// added twice.
    pub fn duplicate_of(&self, index: usize) -> Option<usize> {
        let this = fingerprint(&self.entries[index].text);
        self.entries
            .iter()
            .enumerate()
            .filter(|(other, _)| *other != index)
            .find(|(_, entry)| same_document(&this, &fingerprint(&entry.text)))
            .map(|(other, _)| other)
    }

    /// For each document, another one that is the same (scanned or added twice).
    pub fn duplicates(&self) -> Vec<Option<usize>> {
        let prints: Vec<Fingerprint> = self.entries.iter().map(|e| fingerprint(&e.text)).collect();
        (0..prints.len())
            .map(|i| {
                (0..prints.len()).find(|&j| {
                    // Only texts of about the same length can be the same.
                    let (a, b) = (prints[i].words as f64, prints[j].words as f64);
                    j != i
                        && (a - b).abs() <= a.max(b) * 0.3
                        && same_document(&prints[i], &prints[j])
                })
            })
            .collect()
    }

    /// The documents that have no text yet.
    pub fn without_text(&self) -> Vec<PathBuf> {
        self.entries
            .iter()
            .filter(|e| e.text.trim().is_empty() && e.path.exists())
            .map(|e| e.path.clone())
            .collect()
    }

    /// Gives a document these tags (each once, trimmed, empty ones dropped).
    pub fn set_tags(&mut self, path: &Path, tags: &[String]) {
        let Some(index) = self.entries.iter().position(|e| e.path == path) else {
            return;
        };
        let mut clean: Vec<String> = Vec::new();
        for tag in tags.iter().map(|t| t.trim()).filter(|t| !t.is_empty()) {
            if !clean.iter().any(|c| c.eq_ignore_ascii_case(tag)) {
                clean.push(tag.to_string());
            }
        }
        self.entries[index].tags = clean;
        self.haystacks[index] = haystack(&self.entries[index]);
    }

    /// Every tag in use, how often, most used first (then by name).
    pub fn tags(&self) -> Vec<(String, usize)> {
        let mut counts: Vec<(String, usize)> = Vec::new();
        for tag in self.entries.iter().flat_map(|e| &e.tags) {
            match counts.iter_mut().find(|(t, _)| t.eq_ignore_ascii_case(tag)) {
                Some((_, n)) => *n += 1,
                None => counts.push((tag.clone(), 1)),
            }
        }
        counts.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
        });
        counts
    }

    /// The years the documents are from, newest first.
    pub fn years(&self) -> Vec<i32> {
        let mut years: Vec<i32> = self.entries.iter().map(Entry::year).collect();
        years.sort_unstable_by(|a, b| b.cmp(a));
        years.dedup();
        years
    }

    /// The senders, most documents first, at most `max`.
    pub fn senders(&self, max: usize) -> Vec<(String, usize)> {
        let mut counts: Vec<(String, usize)> = Vec::new();
        for sender in self
            .entries
            .iter()
            .map(Entry::sender)
            .filter(|s| !s.is_empty())
        {
            match counts.iter_mut().find(|(s, _)| *s == sender) {
                Some((_, n)) => *n += 1,
                None => counts.push((sender, 1)),
            }
        }
        counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        counts.truncate(max);
        counts
    }

    /// Updates a document's text, keeping where it is in the list.
    pub fn set_text(&mut self, path: &Path, text: &str) {
        if let Some(index) = self.entries.iter().position(|e| e.path == path) {
            self.entries[index].text = cut(text.trim(), MAX_TEXT).to_string();
            self.haystacks[index] = haystack(&self.entries[index]);
        }
    }
}

/// Adds a text layer to a PDF that has none, in place, and returns the text. The searchable
/// version is written next to it first and only then takes the old file's place, so the
/// PDF is never lost half way. Pages that have text already are left as they are.
pub fn make_searchable(pdf: &Path, language: &str) -> Result<String, String> {
    let dir = pdf.parent().unwrap_or(Path::new("."));
    let name = pdf
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temp = dir.join(format!(".{name}.papercrab-ocr.pdf"));
    let sidecar = dir.join(format!(".{name}.papercrab-ocr.txt"));
    let out = crate::command("ocrmypdf")
        .args([
            "--skip-text",
            "--output-type",
            "pdf",
            "--language",
            language,
            "--sidecar",
        ])
        .arg(&sidecar)
        .arg(pdf)
        .arg(&temp)
        .output();
    let text = std::fs::read_to_string(&sidecar).unwrap_or_default();
    let _ = std::fs::remove_file(&sidecar);
    let result = match out {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Err(crate::i18n::t("Making PDFs searchable needs ocrmypdf.").to_string())
        }
        Err(e) => Err(e.to_string()),
        // 6: the PDF had text already; nothing to replace.
        Ok(out) if out.status.code() == Some(6) => Ok(()),
        Ok(out) if !out.status.success() => {
            let err = String::from_utf8_lossy(&out.stderr);
            Err(err.lines().last().unwrap_or("").trim().to_string())
        }
        Ok(_) => std::fs::rename(&temp, pdf).map_err(|e| e.to_string()),
    };
    let _ = std::fs::remove_file(&temp);
    result.map(|()| text)
}

/// Narrows a search: by the year a document is from, its sender, a tag, or to duplicates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    pub year: Option<i32>,
    pub sender: Option<String>,
    pub tag: Option<String>,
}

impl Filter {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn admits(&self, entry: &Entry) -> bool {
        self.year.is_none_or(|y| entry.year() == y)
            && self.sender.as_ref().is_none_or(|s| entry.sender() == *s)
            && self
                .tag
                .as_ref()
                .is_none_or(|t| entry.tags.iter().any(|e| e.eq_ignore_ascii_case(t)))
    }
}

/// The first page of a PDF as a small picture (`pdftoppm`), kept in `cache` under a name
/// made from the file's path, size and time, so a changed file gets a new one.
pub fn thumbnail(pdf: &Path, cache: &Path) -> Result<PathBuf, String> {
    let meta = std::fs::metadata(pdf).map_err(|e| e.to_string())?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    pdf.hash(&mut hasher);
    meta.len().hash(&mut hasher);
    modified(pdf).hash(&mut hasher);
    let stem = cache.join(format!("{:016x}", hasher.finish()));
    let png = stem.with_extension("png");
    if png.is_file() {
        return Ok(png);
    }
    std::fs::create_dir_all(cache).map_err(|e| e.to_string())?;
    let out = crate::command("pdftoppm")
        .args([
            "-f",
            "1",
            "-l",
            "1",
            "-singlefile",
            "-scale-to",
            "240",
            "-png",
        ])
        .arg(pdf)
        .arg(&stem)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() && png.is_file() {
        Ok(png)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// `~/.cache/papercrab/thumbnails` (and the like on Windows and macOS).
pub fn thumbnail_cache() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|b| {
        b.cache_dir()
            .join(crate::config::APP_NAME)
            .join("thumbnails")
    })
}

/// Where a document goes in a backup: its path under `dest`, from the home folder on (or
/// from the root when it is somewhere else), so documents of the same name don't collide.
pub fn backup_path(path: &Path, home: Option<&Path>, dest: &Path) -> PathBuf {
    let relative = home
        .and_then(|home| path.strip_prefix(home).ok())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| {
            path.components()
                .filter(|c| matches!(c, std::path::Component::Normal(_)))
                .collect()
        });
    dest.join(relative)
}

/// What a backup did.
#[derive(Debug, Default, PartialEq)]
pub struct BackupReport {
    pub copied: usize,
    /// Up to date there already.
    pub unchanged: usize,
    pub failed: Vec<String>,
}

/// Copies the archive's documents to `dest` and writes the archive list beside them
/// (`papercrab-archive.json`). A document whose copy there is as large and not older is
/// left alone, so later backups only copy what is new or changed. Documents that are gone
/// are skipped; nothing in `dest` is ever deleted.
pub fn backup(entries: &[Entry], dest: &Path, home: Option<&Path>) -> BackupReport {
    let mut report = BackupReport::default();
    for entry in entries.iter().filter(|e| e.path.is_file()) {
        let target = backup_path(&entry.path, home, dest);
        let same = std::fs::metadata(&target).ok().is_some_and(|there| {
            std::fs::metadata(&entry.path).is_ok_and(|here| here.len() == there.len())
                && modified(&target) >= modified(&entry.path)
        });
        if same {
            report.unchanged += 1;
            continue;
        }
        let copied = target
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| {
                // Into a file beside it first: an interrupted copy leaves the old one whole.
                let temp = target.with_extension("papercrab-copy");
                std::fs::copy(&entry.path, &temp)?;
                std::fs::rename(&temp, &target)
            });
        match copied {
            Ok(()) => report.copied += 1,
            Err(error) => report
                .failed
                .push(format!("{}: {error}", entry.path.display())),
        }
    }
    let list = serde_json::to_vec_pretty(entries).unwrap_or_default();
    if let Err(error) = std::fs::create_dir_all(dest)
        .and_then(|()| std::fs::write(dest.join("papercrab-archive.json"), list))
    {
        report
            .failed
            .push(format!("papercrab-archive.json: {error}"));
    }
    report
}

/// The text of a PDF, read by `pdftotext` (poppler); empty for a PDF without text.
pub fn pdf_text(pdf: &Path) -> Result<String, String> {
    let out = crate::command("pdftotext")
        .args(["-enc", "UTF-8", "-q"])
        .arg(pdf)
        .arg("-")
        .output()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => crate::i18n::t(
                "Adding existing PDFs needs pdftotext (package poppler or poppler-utils).",
            )
            .to_string(),
            _ => e.to_string(),
        })?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// The PDFs in `dir` and the folders in it.
pub fn pdfs_in(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(dir) = todo.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            // Not into hidden folders, and not along links (they can loop).
            let hidden = entry.file_name().to_string_lossy().starts_with('.');
            match entry.file_type() {
                Ok(t) if t.is_dir() && !hidden => todo.push(path),
                Ok(t)
                    if t.is_file()
                        && path
                            .extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("pdf")) =>
                {
                    found.push(path);
                }
                _ => {}
            }
        }
    }
    found.sort();
    found
}

/// When a file was last changed, seconds since 1970; now when that can't be read.
pub fn modified(path: &Path) -> i64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or_else(|| chrono::Utc::now().timestamp(), |d| d.as_secs() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn archive() -> Archive {
        let mut a = Archive::default();
        a.add(
            "/scans/2026-03-12_Stadtwerke.pdf".into(),
            100,
            "Stadtwerke Musterstadt GmbH\nRechnung Nr. 2026-00417\nStrom Verbrauch 412 kWh\nGesamtbetrag 156,34 EUR",
        );
        a.add(
            "/scans/Versicherung.pdf".into(),
            200,
            "Allianz Versicherung\nIhre Kfz-Versicherung für das Jahr 2026",
        );
        a.add("/scans/scan_2026-01-02.pdf".into(), 300, "");
        a
    }

    fn found(a: &Archive, query: &str) -> Vec<String> {
        a.search(query)
            .iter()
            .map(|hit| a.entries[hit.index].path.display().to_string())
            .collect()
    }

    #[test]
    fn every_word_has_to_be_in_name_or_text() {
        let a = archive();
        assert_eq!(found(&a, "rechnung"), ["/scans/2026-03-12_Stadtwerke.pdf"]);
        assert_eq!(found(&a, "STROM kwh"), ["/scans/2026-03-12_Stadtwerke.pdf"]);
        assert!(found(&a, "strom versicherung").is_empty());
        // Names count too; newest first; nothing typed finds all.
        assert_eq!(found(&a, "2026").len(), 3);
        assert_eq!(found(&a, "scan_2026"), ["/scans/scan_2026-01-02.pdf"]);
        assert_eq!(found(&a, "  ").len(), 3);
        assert_eq!(found(&a, "")[0], "/scans/scan_2026-01-02.pdf");
        // Umlauts as they are.
        assert_eq!(found(&a, "für"), ["/scans/Versicherung.pdf"]);
    }

    #[test]
    fn hits_show_the_text_around_the_word() {
        let a = archive();
        let hit = &a.search("gesamtbetrag")[0];
        assert!(
            hit.snippet.contains("Gesamtbetrag 156,34 EUR"),
            "{}",
            hit.snippet
        );
        assert!(hit.snippet.starts_with('…'));
        assert!(!hit.snippet.contains('\n'));
        // A long text with umlauts is cut on character boundaries.
        let long = "ä".repeat(200) + " Ziel " + &"ö".repeat(200);
        let s = snippet(&long, "ziel");
        assert!(s.contains("Ziel") && s.starts_with('…') && s.ends_with('…'));
    }

    #[test]
    fn saving_again_updates_and_the_archive_is_kept() {
        let dir = crate::scanner::scan::make_temp_dir().unwrap();
        let file = dir.join("archive.json");
        let mut a = archive();
        a.add("/scans/Versicherung.pdf".into(), 400, "neuer Text");
        assert_eq!(a.entries.len(), 3);
        assert_eq!(found(&a, "allianz"), Vec::<String>::new());
        a.save(&file).unwrap();

        let mut back = Archive::load(&file);
        assert_eq!(back.entries, a.entries);
        assert_eq!(found(&back, "neuer"), ["/scans/Versicherung.pdf"]);
        back.remove(Path::new("/scans/Versicherung.pdf"));
        assert!(!back
            .entries
            .iter()
            .any(|e| e.path == Path::new("/scans/Versicherung.pdf")));
        assert!(found(&back, "neuer").is_empty());
        // No archive yet, or a broken one: an empty archive.
        assert!(Archive::load(&dir.join("none.json")).entries.is_empty());
        std::fs::write(&file, b"[{").unwrap();
        assert!(Archive::load(&file).entries.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A letter as OCR might read it, with the date, number and amount given.
    fn letter(date: &str, number: &str, amount: &str, noise: bool) -> String {
        let body = "Stadtwerke Musterstadt GmbH Musterstraße 12 12345 Musterstadt \
            Sehr geehrte Damen und Herren, für den Abrechnungszeitraum stellen wir Ihnen die \
            folgenden Leistungen in Rechnung. Bitte überweisen Sie den Betrag bis zum genannten \
            Datum auf das unten angegebene Konto. Strom Grundpreis Strom Verbrauch Gesamtbetrag \
            Mit freundlichen Grüßen Ihre Stadtwerke Musterstadt Kundenservice Telefon Montag \
            bis Freitag erreichbar Bankverbindung Sparkasse Musterstadt";
        let body = if noise {
            // A second scan: a few words read differently.
            body.replace("Leistungen", "Leistunqen")
                .replace("Konto", "K0nto")
        } else {
            body.to_string()
        };
        format!("{date} Rechnung Nr. {number} {body} {amount} EUR Kundennummer 4711")
    }

    #[test]
    fn the_same_letter_twice_is_a_duplicate_but_next_months_is_not() {
        let mut a = Archive::default();
        a.add(
            "/scans/march.pdf".into(),
            1,
            &letter("12.03.2026", "2026-00417", "156,34", false),
        );
        a.add(
            "/scans/april.pdf".into(),
            2,
            &letter("12.04.2026", "2026-00532", "149,10", false),
        );
        a.add(
            "/scans/march-again.pdf".into(),
            3,
            &letter("12.03.2026", "2026-00417", "156,34", true),
        );
        a.add("/scans/short.pdf".into(), 4, "Rechnung 2026");
        a.add("/scans/short-again.pdf".into(), 5, "Rechnung 2026");
        let name = |i: Option<usize>| i.map(|i| a.entries[i].path.display().to_string());
        let index = |p: &str| {
            a.entries
                .iter()
                .position(|e| e.path == Path::new(p))
                .unwrap()
        };

        assert_eq!(
            name(a.duplicate_of(index("/scans/march-again.pdf"))).as_deref(),
            Some("/scans/march.pdf")
        );
        assert_eq!(
            name(a.duplicate_of(index("/scans/march.pdf"))).as_deref(),
            Some("/scans/march-again.pdf")
        );
        // Next month's invoice shares the words, not the numbers.
        assert_eq!(a.duplicate_of(index("/scans/april.pdf")), None);
        // Too short to tell.
        assert_eq!(a.duplicate_of(index("/scans/short.pdf")), None);

        let all = a.duplicates();
        assert_eq!(all.iter().filter(|d| d.is_some()).count(), 2);
        assert_eq!(all[index("/scans/april.pdf")], None);
    }

    #[test]
    fn documents_without_text_are_listed_and_get_theirs() {
        let dir = crate::scanner::scan::make_temp_dir().unwrap();
        let (with, without, gone) = (
            dir.join("with.pdf"),
            dir.join("without.pdf"),
            dir.join("gone.pdf"),
        );
        std::fs::write(&with, b"").unwrap();
        std::fs::write(&without, b"").unwrap();
        let mut a = Archive::default();
        a.add(with.clone(), 1, "Text");
        a.add(without.clone(), 2, "  ");
        a.add(gone, 3, "");
        assert_eq!(
            a.without_text(),
            vec![without.clone()],
            "missing files are left out"
        );
        a.set_text(&without, "Jetzt mit Text");
        assert!(a.without_text().is_empty());
        assert_eq!(a.search("jetzt").len(), 1);
        assert_eq!(a.entries[1].path, without, "keeps its place");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn tags_years_and_senders_narrow_the_archive() {
        let mut a = archive();
        a.set_tags(
            Path::new("/scans/Versicherung.pdf"),
            &[
                " Versicherung ".into(),
                "Steuer 2026".into(),
                "versicherung".into(),
                "".into(),
            ],
        );
        a.set_tags(
            Path::new("/scans/2026-03-12_Stadtwerke.pdf"),
            &["Steuer 2026".into()],
        );
        let v = &a.entries[a
            .entries
            .iter()
            .position(|e| e.path == Path::new("/scans/Versicherung.pdf"))
            .unwrap()];
        assert_eq!(
            v.tags,
            ["Versicherung", "Steuer 2026"],
            "trimmed, each once"
        );
        assert_eq!(
            a.tags(),
            [
                ("Steuer 2026".to_string(), 2),
                ("Versicherung".to_string(), 1)
            ]
        );
        // Tags are searched too.
        assert_eq!(
            found(&a, "steuer"),
            [
                "/scans/Versicherung.pdf",
                "/scans/2026-03-12_Stadtwerke.pdf"
            ]
        );

        // The year from the text, else from the day it was saved (1970 for these).
        let stadtwerke = a
            .entries
            .iter()
            .find(|e| e.name() == "2026-03-12_Stadtwerke.pdf")
            .unwrap();
        assert_eq!(stadtwerke.sender(), "Stadtwerke Musterstadt GmbH");
        assert_eq!(stadtwerke.year(), 1970, "no date in that text");
        a.add(
            "/scans/brief.pdf".into(),
            0,
            "Finanzamt Musterstadt\nBescheid vom 03.11.2025",
        );
        assert_eq!(a.entries[0].year(), 2025);
        assert_eq!(a.years(), [2025, 1970]);
        assert_eq!(a.senders(10)[0].1, 1);

        let filter = Filter {
            tag: Some("steuer 2026".into()),
            ..Default::default()
        };
        let admitted: Vec<String> = a
            .entries
            .iter()
            .filter(|e| filter.admits(e))
            .map(Entry::name)
            .collect();
        assert_eq!(admitted, ["Versicherung.pdf", "2026-03-12_Stadtwerke.pdf"]);
        let filter = Filter {
            year: Some(2025),
            sender: Some("Finanzamt Musterstadt".into()),
            tag: None,
        };
        assert_eq!(a.entries.iter().filter(|e| filter.admits(e)).count(), 1);
        assert!(Filter::default().is_empty() && !filter.is_empty());

        // Saved again over the old file: the tags stay.
        a.add("/scans/Versicherung.pdf".into(), 9, "neu");
        assert_eq!(a.entries[0].tags, ["Versicherung", "Steuer 2026"]);
    }

    #[test]
    fn a_backup_copies_what_is_new_and_keeps_the_rest() {
        let root = crate::scanner::scan::make_temp_dir().unwrap();
        let home = root.join("home");
        let dest = root.join("nas");
        std::fs::create_dir_all(home.join("Scans/2026")).unwrap();
        std::fs::create_dir_all(home.join("Other")).unwrap();
        let (a, b) = (
            home.join("Scans/2026/brief.pdf"),
            home.join("Other/brief.pdf"),
        );
        std::fs::write(&a, b"first").unwrap();
        std::fs::write(&b, b"second").unwrap();
        let entries = |paths: &[&PathBuf]| -> Vec<Entry> {
            paths
                .iter()
                .map(|p| Entry {
                    path: (*p).clone(),
                    saved: 0,
                    text: String::new(),
                    tags: Vec::new(),
                })
                .collect()
        };
        let gone = root.join("gone.pdf");
        let list = entries(&[&a, &b, &gone]);

        let first = backup(&list, &dest, Some(&home));
        assert_eq!((first.copied, first.unchanged), (2, 0));
        assert!(first.failed.is_empty(), "{:?}", first.failed);
        // Same names in different folders don't collide.
        assert_eq!(
            std::fs::read(dest.join("Scans/2026/brief.pdf")).unwrap(),
            b"first"
        );
        assert_eq!(
            std::fs::read(dest.join("Other/brief.pdf")).unwrap(),
            b"second"
        );
        assert!(dest.join("papercrab-archive.json").is_file());

        // Again: nothing new. Then one changed: only that one.
        let second = backup(&list, &dest, Some(&home));
        assert_eq!((second.copied, second.unchanged), (0, 2));
        std::fs::write(&a, b"first, changed").unwrap();
        let third = backup(&list, &dest, Some(&home));
        assert_eq!((third.copied, third.unchanged), (1, 1));
        assert_eq!(
            std::fs::read(dest.join("Scans/2026/brief.pdf")).unwrap(),
            b"first, changed"
        );

        // Outside the home folder: from the root on.
        assert_eq!(
            backup_path(Path::new("/mnt/scans/x.pdf"), Some(&home), &dest),
            dest.join("mnt/scans/x.pdf")
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn thumbnails_are_made_once_per_version_of_a_file() {
        if !crate::pdf::tool_present("pdftoppm") {
            return;
        }
        let dir = crate::scanner::scan::make_temp_dir().unwrap();
        let pdf = dir.join("letter.pdf");
        let page = image::DynamicImage::ImageLuma8(image::GrayImage::from_pixel(
            300,
            420,
            image::Luma([40]),
        ));
        crate::pdf::create_pdf(&[(page, 100)], &pdf, &Default::default()).unwrap();
        let cache = dir.join("cache");
        let thumb = thumbnail(&pdf, &cache).unwrap();
        let picture = image::open(&thumb).unwrap();
        assert_eq!(picture.height(), 240, "scaled to fit 240");
        assert_eq!(thumbnail(&pdf, &cache).unwrap(), thumb, "made once");
        assert!(thumbnail(&dir.join("none.pdf"), &cache).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn existing_pdfs_are_found_and_read() {
        let dir = crate::scanner::scan::make_temp_dir().unwrap();
        std::fs::create_dir_all(dir.join("2026/März")).unwrap();
        std::fs::create_dir_all(dir.join(".hidden")).unwrap();
        for file in [
            "a.pdf",
            "2026/März/b.PDF",
            "2026/notes.txt",
            ".hidden/c.pdf",
        ] {
            std::fs::write(dir.join(file), b"").unwrap();
        }
        let pdfs = pdfs_in(&dir);
        assert_eq!(pdfs, vec![dir.join("2026/März/b.PDF"), dir.join("a.pdf")]);

        // A PDF with text, written with OCR's help, reads back (needs pdftotext and ocrmypdf).
        if crate::pdf::tool_present("pdftotext") && crate::pdf::tool_present("ocrmypdf") {
            let letter = image::open(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/letter_de.png"
            ))
            .unwrap();
            let pdf = dir.join("letter.pdf");
            let opts = crate::pdf::PdfOptions {
                ocr_enabled: true,
                ocr_language: "deu".into(),
                ..Default::default()
            };
            if crate::pdf::create_pdf(&[(letter, 150)], &pdf, &opts).is_ok() {
                assert!(pdf_text(&pdf).unwrap().contains("Musterstadt"));
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
