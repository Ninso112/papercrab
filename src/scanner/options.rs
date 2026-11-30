//! Abstraktionsschicht über `scanimage -A`.
//!
//! Optionsnamen und -werte unterscheiden sich je Backend. Wir parsen die
//! rohe Ausgabe in `ScanOption`s und klassifizieren Quellen-Typen und
//! Farbmodi heuristisch. Nichts ist hart codiert; unbekannte Optionen
//! bleiben im "Erweitert"-Bereich voll nutzbar.

/// Quellen-Typ (heuristisch).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceKind {
    Flatbed,
    AdfSimplex,
    AdfDuplex,
    Unknown,
}

impl SourceKind {
    pub fn label_de(&self) -> &'static str {
        match self {
            SourceKind::Flatbed => "Flachbett",
            SourceKind::AdfSimplex => "Einzug einseitig",
            SourceKind::AdfDuplex => "Einzug duplex",
            SourceKind::Unknown => "Unbekannt",
        }
    }

    /// Label in the current UI language (`label_de` stays the stable key stored in profiles).
    pub fn label(&self) -> &'static str {
        use crate::i18n::t;
        match self {
            SourceKind::Flatbed => t("Flatbed", "Flachbett"),
            SourceKind::AdfSimplex => t("Feeder, single-sided", "Einzug einseitig"),
            SourceKind::AdfDuplex => t("Feeder, duplex", "Einzug duplex"),
            SourceKind::Unknown => t("Unknown", "Unbekannt"),
        }
    }
}

/// Farbmodus (heuristisch).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorMode {
    Color,
    Gray,
    Lineart,
    Unknown,
}

impl ColorMode {
    pub fn label_de(&self) -> &'static str {
        match self {
            ColorMode::Color => "Farbe",
            ColorMode::Gray => "Graustufen",
            ColorMode::Lineart => "S/W",
            ColorMode::Unknown => "Unbekannt",
        }
    }

    /// Label in the current UI language (`label_de` stays the stable key stored in profiles).
    pub fn label(&self) -> &'static str {
        use crate::i18n::t;
        match self {
            ColorMode::Color => t("Color", "Farbe"),
            ColorMode::Gray => t("Grayscale", "Graustufen"),
            ColorMode::Lineart => t("B/W", "S/W"),
            ColorMode::Unknown => t("Unknown", "Unbekannt"),
        }
    }
}

/// Wert/Art einer Option.
#[derive(Clone, Debug, PartialEq)]
pub enum OptionValue {
    /// Feste Auswahl `a|b|c`, optionaler aktueller Wert.
    Choice {
        values: Vec<String>,
        current: Option<String>,
    },
    /// Bool `[yes|no]` / `[true|false]` / `[enable|disable]` / `[on|off]`.
    Boolean {
        current: bool,
        on: String,
        off: String,
    },
    /// Numerischer Bereich `n..m (in steps of s)`, mit Einheit.
    Range {
        min: f64,
        max: f64,
        step: Option<f64>,
        current: Option<f64>,
        integer: bool,
        unit: Option<String>,
    },
    /// Freier Text `[...]`.
    Text { current: Option<String> },
    /// Inaktive Option `[inactive]`.
    Inactive,
}

/// Eine einzelne scanimage-Option.
#[derive(Clone, Debug)]
pub struct ScanOption {
    /// Name without dashes, e.g. `source`, `mode`, `resolution`. scanimage's geometry
    /// shortcuts keep their single letter (`l`, `t`, `x`, `y`); see `scanimage::option_flag`.
    pub name: String,
    pub description: String,
    pub value: OptionValue,
}

/// Alle Optionen eines Geräts.
#[derive(Clone, Debug, Default)]
pub struct DeviceOptions {
    pub options: Vec<ScanOption>,
    pub raw: String,
}

// ---------------------------------------------------------------------------
// Parsen von `scanimage -A`
// ---------------------------------------------------------------------------

/// Parst die Ausgabe von `scanimage -d <dev> -A`.
pub fn parse_scanimage_a(raw: &str) -> DeviceOptions {
    let mut options: Vec<ScanOption> = Vec::new();
    let mut current_idx: Option<usize> = None;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Optionszeile beginnt mit `-`.
        if trimmed.starts_with('-') {
            if let Some(opt) = parse_option_line(trimmed) {
                options.push(opt);
                current_idx = Some(options.len() - 1);
            } else {
                current_idx = None;
            }
        } else if line.len() - line.trim_start().len() < 6 {
            // Group headers ("  Scan Mode:", 2 spaces) and warnings (no indent) end the option;
            // only the deeply indented lines (8 spaces) are its description.
            current_idx = None;
        } else if let Some(idx) = current_idx {
            // Beschreibung folgt eingerückt; an die laufende Option anhängen.
            let desc = trimmed.trim();
            if !desc.is_empty() {
                let existing = &mut options[idx];
                if !existing.description.is_empty() {
                    existing.description.push(' ');
                }
                existing.description.push_str(desc);
            }
        }
        // Überschriften wie "Scan Mode:" ignorieren.
    }

    DeviceOptions {
        options,
        raw: raw.to_string(),
    }
}

fn parse_option_line(line: &str) -> Option<ScanOption> {
    // Formen:
    //   --name VALUE [current]
    //   --name [yes|no] [no]
    //   --name n..m (in steps of s) [x]UNIT
    //   -x 0..607pel (in steps of 1) [inactive]
    //   --name [inactive]
    //   --name
    let mut rest = line;

    // Name auslesen.
    let name = if let Some(stripped) = rest.strip_prefix("--") {
        let end = stripped
            .find(|c: char| c.is_whitespace() || c == '[')
            .unwrap_or(stripped.len());
        let name = &stripped[..end];
        rest = &stripped[end..];
        name.to_string()
    } else {
        // Kurzform `-x`
        let stripped = rest.strip_prefix('-')?;
        let end = stripped
            .find(|c: char| c.is_whitespace())
            .unwrap_or(stripped.len());
        let short = stripped[..end].to_string();
        rest = &stripped[end..];
        short
    };

    let name = name.trim_start_matches('-').to_string();
    let mut rest = rest.trim().to_string();
    // `--duplex[=(yes|no)]` -> `[yes|no]`
    if let Some(inner) = rest.strip_prefix("[=") {
        if let Some(close) = inner.find(']') {
            let opts = inner[..close].trim().trim_matches(|c| c == '(' || c == ')');
            let after = &inner[close + 1..];
            rest = format!("[{opts}]{after}");
        }
    }
    let rest = rest.trim();

    // `[inactive]`
    if rest.eq_ignore_ascii_case("[inactive]") || rest.contains("[inactive]") {
        return Some(ScanOption {
            name,
            description: String::new(),
            value: OptionValue::Inactive,
        });
    }

    // Separate `[current]` am Ende (ggf. mit Einheit danach).
    let (spec_part, current_part) = split_current(rest);

    let value = parse_value_spec(spec_part, current_part);

    Some(ScanOption {
        name,
        description: String::new(),
        value,
    })
}

/// Teilt `spec [current]UNIT` in `spec` und `current+unit`.
fn split_current(rest: &str) -> (&str, Option<String>) {
    let Some(close) = rest.rfind(']') else {
        return (rest, None);
    };
    let mut depth = 0usize;
    for (index, character) in rest[..=close].char_indices().rev() {
        match character {
            ']' => depth += 1,
            '[' => {
                depth -= 1;
                if depth == 0 {
                    let inside = &rest[index + 1..close];
                    let after = rest[close + 1..].trim();
                    let mut current = inside.trim().to_string();
                    if !after.is_empty() {
                        current.push_str(after);
                    }
                    return (rest[..index].trim(), Some(current));
                }
            }
            _ => {}
        }
    }
    (rest, None)
}

fn parse_value_spec(spec: &str, current: Option<String>) -> OptionValue {
    let spec = spec.trim();

    // Bool?
    let lower = spec.to_lowercase();
    let is_bool = matches!(
        lower.as_str(),
        "[yes|no]"
            | "[no|yes]"
            | "[true|false]"
            | "[false|true]"
            | "[on|off]"
            | "[off|on]"
            | "[enable|disable]"
            | "[disable|enable]"
            | "yes|no"
            | "no|yes"
            | "true|false"
            | "false|true"
            | "on|off"
            | "off|on"
            | "enable|disable"
            | "disable|enable"
    );
    if is_bool {
        let (on, off) = if lower.contains("yes|no") {
            ("yes".to_string(), "no".to_string())
        } else if lower.contains("no|yes") {
            ("no".to_string(), "yes".to_string())
        } else if lower.contains("true|false") {
            ("true".to_string(), "false".to_string())
        } else if lower.contains("false|true") {
            ("false".to_string(), "true".to_string())
        } else if lower.contains("on|off") {
            ("on".to_string(), "off".to_string())
        } else if lower.contains("off|on") {
            ("off".to_string(), "on".to_string())
        } else if lower.contains("enable|disable") {
            ("enable".to_string(), "disable".to_string())
        } else {
            ("disable".to_string(), "enable".to_string())
        };
        let current = current
            .map(|c| {
                let cl = c.to_lowercase();
                matches!(cl.as_str(), "yes" | "true" | "on" | "enable" | "1")
                    || cl == on.to_lowercase()
            })
            .unwrap_or(false);
        return OptionValue::Boolean { current, on, off };
    }

    // Bereich `n..m (in steps of s)`?
    if let Some(rp) = parse_range(spec) {
        let current_num = current.as_ref().and_then(|c| leading_number(c));
        return OptionValue::Range {
            min: rp.min,
            max: rp.max,
            step: rp.step,
            current: current_num,
            integer: rp.integer,
            unit: rp.unit,
        };
    }

    // Auswahl `a|b|c`?
    if spec.contains('|') {
        let values: Vec<String> = spec.split('|').map(|s| s.trim().to_string()).collect();
        return OptionValue::Choice { values, current };
    }

    // Freier Text?
    if spec.is_empty() {
        return OptionValue::Text { current };
    }

    // Numerische Einzelauswahl ohne `|`, z.B. `75dpi [300]`? selten; als Auswahl.
    if let Some(_n) = leading_number(spec) {
        // z.B. "75dpi" allein -> als Auswahl mit einem Wert
        return OptionValue::Choice {
            values: vec![spec.to_string()],
            current,
        };
    }

    OptionValue::Text { current }
}

struct RangeParsed {
    min: f64,
    max: f64,
    step: Option<f64>,
    unit: Option<String>,
    integer: bool,
}

/// Parst `n..m (in steps of s)UNIT`.
fn parse_range(spec: &str) -> Option<RangeParsed> {
    let spec = spec.trim();
    let dots = spec.find("..")?;
    let min_s = spec[..dots].trim();
    let rest = spec[dots + 2..].trim();
    // max bis Ende oder ` (in steps...`
    let (max_s, step, unit) = if let Some(idx) = rest.find("(in steps of") {
        let max_s = rest[..idx].trim();
        let after = &rest[idx + "(in steps of".len()..];
        let after = after.trim_start();
        let end = after.find(')').unwrap_or(after.len());
        let step_s = after[..end].trim();
        let step = step_s.parse::<f64>().ok();
        let unit = after[end + 1..].trim();
        let unit = if unit.is_empty() {
            None
        } else {
            Some(unit.to_string())
        };
        (max_s.to_string(), step, unit)
    } else {
        // Einheit direkt am max
        let (max_num, unit) = split_unit(rest);
        (max_num, None, unit)
    };
    let (max_num, max_unit) = split_unit(&max_s);
    let min = leading_number(min_s)?;
    let max = max_num.parse::<f64>().ok()?;
    let unit = unit.or(max_unit);
    // Ganzzahl, wenn weder min noch max einen Dezimalpunkt haben.
    let integer = !min_s.contains('.') && !max_num.contains('.');
    Some(RangeParsed {
        min,
        max,
        step,
        unit,
        integer,
    })
}

fn split_unit(s: &str) -> (String, Option<String>) {
    let s = s.trim();
    let num_end = s
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+'))
        .unwrap_or(s.len());
    let num = s[..num_end].to_string();
    let unit = s[num_end..].trim();
    (
        num,
        if unit.is_empty() {
            None
        } else {
            Some(unit.to_string())
        },
    )
}

fn leading_number(s: &str) -> Option<f64> {
    let s = s.trim();
    let num_end = s
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+'))
        .unwrap_or(s.len());
    s[..num_end].parse::<f64>().ok()
}

// ---------------------------------------------------------------------------
// Heuristiken
// ---------------------------------------------------------------------------

fn norm(s: &str) -> String {
    s.to_lowercase().replace(['_', '-'], " ")
}

/// Klassifiziert einen Quellen-*Wert* (z.B. "Automatic Document Feeder(left aligned)").
pub fn classify_source_value(value: &str) -> SourceKind {
    let v = norm(value);
    // Duplex hat Vorrang.
    if v.contains("duplex")
        || v.contains("front+back")
        || v.contains("front and back")
        || v.contains("double-sided")
        || v.contains("double sided")
        || v.contains("two-sided")
        || v.contains("two sided")
    {
        return SourceKind::AdfDuplex;
    }
    // Flachbett.
    if v.contains("flatbed")
        || v.contains("flat bed")
        || v.contains("flat-bed")
        || v.contains("platen")
        || v.contains("scanner glass")
        || v.contains("scanner bed")
        || v.contains("glass")
    {
        return SourceKind::Flatbed;
    }
    // Einzug einseitig.
    if v.contains("adf")
        || v.contains("automatic document feeder")
        || v.contains("document feeder")
        || v.contains("feeder")
        || v.contains("feed")
        || v.contains("adf front")
        || v.contains("adf back")
        || v.contains("front")
        || v.contains("back")
        || v.contains("simplex")
        || v.contains("single")
        || v.contains("sheet feeder")
        || v.contains("paper feeder")
    {
        // "ADF Back" allein: einseitiger Rückseiten-Durchgang; nicht duplex.
        return SourceKind::AdfSimplex;
    }
    // Wert "Flatbed" ohne weiteres...
    if v == "flatbed" || v == "flat bed" {
        return SourceKind::Flatbed;
    }
    SourceKind::Unknown
}

/// Klassifiziert einen Farbmodus-*Wert*.
pub fn classify_color_mode(value: &str) -> ColorMode {
    let v = norm(value);
    // S/W / Lineart hat Vorrang vor "color"-Substring.
    if v.contains("lineart")
        || v.contains("line art")
        || v.contains("bilevel")
        || v.contains("bi-level")
        || v.contains("monochrome")
        || v.contains("mono")
        || v.contains("binary")
        || v.contains("1-bit")
        || v.contains("1 bit")
        || v.contains("bitonal")
        || v.contains("halftone")
        // Dithered modes such as brother4's "Gray[Error Diffusion]" are black/white dots,
        // not real grayscale ("True Gray").
        || v.contains("diffusion")
        || v.contains("dither")
        || v.contains("thresh")
        || v == "b/w"
        || v == "bw"
        || v.contains("black & white")
        || v.contains("black and white")
        || v.contains("black/white")
        || v.contains("sw")
        || v.contains("s/w")
    {
        return ColorMode::Lineart;
    }
    if v.contains("gray")
        || v.contains("grey")
        || v.contains("grayscale")
        || v.contains("greyscale")
        || v.contains("mono 8")
        || v.contains("8-bit gray")
        || v.contains("8bit gray")
        || v.contains("graustufen")
    {
        return ColorMode::Gray;
    }
    if v.contains("color")
        || v.contains("colour")
        || v.contains("24-bit")
        || v.contains("24 bit")
        || v.contains("rgb")
        || v.contains("farbe")
    {
        return ColorMode::Color;
    }
    ColorMode::Unknown
}

/// Findet die Quellen-Option (source/feeder/adf/input).
pub fn find_source_option(opts: &[ScanOption]) -> Option<&ScanOption> {
    let preferred = [
        "source",
        "adfsource",
        "inputsource",
        "paper source",
        "feeder",
        "input",
    ];
    for name in preferred {
        if let Some(o) = opts.iter().find(|o| o.name.to_lowercase() == name) {
            return Some(o);
        }
    }
    opts.iter().find(|o| {
        let n = o.name.to_lowercase();
        n.contains("source") || n.contains("feeder") || n.contains("adf") || n.contains("input")
    })
}

/// Findet die Farbmodus-Option (mode/colormode).
pub fn find_mode_option(opts: &[ScanOption]) -> Option<&ScanOption> {
    let preferred = ["mode", "colormode", "color mode", "scanmode", "scan mode"];
    for name in preferred {
        if let Some(o) = opts.iter().find(|o| o.name.to_lowercase() == name) {
            return Some(o);
        }
    }
    opts.iter().find(|o| {
        let n = norm(&o.name);
        n.contains("mode") && !n.contains("scanmode") || n == "colormode"
    })
}

/// Findet die Auflösungs-Option (resolution; sonst x-resolution).
pub fn find_resolution_option(opts: &[ScanOption]) -> Option<&ScanOption> {
    if let Some(o) = opts
        .iter()
        .find(|o| o.name.eq_ignore_ascii_case("resolution"))
    {
        return Some(o);
    }
    // Kombiniertes x/y-resolution
    if let Some(o) = opts
        .iter()
        .find(|o| o.name.eq_ignore_ascii_case("x-resolution"))
    {
        return Some(o);
    }
    opts.iter().find(|o| norm(&o.name).contains("resolution"))
}

/// Werte inkl. Einzelwert (z.B. `--source ADF`).
fn option_values(o: &ScanOption) -> Vec<String> {
    match &o.value {
        OptionValue::Choice { values, .. } => values.clone(),
        OptionValue::Text { current } => current.clone().into_iter().collect(),
        _ => Vec::new(),
    }
}

impl DeviceOptions {
    pub fn source_option(&self) -> Option<&ScanOption> {
        find_source_option(&self.options)
    }

    pub fn mode_option(&self) -> Option<&ScanOption> {
        find_mode_option(&self.options)
    }

    pub fn resolution_option(&self) -> Option<&ScanOption> {
        find_resolution_option(&self.options)
    }

    /// Alle Quellen-Werte (falls Auswahl; Einzelwert zählt als ein Wert).
    pub fn source_values(&self) -> Vec<String> {
        self.source_option().map(option_values).unwrap_or_default()
    }

    /// Erkannte Quellen-Typen (pro Wert), ohne Duplikate, Unknown zuletzt.
    pub fn source_kinds(&self) -> Vec<SourceKind> {
        let mut kinds: Vec<SourceKind> = Vec::new();
        for v in self.source_values() {
            let k = classify_source_value(&v);
            if !kinds.contains(&k) {
                kinds.push(k);
            }
        }
        if kinds.is_empty() {
            // Kein Quellen-Auswahl -> vermutlich Flachbett.
            kinds.push(SourceKind::Flatbed);
        }
        kinds
    }

    pub fn has_duplex_source(&self) -> bool {
        self.source_kinds().contains(&SourceKind::AdfDuplex)
    }

    pub fn has_adf(&self) -> bool {
        self.source_kinds()
            .iter()
            .any(|k| matches!(k, SourceKind::AdfSimplex | SourceKind::AdfDuplex))
    }

    #[cfg(test)]
    pub fn has_flatbed(&self) -> bool {
        self.source_kinds().contains(&SourceKind::Flatbed)
    }

    /// Findet einen konkreten Quellen-Wert für einen Typ.
    pub fn source_value_for(&self, kind: SourceKind) -> Option<String> {
        self.source_values()
            .into_iter()
            .find(|v| classify_source_value(v) == kind)
    }

    /// Farbmodi aus der Modus-Option.
    pub fn color_modes(&self) -> Vec<ColorMode> {
        let mut modes: Vec<ColorMode> = Vec::new();
        if let Some(o) = self.mode_option() {
            for v in option_values(o) {
                let m = classify_color_mode(&v);
                if !modes.contains(&m) {
                    modes.push(m);
                }
            }
        }
        if modes.is_empty() {
            modes.push(ColorMode::Color);
            modes.push(ColorMode::Gray);
            modes.push(ColorMode::Lineart);
        }
        modes
    }

    /// Konkreter Modus-Wert für einen Farbmodus.
    pub fn mode_value_for(&self, mode: ColorMode) -> Option<String> {
        self.mode_option()
            .map(option_values)
            .unwrap_or_default()
            .into_iter()
            .find(|v| classify_color_mode(v) == mode)
    }

    /// Verfügbare Auflösungen in dpi (numerische Auswahl), sortiert.
    pub fn resolutions(&self) -> Vec<u32> {
        let mut out: Vec<u32> = Vec::new();
        if let Some(o) = self.resolution_option() {
            match &o.value {
                OptionValue::Choice { values, .. } => {
                    for v in values {
                        if let Some(n) = leading_number(v) {
                            out.push(n as u32);
                        }
                    }
                }
                OptionValue::Range { min, max, .. } => {
                    // sinnvolle Standardwerte im Bereich
                    for cand in [50, 75, 100, 150, 200, 300, 600, 1200, 2400, 4800] {
                        if (cand as f64) >= *min && (cand as f64) <= *max {
                            out.push(cand);
                        }
                    }
                    if out.is_empty() {
                        out.push(*min as u32);
                        out.push(*max as u32);
                    }
                }
                _ => {}
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Aktuelle Auflösung.
    pub fn current_resolution(&self) -> Option<u32> {
        self.resolution_option().and_then(|o| match &o.value {
            OptionValue::Choice { current, .. } => current
                .as_ref()
                .and_then(|c| leading_number(c))
                .map(|n| n as u32),
            OptionValue::Range { current, .. } => current.map(|n| n as u32),
            _ => None,
        })
    }
}

// ---------------------------------------------------------------------------
// Tests mit echten `scanimage -A`-Ausgaben als Fixtures (verschiedene Backends)
// ---------------------------------------------------------------------------
#[cfg(test)]
mod fixture_tests {
    use super::*;

    fn fixture(name: &str) -> String {
        let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        std::fs::read_to_string(path).expect("fixture lesbar")
    }

    #[test]
    fn brother4_detects_adf_and_simplex() {
        let opts = parse_scanimage_a(&fixture("brother4_adf_simplex.txt"));
        assert!(opts.has_adf());
        assert!(!opts.has_duplex_source());
        assert!(opts.source_values().contains(&"ADF".to_string()));
        // mode names + values variieren je Backend
        assert!(opts.color_modes().contains(&ColorMode::Gray));
        assert!(opts.color_modes().contains(&ColorMode::Color));
        assert!(opts.color_modes().contains(&ColorMode::Lineart));
        assert!(opts.mode_value_for(ColorMode::Gray).is_some());
        assert!(opts.resolutions().contains(&300));
        assert!(opts.source_option().is_some());
        assert_eq!(opts.mode_option().unwrap().name, "mode");
    }

    #[test]
    fn brother4_live_output_is_supported() {
        let opts = parse_scanimage_a(&fixture("brother4_live.txt"));
        assert!(opts.has_flatbed());
        assert!(opts.has_adf());
        assert!(!opts.has_duplex_source());
        assert_eq!(
            opts.source_value_for(SourceKind::AdfSimplex).as_deref(),
            Some("Automatic Document Feeder(left aligned)")
        );
        assert_eq!(
            opts.mode_value_for(ColorMode::Gray).as_deref(),
            Some("True Gray")
        );
        assert_eq!(
            opts.mode_value_for(ColorMode::Color).as_deref(),
            Some("24bit Color[Fast]")
        );
        assert_eq!(
            opts.mode_value_for(ColorMode::Lineart).as_deref(),
            Some("Black & White")
        );
        assert!(opts.resolutions().contains(&300));
    }

    #[test]
    fn brother4_with_flatbed_and_adf() {
        let opts = parse_scanimage_a(&fixture("brother4_dcp-l2550dn.txt"));
        assert!(opts.has_flatbed());
        assert!(opts.has_adf());
        assert!(!opts.has_duplex_source());
    }

    #[test]
    fn epsonds_single_sheet_flatbed() {
        let opts = parse_scanimage_a(&fixture("epsonds_es60w.txt"));
        assert!(opts.has_flatbed());
        assert!(!opts.has_adf());
        assert!(!opts.has_duplex_source());
        // resolution range
        assert!(opts.resolutions().contains(&300));
        assert!(opts.color_modes().contains(&ColorMode::Color));
        assert!(opts.color_modes().contains(&ColorMode::Gray));
        assert!(opts.color_modes().contains(&ColorMode::Lineart));
    }

    #[test]
    fn fujitsu_detects_duplex_source() {
        let opts = parse_scanimage_a(&fixture("fujitsu.txt"));
        assert!(opts.has_duplex_source());
        assert!(opts.has_adf());
        assert!(opts.source_value_for(SourceKind::AdfDuplex).is_some());
        assert!(opts.source_value_for(SourceKind::AdfSimplex).is_some());
        // bool option parsed
        let duplex = opts.options.iter().find(|o| o.name == "duplex").unwrap();
        assert!(matches!(duplex.value, OptionValue::Boolean { .. }));
    }

    #[test]
    fn airscan_detects_duplex() {
        let opts = parse_scanimage_a(&fixture("airscan.txt"));
        assert!(opts.has_duplex_source());
        assert!(opts.has_flatbed());
        assert!(opts.color_modes().contains(&ColorMode::Color));
        assert!(opts.resolutions().contains(&300));
    }

    #[test]
    fn classify_source_values() {
        assert_eq!(classify_source_value("Flatbed"), SourceKind::Flatbed);
        assert_eq!(classify_source_value("ADF Front"), SourceKind::AdfSimplex);
        assert_eq!(classify_source_value("ADF Back"), SourceKind::AdfSimplex);
        assert_eq!(classify_source_value("Feeder"), SourceKind::AdfSimplex);
        assert_eq!(
            classify_source_value("Automatic Document Feeder"),
            SourceKind::AdfSimplex
        );
        assert_eq!(
            classify_source_value("Automatic Document Feeder(left aligned)"),
            SourceKind::AdfSimplex
        );
        assert_eq!(
            classify_source_value("Automatic Document Feeder(left aligned,Duplex)"),
            SourceKind::AdfDuplex
        );
        assert_eq!(classify_source_value("ADF Duplex"), SourceKind::AdfDuplex);
        assert_eq!(
            classify_source_value("Feeder (Duplex)"),
            SourceKind::AdfDuplex
        );
        assert_eq!(classify_source_value("Duplex"), SourceKind::AdfDuplex);
        assert_eq!(classify_source_value("Simplex"), SourceKind::AdfSimplex);
    }

    #[test]
    fn classify_color_modes() {
        assert_eq!(classify_color_mode("Color"), ColorMode::Color);
        assert_eq!(classify_color_mode("24bitColor"), ColorMode::Color);
        assert_eq!(classify_color_mode("RGB"), ColorMode::Color);
        assert_eq!(classify_color_mode("Gray"), ColorMode::Gray);
        assert_eq!(classify_color_mode("Grayscale"), ColorMode::Gray);
        assert_eq!(classify_color_mode("8bitGrayscale"), ColorMode::Gray);
        assert_eq!(classify_color_mode("Lineart"), ColorMode::Lineart);
        assert_eq!(classify_color_mode("Binary"), ColorMode::Lineart);
        assert_eq!(classify_color_mode("Monochrome"), ColorMode::Lineart);
        assert_eq!(classify_color_mode("Black & White"), ColorMode::Lineart);
        assert_eq!(classify_color_mode("B/W"), ColorMode::Lineart);
    }

    #[test]
    fn unknown_options_kept() {
        let opts = parse_scanimage_a(&fixture("epsonds_es60w.txt"));
        // unbekannte Optionen bleiben erhalten (Erweitert)
        assert!(opts.options.iter().any(|o| o.name == "brightness"));
        assert!(opts.options.iter().any(|o| o.name == "contrast"));
    }
}
