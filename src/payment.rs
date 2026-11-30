//! Payment details read from an invoice's text: who gets the money, the IBAN (only one whose
//! check digits add up), the BIC, the amount, the reference and when it is due. And the
//! GiroCode (EPC QR code) a banking app reads them from.
//!
//! What OCR reads can be wrong, so this only offers: the person paying checks it.

use crate::pdf::date_in;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Payment {
    pub payee: Option<String>,
    pub iban: Option<String>,
    pub bic: Option<String>,
    /// In euros with a dot, as the GiroCode wants it: "156.34".
    pub amount: Option<String>,
    pub reference: Option<String>,
    /// yyyy-mm-dd
    pub due: Option<String>,
}

/// Whether an IBAN's check digits add up (ISO 13616: the number taken mod 97 is 1).
pub fn valid_iban(iban: &str) -> bool {
    let iban: String = iban.chars().filter(|c| !c.is_whitespace()).collect();
    if !(15..=34).contains(&iban.len()) || !iban.chars().all(|c| c.is_ascii_alphanumeric()) {
        return false;
    }
    let (head, rest) = iban.split_at(4);
    let mut remainder = 0u32;
    for c in rest.chars().chain(head.chars()) {
        let digits = c.to_digit(36).unwrap_or(0);
        for d in digits.to_string().chars() {
            remainder = (remainder * 10 + d.to_digit(10).unwrap_or(0)) % 97;
        }
    }
    remainder == 1
}

/// The IBANs in a text, written as it usually is (in groups of four or in one).
fn ibans(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut found = Vec::new();
    let mut i = 0;
    while i + 4 <= chars.len() {
        let start = &chars[i..i + 4];
        let begins = start[0].is_ascii_uppercase()
            && start[1].is_ascii_uppercase()
            && start[2].is_ascii_digit()
            && start[3].is_ascii_digit()
            && (i == 0 || !chars[i - 1].is_ascii_alphanumeric());
        if !begins {
            i += 1;
            continue;
        }
        // Gather letters and digits, across single spaces, until something else comes.
        let mut iban = String::new();
        let mut j = i;
        while j < chars.len() && iban.len() < 34 {
            let c = chars[j];
            if c.is_ascii_alphanumeric() {
                iban.push(c);
            } else if !(c == ' ' && j + 1 < chars.len() && chars[j + 1].is_ascii_alphanumeric()) {
                break;
            }
            j += 1;
        }
        // An IBAN followed by more letters and digits (a BIC on the same line): try every
        // length, longest first.
        if let Some(len) = (15..=iban.len())
            .rev()
            .find(|&len| valid_iban(&iban[..len]))
        {
            found.push(iban[..len].to_string());
            i = j;
        } else {
            i += 1;
        }
    }
    found
}

/// The word after the first of `labels` (any case) on a line, up to `max` words.
fn after_label(text: &str, labels: &[&str], max: usize) -> Option<String> {
    for line in text.lines() {
        let lower = line.to_lowercase();
        for label in labels {
            if let Some(at) = lower.find(label) {
                // The lower-cased line has the same length here: labels are ASCII-able words.
                let rest = line.get(at + label.len()..).unwrap_or("");
                let value: Vec<&str> = rest
                    .trim_start_matches(|c: char| c == ':' || c == '.' || c.is_whitespace())
                    .split_whitespace()
                    .take(max)
                    .collect();
                if !value.is_empty() {
                    return Some(value.join(" "));
                }
            }
        }
    }
    None
}

/// An amount as written in German or English ("1.234,56", "156,34", "1,234.56"), in
/// euros with a dot.
fn amount_in(word: &str) -> Option<String> {
    let word = word.trim_matches(|c: char| !c.is_ascii_digit());
    let (whole, cents) = match (word.rfind(','), word.rfind('.')) {
        (Some(c), Some(d)) if c > d => (word[..c].replace('.', ""), &word[c + 1..]),
        (Some(c), Some(d)) if d > c => (word[..d].replace(',', ""), &word[d + 1..]),
        (Some(c), None) => (word[..c].to_string(), &word[c + 1..]),
        (None, Some(d)) => (word[..d].to_string(), &word[d + 1..]),
        _ => return None,
    };
    if cents.len() != 2 || whole.is_empty() || !whole.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if !cents.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let whole: u64 = whole.parse().ok()?;
    Some(format!("{whole}.{cents}"))
}

/// The amount to pay: on the line with the strongest word for it, the last amount there.
fn amount(text: &str) -> Option<String> {
    const WORDS: [&str; 10] = [
        "zahlbetrag",
        "zu zahlen",
        "gesamtbetrag",
        "rechnungsbetrag",
        "endbetrag",
        "amount due",
        "total due",
        "gesamtsumme",
        "summe",
        "total",
    ];
    WORDS.iter().find_map(|word| {
        text.lines()
            .filter(|line| line.to_lowercase().contains(word))
            .find_map(|line| line.split_whitespace().rev().find_map(amount_in))
    })
}

/// When the payment is due: a date after "zahlbar bis", "fällig am" and the like.
fn due(text: &str) -> Option<String> {
    const WORDS: [&str; 6] = [
        "zahlbar bis",
        "fällig am",
        "fällig bis",
        "bis zum",
        "due date",
        "due by",
    ];
    let lower = text.to_lowercase();
    WORDS.iter().find_map(|word| {
        let at = lower.find(word)?;
        // Lower case can shift a text (rarely); then the date is looked for in that.
        let source = if lower.len() == text.len() {
            text
        } else {
            &lower
        };
        let rest: String = source[at + word.len()..].chars().take(40).collect();
        date_in(&rest)
    })
}

/// The payment details in an invoice's text, if there are any: an IBAN or an amount to pay.
pub fn find(text: &str) -> Option<Payment> {
    let iban = ibans(text).into_iter().next();
    let amount = amount(text);
    if iban.is_none() && amount.is_none() {
        return None;
    }
    let payee = after_label(
        text,
        &["kontoinhaber", "empfänger", "zahlungsempfänger", "payee"],
        6,
    )
    .or_else(|| {
        // The sender, on the first line with some letters on it.
        text.lines()
            .map(str::trim)
            .find(|line| line.chars().filter(|c| c.is_alphabetic()).count() >= 4)
            .map(|line| line.chars().take(70).collect())
    });
    let bic = after_label(text, &["bic", "swift"], 1)
        .map(|b| {
            b.trim_matches(|c: char| !c.is_ascii_alphanumeric())
                .to_uppercase()
        })
        .filter(|b| {
            (b.len() == 8 || b.len() == 11) && b.chars().all(|c| c.is_ascii_alphanumeric())
        });
    let reference = after_label(
        text,
        &[
            "verwendungszweck",
            "rechnungsnummer",
            "rechnungs-nr",
            "rechnung nr",
            "invoice number",
            "invoice no",
            "kundennummer",
        ],
        3,
    );
    Some(Payment {
        payee,
        iban: iban.map(|i| group(&i)),
        bic,
        amount,
        reference,
        due: due(text),
    })
}

/// An IBAN in groups of four, as it is printed.
fn group(iban: &str) -> String {
    iban.as_bytes()
        .chunks(4)
        .map(|c| String::from_utf8_lossy(c).into_owned())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The GiroCode's content (EPC069-12, version 002): payee and IBAN are needed, the rest is
/// filled in when known.
pub fn epc_payload(payment: &Payment) -> Option<String> {
    let iban: String = payment.iban.as_deref()?.split_whitespace().collect();
    let payee: String = payment.payee.as_deref()?.chars().take(70).collect();
    let amount = payment
        .amount
        .as_deref()
        .filter(|a| {
            a.parse::<f64>()
                .is_ok_and(|v| (0.01..=999_999_999.99).contains(&v))
        })
        .map(|a| format!("EUR{a}"))
        .unwrap_or_default();
    let reference: String = payment
        .reference
        .as_deref()
        .unwrap_or("")
        .chars()
        .take(140)
        .collect();
    Some(format!(
        "BCD\n002\n1\nSCT\n{}\n{payee}\n{iban}\n{amount}\n\n\n{reference}",
        payment.bic.as_deref().unwrap_or("")
    ))
}

/// The QR code of `payload` as black and white pixels, `scale` pixels per module, with the
/// quiet zone around it that readers need. Error correction M, as the GiroCode asks.
pub fn qr_pixels(payload: &str, scale: usize) -> Option<(usize, Vec<bool>)> {
    let code =
        qrcode::QrCode::with_error_correction_level(payload.as_bytes(), qrcode::EcLevel::M).ok()?;
    let modules = code.width();
    let colors = code.to_colors();
    let quiet = 4;
    let side = (modules + 2 * quiet) * scale;
    let mut dark = vec![false; side * side];
    for (index, color) in colors.iter().enumerate() {
        if *color != qrcode::Color::Dark {
            continue;
        }
        let (mx, my) = (index % modules + quiet, index / modules + quiet);
        for y in my * scale..(my + 1) * scale {
            for x in mx * scale..(mx + 1) * scale {
                dark[y * side + x] = true;
            }
        }
    }
    Some((side, dark))
}

#[cfg(test)]
mod tests {
    use super::*;

    const INVOICE: &str = "Stadtwerke Musterstadt GmbH
Musterstraße 12, 12345 Musterstadt
Musterstadt, den 12.03.2026
Rechnung Nr. 2026-00417
Strom Verbrauch 412 kWh                131,84 EUR
Gesamtbetrag                           156,34 EUR
Bitte überweisen Sie den Betrag zahlbar bis 26.03.2026 auf unser Konto.
IBAN: DE89 3704 0044 0532 0130 00   BIC: COBADEFFXXX
Verwendungszweck: 2026-00417";

    #[test]
    fn iban_check_digits() {
        assert!(valid_iban("DE89 3704 0044 0532 0130 00"));
        assert!(valid_iban("GB29NWBK60161331926819"));
        // One digit misread.
        assert!(!valid_iban("DE89 3704 0044 0532 0130 01"));
        assert!(!valid_iban("DE00"));
    }

    #[test]
    fn an_invoices_payment_details_are_found() {
        let payment = find(INVOICE).expect("details");
        assert_eq!(payment.iban.as_deref(), Some("DE89 3704 0044 0532 0130 00"));
        assert_eq!(payment.bic.as_deref(), Some("COBADEFFXXX"));
        assert_eq!(
            payment.amount.as_deref(),
            Some("156.34"),
            "the total, not a line above"
        );
        assert_eq!(payment.reference.as_deref(), Some("2026-00417"));
        assert_eq!(payment.due.as_deref(), Some("2026-03-26"));
        assert_eq!(
            payment.payee.as_deref(),
            Some("Stadtwerke Musterstadt GmbH")
        );
    }

    #[test]
    fn misread_or_missing_details_are_left_out() {
        // A misread IBAN is no IBAN; a text without amount or IBAN has no payment.
        let misread = INVOICE.replace("0130 00", "0130 08");
        assert_eq!(find(&misread).unwrap().iban, None);
        assert_eq!(find("Sehr geehrte Damen und Herren, vielen Dank."), None);
        assert_eq!(amount_in("1.234,56"), Some("1234.56".into()));
        assert_eq!(amount_in("1,234.56"), Some("1234.56".into()));
        assert_eq!(amount_in("2026-00417"), None);
        assert_eq!(amount_in("12.03.2026"), None);
        // An IBAN written in one, and one followed by a BIC on the same line.
        assert_eq!(
            ibans("IBAN DE89370400440532013000"),
            ["DE89370400440532013000"]
        );
        assert_eq!(
            ibans("DE89 3704 0044 0532 0130 00 COBADEFFXXX"),
            ["DE89370400440532013000"]
        );
    }

    #[test]
    fn the_girocode_says_what_the_invoice_says() {
        let payment = find(INVOICE).unwrap();
        let payload = epc_payload(&payment).unwrap();
        assert_eq!(
            payload,
            "BCD\n002\n1\nSCT\nCOBADEFFXXX\nStadtwerke Musterstadt GmbH\nDE89370400440532013000\nEUR156.34\n\n\n2026-00417"
        );
        // Without an IBAN there is nothing to pay to.
        let none = Payment {
            iban: None,
            ..payment.clone()
        };
        assert_eq!(epc_payload(&none), None);

        // The code reads back as what went in (needs zbarimg; skipped without).
        let (side, dark) = qr_pixels(&payload, 6).unwrap();
        if !crate::pdf::tool_present("zbarimg") {
            return;
        }
        let image = image::GrayImage::from_fn(side as u32, side as u32, |x, y| {
            image::Luma([if dark[y as usize * side + x as usize] {
                0
            } else {
                255
            }])
        });
        let dir = crate::scanner::scan::make_temp_dir().unwrap();
        let file = dir.join("girocode.png");
        image.save(&file).unwrap();
        let out = std::process::Command::new("zbarimg")
            .args(["--raw", "-q"])
            .arg(&file)
            .output()
            .unwrap();
        let read = String::from_utf8_lossy(&out.stdout);
        assert_eq!(read.trim_end_matches('\n'), payload);
        let _ = std::fs::remove_dir_all(dir);
    }
}
