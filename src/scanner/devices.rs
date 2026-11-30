//! Geräteliste über `scanimage -f` (dieselbe Liste wie `scanimage -L`, aber mit Trennern).

use crate::scanner::backend::Device;

/// Format für `scanimage -f`: Name, Hersteller, Modell, Typ – tab-getrennt.
/// `-L` schreibt "is a VENDOR MODEL TYPE" ohne Trenner; Hersteller/Modell sind daraus nicht sicher lesbar.
pub const LIST_FORMAT: &str = "%d\t%v\t%m\t%t%n";

/// Parst die Ausgabe von `scanimage -f LIST_FORMAT`.
pub fn parse_formatted_list(raw: &str) -> Vec<Device> {
    raw.lines()
        .filter_map(|line| {
            let mut parts = line.split('\t');
            let name = parts.next()?.trim().to_string();
            let vendor = parts.next()?.trim().to_string();
            let model = parts.next()?.trim().to_string();
            let extra = parts.next().unwrap_or("").trim().to_string();
            if name.is_empty() {
                return None;
            }
            let backend = name.split(':').next().unwrap_or("").to_string();
            Some(Device {
                name,
                backend,
                vendor,
                model,
                extra,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_formatted_live_list() {
        // Live: scanimage -f '%d\t%v\t%m\t%t%n' (Brother DCP-L2550DN, 2026-11-30)
        let raw = "brother4:bus7;dev4\tBrother\tDCP-L2550DN\tUSB scanner\nv4l:/dev/video0\tNoname\tUVC Camera (046d:0821)\tvirtual device\n";
        let d = parse_formatted_list(raw);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].name, "brother4:bus7;dev4");
        assert_eq!(d[0].backend, "brother4");
        assert_eq!(d[0].match_key(), "brother|dcp-l2550dn");
        assert_eq!(d[0].extra, "USB scanner");
        assert_eq!(d[1].backend, "v4l");
        assert_eq!(d[1].model, "UVC Camera (046d:0821)");
    }

    #[test]
    fn ignores_noise_lines() {
        assert!(parse_formatted_list("\nscanimage: warning\n").is_empty());
    }

    #[test]
    fn match_key_ignores_bus_and_case() {
        let a = Device {
            name: "brother4:bus1;dev3".into(),
            backend: "brother4".into(),
            vendor: "Brother".into(),
            model: "DCP-L2550DN".into(),
            extra: String::new(),
        };
        let b = Device {
            name: "brother4:bus2;dev4".into(),
            backend: "brother4".into(),
            vendor: "brother".into(),
            model: "dcp-l2550dn".into(),
            extra: String::new(),
        };
        assert_eq!(a.match_key(), b.match_key());
    }
}
