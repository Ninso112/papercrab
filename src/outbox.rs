//! Handing a finished PDF to other programs: the printer (CUPS, through `lp`) and the mail
//! program (through `xdg-email` on Linux, Mail on macOS).

use std::path::{Path, PathBuf};
use std::process::Command;

/// Printing needs CUPS, which Linux and macOS have; Windows prints differently.
pub const CAN_PRINT: bool = !cfg!(windows);

/// The printers CUPS knows, and which of them is the default.
pub fn printers() -> (Vec<String>, Option<String>) {
    let run = |args: &[&str]| {
        crate::command("lpstat")
            .args(args)
            .output()
            .ok()
            .filter(|out| out.status.success())
            .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
            .unwrap_or_default()
    };
    (parse_printers(&run(&["-e"])), parse_default(&run(&["-d"])))
}

/// `lpstat -e`: one printer per line.
fn parse_printers(output: &str) -> Vec<String> {
    output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

/// `lpstat -d`: "system default destination: <name>", or "no system default destination".
fn parse_default(output: &str) -> Option<String> {
    let (_, name) = output.trim().split_once(": ")?;
    (!name.is_empty()).then(|| name.to_string())
}

/// The `lp` arguments for printing `pdf`: on `printer` (the default when none), `copies`
/// times, each page fit to the paper, several copies sorted as whole sets.
fn print_args(pdf: &Path, printer: Option<&str>, copies: u32) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(printer) = printer {
        args.extend(["-d".into(), printer.to_string()]);
    }
    args.extend([
        "-n".into(),
        copies.max(1).to_string(),
        "-o".into(),
        "fit-to-page".into(),
        "-o".into(),
        "collate=true".into(),
        "-t".into(),
        "Papercrab".into(),
        "--".into(),
        pdf.display().to_string(),
    ]);
    args
}

/// Sends `pdf` to the printer. CUPS copies the file into its queue, so it can go right after.
pub fn print(pdf: &Path, printer: Option<&str>, copies: u32) -> Result<(), String> {
    let out = crate::command("lp")
        .args(print_args(pdf, printer, copies))
        .output()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => {
                crate::i18n::t("Printing needs CUPS (the lp command).").to_string()
            }
            _ => e.to_string(),
        })?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "lp: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// Opens a new message in the mail program with `files` attached. On Windows, where no
/// program can be told that, the folder opens with the file selected, to drag into a message.
/// The files have to stay until the message is sent.
pub fn email(files: &[PathBuf], subject: &str) -> Result<(), String> {
    let mut cmd = mail_command(files, subject);
    let program = cmd.get_program().to_string_lossy().into_owned();
    cmd.spawn().map(|_| ()).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => format!(
            "{program}: {}",
            crate::i18n::t("not installed; it opens the mail program.")
        ),
        _ => e.to_string(),
    })
}

fn mail_command(files: &[PathBuf], subject: &str) -> Command {
    if cfg!(windows) {
        let mut cmd = crate::command("explorer");
        if let Some(first) = files.first() {
            cmd.arg(format!("/select,{}", first.display()));
        }
        cmd
    } else if cfg!(target_os = "macos") {
        // Mail opens a new message with what it is given.
        let mut cmd = crate::command("open");
        cmd.args(["-a", "Mail"]).args(files);
        cmd
    } else {
        let mut cmd = crate::command("xdg-email");
        cmd.args(["--utf8", "--subject", subject]);
        for file in files {
            cmd.arg("--attach").arg(file);
        }
        cmd
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn printers_are_read_from_cups() {
        assert_eq!(
            parse_printers("Brother_DCP-L2550DN\nOffice_Laser\n\n"),
            vec!["Brother_DCP-L2550DN", "Office_Laser"]
        );
        assert!(parse_printers("").is_empty());
        assert_eq!(
            parse_default("system default destination: Brother_DCP-L2550DN\n").as_deref(),
            Some("Brother_DCP-L2550DN")
        );
        assert_eq!(parse_default("no system default destination\n"), None);
        assert_eq!(parse_default(""), None);
    }

    #[test]
    fn print_jobs_go_to_the_chosen_printer() {
        let pdf = Path::new("/tmp/scan with space.pdf");
        assert_eq!(
            print_args(pdf, Some("Office_Laser"), 3),
            [
                "-d",
                "Office_Laser",
                "-n",
                "3",
                "-o",
                "fit-to-page",
                "-o",
                "collate=true",
                "-t",
                "Papercrab",
                "--",
                "/tmp/scan with space.pdf"
            ]
        );
        // The default printer, and at least one copy.
        let args = print_args(pdf, None, 0);
        assert!(!args.contains(&"-d".to_string()));
        assert_eq!(args[..2], ["-n", "1"]);
    }

    #[test]
    fn the_mail_program_gets_every_file() {
        let files = [PathBuf::from("/tmp/a.pdf"), PathBuf::from("/tmp/b.pdf")];
        let cmd = mail_command(&files, "Scan 2026-03-12");
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        if cfg!(target_os = "linux") {
            assert_eq!(cmd.get_program(), "xdg-email");
            assert_eq!(
                args,
                [
                    "--utf8",
                    "--subject",
                    "Scan 2026-03-12",
                    "--attach",
                    "/tmp/a.pdf",
                    "--attach",
                    "/tmp/b.pdf"
                ]
            );
        } else if cfg!(target_os = "macos") {
            assert_eq!(args, ["-a", "Mail", "/tmp/a.pdf", "/tmp/b.pdf"]);
        }
    }
}
