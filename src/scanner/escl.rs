//! Network scanners without a driver: eSCL (AirScan, Mopria), the protocol most network
//! scanners and multifunction printers of the last decade speak. Scanners announce themselves
//! over mDNS (`_uscan._tcp`, `_uscans._tcp` for HTTPS); everything else is HTTP with small XML
//! documents, which goes through `curl`, like updates do.
//!
//! On Linux, SANE's airscan backend covers the same scanners, so this backend is off there by
//! default (`Config::network_scanners`); it spares Windows a driver and macOS a SANE install.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use crate::error::ScanError;
use crate::scanner::backend::names::*;
use crate::scanner::backend::{CancelToken, Device, ScanEvent, ScanRequest, ScannerBackend};
use crate::scanner::options::{
    classify_color_mode, classify_source_value, ColorMode, DeviceOptions, OptionValue, ScanOption,
    SourceKind,
};

/// `Device::backend` of the scanners this backend finds.
pub const BACKEND: &str = "escl";
/// How long scanners get to answer the search.
const SEARCH: Duration = Duration::from_millis(2500);
/// Short requests (capabilities, status, starting a job).
const REQUEST_SECONDS: &str = "15";
/// Fetching a page: the scanner answers once the sheet is through.
const PAGE_SECONDS: &str = "180";
/// A4 in 1/300 inch, when the scanner doesn't say how large its glass is.
const DEFAULT_SIZE: (u32, u32) = (2480, 3508);

/// Asking a scanner that was added by its address whether it is there.
const PROBE_SECONDS: &str = "4";

#[derive(Clone, Debug)]
pub struct EsclBackend {
    /// Look for scanners that announce themselves on the network.
    pub search: bool,
    /// Scanners added by hand, as eSCL addresses (`normalize_address`): for those that
    /// don't announce themselves here, such as one in another part of the network.
    pub addresses: Vec<String>,
}

impl Default for EsclBackend {
    fn default() -> Self {
        Self {
            search: true,
            addresses: Vec::new(),
        }
    }
}

/// A scanner's eSCL address from what someone typed: `192.168.1.20`, `printer.local:8080`
/// or a whole `https://…/eSCL`. `None` if it can't be an address.
pub fn normalize_address(input: &str) -> Option<String> {
    let input = input.trim().trim_end_matches('/');
    if input.is_empty() || input.contains(char::is_whitespace) {
        return None;
    }
    let (scheme, rest) = match input.split_once("://") {
        Some((scheme @ ("http" | "https"), rest)) => (scheme, rest),
        Some(_) => return None,
        None => ("http", input),
    };
    if rest.is_empty() || rest.starts_with('/') {
        return None;
    }
    // Just the host: the usual place of the service.
    let path = if rest.contains('/') { "" } else { "/eSCL" };
    Some(format!("{scheme}://{rest}{path}"))
}

/// The host of an eSCL address, without scheme, port and path.
fn host_of(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let authority = rest.split('/').next().unwrap_or(rest);
    match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(v6),
        None => authority.split(':').next().unwrap_or(authority),
    }
}

/// A scanner as it announced itself: where it is and what it calls itself.
/// `name` is the eSCL address, e.g. `http://192.168.1.20:80/eSCL`.
pub fn device(tls: bool, address: &str, port: u16, root: Option<&str>, ty: Option<&str>) -> Device {
    let scheme = if tls { "https" } else { "http" };
    let host = if address.contains(':') {
        format!("[{address}]") // IPv6
    } else {
        address.to_string()
    };
    let root = root.unwrap_or("eSCL").trim_matches('/');
    // `ty` is "Brother DCP-L2550DN series": the first word is the maker.
    let ty = ty.unwrap_or("").trim();
    let (vendor, model) = ty.split_once(' ').unwrap_or((ty, ""));
    Device {
        name: format!("{scheme}://{host}:{port}/{root}"),
        backend: BACKEND.into(),
        vendor: vendor.to_string(),
        model: model.to_string(),
        extra: address.to_string(),
    }
}

/// The texts of the elements called `name` in `xml`, whatever their namespace prefix
/// (`<scan:ColorMode>`, `<ColorMode>`).
// ponytail: a tag scanner, not an XML parser: enough for eSCL's flat documents. A real parser
// (quick-xml) if a scanner turns up whose answers it misreads.
fn elements<'a>(xml: &'a str, name: &str) -> Vec<&'a str> {
    let mut found = Vec::new();
    let mut rest = xml;
    while let Some(open) = rest.find('<') {
        rest = &rest[open + 1..];
        let Some(close) = rest.find('>') else { break };
        let tag = &rest[..close];
        rest = &rest[close + 1..];
        let tag_name = tag.split_whitespace().next().unwrap_or("");
        if tag.starts_with('/') || tag.ends_with('/') || tag_name.rsplit(':').next() != Some(name) {
            continue;
        }
        let end = format!("</{tag_name}>");
        if let Some(at) = rest.find(&end) {
            found.push(rest[..at].trim());
        }
    }
    found
}

fn first<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    elements(xml, name).into_iter().next()
}

/// What a scanner can do, from its `ScannerCapabilities` document, in the shape the app
/// reads from `scanimage -A`.
pub fn parse_capabilities(xml: &str) -> DeviceOptions {
    let mut sources = Vec::new();
    if first(xml, "Platen").is_some() {
        sources.push(SOURCE_FLATBED.to_string());
    }
    if let Some(adf) = first(xml, "Adf") {
        sources.push(SOURCE_FEEDER.to_string());
        if adf.contains("AdfDuplexInputCaps") || adf.contains("Duplex") {
            sources.push(SOURCE_DUPLEX.to_string());
        }
    }
    if sources.is_empty() {
        sources.push(SOURCE_FLATBED.to_string());
    }

    let mut modes = Vec::new();
    for mode in elements(xml, "ColorMode") {
        let name = match mode {
            "RGB24" | "RGB48" => MODE_COLOR,
            "Grayscale8" | "Grayscale16" => MODE_GRAY,
            "BlackAndWhite1" => MODE_BW,
            _ => continue,
        };
        if !modes.iter().any(|m| m == name) {
            modes.push(name.to_string());
        }
    }
    if modes.is_empty() {
        modes = vec![MODE_COLOR.into(), MODE_GRAY.into()];
    }
    // Color first, as the other backends list them.
    modes.sort_by_key(|m| match classify_color_mode(m) {
        ColorMode::Color => 0,
        ColorMode::Gray => 1,
        _ => 2,
    });

    let mut resolutions: Vec<u32> = elements(xml, "XResolution")
        .iter()
        .filter_map(|r| r.parse().ok())
        .collect();
    resolutions.sort_unstable();
    resolutions.dedup();
    let resolution = if resolutions.is_empty() {
        // A range instead of a list (`XResolutionRange`), or nothing: the usual steps.
        let bound = |name| {
            first(xml, "XResolutionRange")
                .and_then(|range| first(range, name))
                .and_then(|v| v.parse::<f64>().ok())
        };
        OptionValue::Range {
            min: bound("Min").unwrap_or(75.0),
            max: bound("Max").unwrap_or(600.0),
            step: Some(1.0),
            current: Some(300.0),
            integer: true,
            unit: Some("dpi".into()),
        }
    } else {
        let current = if resolutions.contains(&300) {
            300
        } else {
            resolutions[0]
        };
        OptionValue::Choice {
            values: resolutions.iter().map(u32::to_string).collect(),
            current: Some(current.to_string()),
        }
    };

    let option = |name: &str, description: &str, value| ScanOption {
        name: name.into(),
        description: description.into(),
        value,
    };
    DeviceOptions {
        options: vec![
            option(
                SOURCE,
                "Scan source",
                OptionValue::Choice {
                    current: sources.first().cloned(),
                    values: sources,
                },
            ),
            option(
                MODE,
                "Scan mode",
                OptionValue::Choice {
                    current: modes.first().cloned(),
                    values: modes,
                },
            ),
            option(RESOLUTION, "Resolution", resolution),
        ],
        raw: xml.to_string(),
    }
}

/// The largest area the source scans, in 1/300 inch, from the capabilities.
fn scan_area(capabilities: &str, feeder: bool) -> (u32, u32) {
    let section =
        first(capabilities, if feeder { "Adf" } else { "Platen" }).unwrap_or(capabilities);
    let size = |name| first(section, name).and_then(|v| v.parse::<u32>().ok());
    match (size("MaxWidth"), size("MaxHeight")) {
        (Some(w), Some(h)) if w > 0 && h > 0 => (w, h),
        _ => DEFAULT_SIZE,
    }
}

/// The `ScanSettings` document that starts a job.
pub fn scan_settings(request: &ScanRequest, capabilities: &str) -> String {
    let source = match request.source_value.as_deref().map(classify_source_value) {
        Some(SourceKind::AdfDuplex) => SourceKind::AdfDuplex,
        Some(SourceKind::AdfSimplex) => SourceKind::AdfSimplex,
        _ => SourceKind::Flatbed,
    };
    let feeder = source != SourceKind::Flatbed;
    let mode = match request.mode_value.as_deref().map(classify_color_mode) {
        Some(ColorMode::Gray) => "Grayscale8",
        Some(ColorMode::Lineart) => "BlackAndWhite1",
        _ => "RGB24",
    };
    let dpi = request.resolution.unwrap_or(300);
    let (width, height) = scan_area(capabilities, feeder);
    let version = first(capabilities, "Version").unwrap_or("2.0");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<scan:ScanSettings xmlns:scan="http://schemas.hp.com/imaging/escl/2011/05/03" xmlns:pwg="http://www.pwg.org/schemas/2010/12/sm">
<pwg:Version>{version}</pwg:Version>
<pwg:ScanRegions><pwg:ScanRegion>
<pwg:XOffset>0</pwg:XOffset><pwg:YOffset>0</pwg:YOffset>
<pwg:Width>{width}</pwg:Width><pwg:Height>{height}</pwg:Height>
<pwg:ContentRegionUnits>escl:ThreeHundredthsOfInches</pwg:ContentRegionUnits>
</pwg:ScanRegion></pwg:ScanRegions>
<pwg:InputSource>{input}</pwg:InputSource>
<scan:Duplex>{duplex}</scan:Duplex>
<scan:ColorMode>{mode}</scan:ColorMode>
<scan:XResolution>{dpi}</scan:XResolution><scan:YResolution>{dpi}</scan:YResolution>
<pwg:DocumentFormat>image/jpeg</pwg:DocumentFormat>
</scan:ScanSettings>
"#,
        input = if feeder { "Feeder" } else { "Platen" },
        duplex = source == SourceKind::AdfDuplex,
    )
}

/// An answer from the scanner.
struct Response {
    status: u16,
    headers: String,
    body: Vec<u8>,
}

/// One HTTP request through curl. `-k`: scanners sign their own HTTPS certificates.
fn http(method: &str, url: &str, body: Option<&str>, seconds: &str) -> Result<Response, ScanError> {
    http_until(method, url, body, seconds, None)
}

/// Like `http`, but gives up with `Cancelled` as soon as `cancel` is set: fetching a page
/// waits for the sheet, which can take a while.
fn http_until(
    method: &str,
    url: &str,
    body: Option<&str>,
    seconds: &str,
    cancel: Option<&CancelToken>,
) -> Result<Response, ScanError> {
    let dir = crate::scanner::scan::make_temp_dir()?;
    let (headers, out) = (dir.join("headers"), dir.join("body"));
    let mut cmd = crate::command("curl");
    cmd.args(["-sS", "-k", "--max-time", seconds, "-X", method])
        .arg("-D")
        .arg(&headers)
        .arg("-o")
        .arg(&out)
        .args(["-w", "%{http_code}"]);
    if let Some(body) = body {
        let file = dir.join("request");
        std::fs::write(&file, body)?;
        cmd.args(["-H", "Content-Type: text/xml", "--data-binary"])
            .arg(format!("@{}", file.display()));
    }
    cmd.arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let result = cmd.spawn().and_then(|mut child| {
        while child.try_wait()?.is_none() {
            if cancel.is_some_and(CancelToken::is_cancelled) {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        child.wait_with_output().map(Some)
    });
    let response = result.map_err(ScanError::Io).and_then(|output| {
        let Some(output) = output else {
            return Err(ScanError::Cancelled);
        };
        let status = String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse::<u16>()
            .unwrap_or(0);
        if status == 0 {
            // curl couldn't reach the scanner at all.
            return Err(ScanError::DeviceNotFound(
                String::from_utf8_lossy(&output.stderr).trim().to_string(),
            ));
        }
        Ok(Response {
            status,
            headers: std::fs::read_to_string(&headers).unwrap_or_default(),
            body: std::fs::read(&out).unwrap_or_default(),
        })
    });
    let _ = std::fs::remove_dir_all(dir);
    response
}

fn text(response: &Response) -> String {
    String::from_utf8_lossy(&response.body).into_owned()
}

/// Where the job lives, from the `Location` header of the answer that created it. Only its
/// path is used: some scanners put a host name there that this computer can't look up.
fn job_url(base: &str, headers: &str) -> Option<String> {
    let location = headers.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("location").then(|| value.trim())
    })?;
    let path = match location.split_once("://") {
        Some((_, rest)) => &rest[rest.find('/')?..],
        None => location,
    };
    // base is scheme://host:port/eSCL
    let origin_end = base.find("://").map(|i| i + 3)?;
    let origin = match base[origin_end..].find('/') {
        Some(i) => &base[..origin_end + i],
        None => base,
    };
    Some(format!("{origin}{}", path.trim_end_matches('/')))
}

/// What the scanner's status says is wrong with its feeder, if anything.
fn feeder_problem(status_xml: &str) -> Option<ScanError> {
    let state = first(status_xml, "AdfState")?;
    if state.contains("Empty") {
        Some(ScanError::EmptyFeeder)
    } else if state.contains("Jam") || state.contains("Mispick") {
        Some(ScanError::PaperJam)
    } else {
        None
    }
}

impl EsclBackend {
    /// The scanners that announce themselves on the network (mDNS).
    fn announced(&self) -> Result<Vec<Device>, ScanError> {
        let mdns =
            mdns_sd::ServiceDaemon::new().map_err(|e| ScanError::Scanner(format!("mDNS: {e}")))?;
        let searches: Vec<_> = [(false, "_uscan._tcp.local."), (true, "_uscans._tcp.local.")]
            .into_iter()
            .filter_map(|(tls, service)| Some((tls, mdns.browse(service).ok()?)))
            .collect();
        let deadline = Instant::now() + SEARCH;
        let mut devices: Vec<Device> = Vec::new();
        for (tls, found) in &searches {
            while let Ok(event) = found.recv_deadline(deadline) {
                let mdns_sd::ServiceEvent::ServiceResolved(service) = event else {
                    continue;
                };
                let Some(address) = service.get_addresses_v4().into_iter().next() else {
                    continue;
                };
                let new = device(
                    *tls,
                    &address.to_string(),
                    service.get_port(),
                    service.get_property_val_str("rs"),
                    service.get_property_val_str("ty"),
                );
                // A scanner that offers both keeps its plain HTTP entry (searched first).
                if !devices.iter().any(|d| d.extra == new.extra) {
                    devices.push(new);
                }
            }
        }
        let _ = mdns.shutdown();
        Ok(devices)
    }

    fn capabilities(&self, device: &Device) -> Result<String, ScanError> {
        let response = http(
            "GET",
            &format!("{}/ScannerCapabilities", device.name),
            None,
            REQUEST_SECONDS,
        )?;
        if response.status != 200 {
            return Err(ScanError::Scanner(format!(
                "eSCL: HTTP {} for ScannerCapabilities",
                response.status
            )));
        }
        Ok(text(&response))
    }

    fn feeder_status(&self, device: &Device) -> Option<ScanError> {
        let url = format!("{}/ScannerStatus", device.name);
        let response = http("GET", &url, None, REQUEST_SECONDS).ok()?;
        feeder_problem(&text(&response))
    }
}

/// Saves the pages of a job to `dir` as page_<n>.jpg until the scanner has no more.
fn fetch_pages(
    job: &str,
    dir: &Path,
    one: bool,
    cancel: &CancelToken,
    events: &Sender<ScanEvent>,
) -> Result<Vec<PathBuf>, ScanError> {
    let mut pages = Vec::new();
    let mut busy_since: Option<Instant> = None;
    loop {
        if cancel.is_cancelled() {
            return Err(ScanError::Cancelled);
        }
        let response = http_until(
            "GET",
            &format!("{job}/NextDocument"),
            None,
            PAGE_SECONDS,
            Some(cancel),
        )?;
        match response.status {
            200 => {
                busy_since = None;
                let path = dir.join(format!("page_{}.jpg", pages.len() + 1));
                std::fs::write(&path, &response.body)?;
                pages.push(path);
                let _ = events.send(ScanEvent::Page {
                    index: pages.len() - 1,
                });
                let _ = events.send(ScanEvent::Progress(tf!("Page {} scanned…", pages.len())));
                if one {
                    return Ok(pages);
                }
            }
            // No more pages: the job is done.
            404 | 410 => return Ok(pages),
            // Still warming up or feeding: ask again, but not forever.
            503 => {
                let since = *busy_since.get_or_insert_with(Instant::now);
                if since.elapsed() > Duration::from_secs(60) {
                    return Err(ScanError::DeviceBusy("eSCL: HTTP 503".into()));
                }
                std::thread::sleep(Duration::from_millis(700));
            }
            status => {
                return Err(ScanError::Scanner(format!(
                    "eSCL: HTTP {status} for NextDocument"
                )))
            }
        }
    }
}

impl ScannerBackend for EsclBackend {
    fn list_devices(&self) -> Result<Vec<Device>, ScanError> {
        let mut devices = if self.search {
            self.announced()?
        } else {
            Vec::new()
        };
        // Those added by hand, if they answer and the search didn't find them already.
        for address in &self.addresses {
            let host = host_of(address);
            if devices.iter().any(|d| d.extra == host) {
                continue;
            }
            let url = format!("{address}/ScannerCapabilities");
            let Ok(response) = http("GET", &url, None, PROBE_SECONDS) else {
                continue;
            };
            if response.status != 200 {
                continue;
            }
            let capabilities = text(&response);
            let name = first(&capabilities, "MakeAndModel").unwrap_or(host);
            let (vendor, model) = name.split_once(' ').unwrap_or((name, ""));
            devices.push(Device {
                name: address.clone(),
                backend: BACKEND.into(),
                vendor: vendor.to_string(),
                model: model.to_string(),
                extra: host.to_string(),
            });
        }
        Ok(devices)
    }

    fn query_options(&self, device: &Device) -> Result<DeviceOptions, ScanError> {
        Ok(parse_capabilities(&self.capabilities(device)?))
    }

    fn scan(
        &self,
        request: &ScanRequest,
        cancel: CancelToken,
        events: Sender<ScanEvent>,
    ) -> Result<Vec<PathBuf>, ScanError> {
        std::fs::create_dir_all(&request.output_dir)?;
        let device = &request.device;
        let _ = events.send(ScanEvent::Progress(tf!("Opening {}…", device.label())));
        let capabilities = self.capabilities(device)?;
        let feeder = !matches!(
            request.source_value.as_deref().map(classify_source_value),
            Some(SourceKind::Flatbed) | None
        );
        if feeder {
            if let Some(problem) = self.feeder_status(device) {
                return Err(problem);
            }
        }
        let settings = scan_settings(request, &capabilities);
        let created = http(
            "POST",
            &format!("{}/ScanJobs", device.name),
            Some(&settings),
            REQUEST_SECONDS,
        )?;
        let job = match created.status {
            201 => job_url(&device.name, &created.headers)
                .ok_or_else(|| ScanError::Scanner("eSCL: no job location".into()))?,
            503 => return Err(ScanError::DeviceBusy("eSCL: HTTP 503".into())),
            status => {
                // The scanner refused: its status usually says why (feeder empty, jam).
                return Err(self.feeder_status(device).filter(|_| feeder).unwrap_or(
                    ScanError::Scanner(format!("eSCL: HTTP {status} for ScanJobs")),
                ));
            }
        };

        let one = !feeder || !request.batch;
        let pages = fetch_pages(&job, &request.output_dir, one, &cancel, &events);
        // Ends the job on the scanner: after a cancel, an error, or a single page from a stack.
        if pages.is_err() || one {
            let _ = http("DELETE", &job, None, REQUEST_SECONDS);
        }
        let pages = pages?;
        if pages.is_empty() {
            return Err(if feeder {
                ScanError::EmptyFeeder
            } else {
                ScanError::Scanner("eSCL: no image".into())
            });
        }
        let _ = events.send(ScanEvent::Progress(tf!("Done: {} page(s).", pages.len())));
        Ok(pages)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    const CAPABILITIES: &str = include_str!("../../tests/fixtures/escl_capabilities.xml");

    #[test]
    fn announced_scanners_become_devices() {
        let d = device(
            false,
            "192.168.1.20",
            80,
            Some("eSCL"),
            Some("Brother DCP-L2550DN series"),
        );
        assert_eq!(d.name, "http://192.168.1.20:80/eSCL");
        assert_eq!(
            (d.vendor.as_str(), d.model.as_str()),
            ("Brother", "DCP-L2550DN series")
        );
        assert_eq!(d.backend, "escl");
        let d = device(true, "fe80::1", 443, Some("/scan/eSCL/"), None);
        assert_eq!(d.name, "https://[fe80::1]:443/scan/eSCL");
        assert_eq!(
            device(false, "10.0.0.2", 8080, None, None).name,
            "http://10.0.0.2:8080/eSCL"
        );
    }

    /// The search itself: a scanner announced on this computer is found, with its address
    /// and name. Needs multicast on the network, so it runs with the end-to-end tests.
    #[test]
    #[ignore = "needs multicast on the network"]
    fn an_announced_scanner_is_found() {
        let mdns = mdns_sd::ServiceDaemon::new().unwrap();
        let properties = [("ty", "Test MFC-1000 series"), ("rs", "eSCL")];
        let service = mdns_sd::ServiceInfo::new(
            "_uscan._tcp.local.",
            "Papercrab Test Scanner",
            "papercrab-test.local.",
            "",
            8123,
            &properties[..],
        )
        .unwrap()
        .enable_addr_auto();
        mdns.register(service).unwrap();
        let found = EsclBackend::default().list_devices().unwrap();
        let _ = mdns.shutdown();
        let scanner = found
            .iter()
            .find(|d| d.model == "MFC-1000 series")
            .unwrap_or_else(|| panic!("not found among {found:?}"));
        assert_eq!(scanner.vendor, "Test");
        assert!(scanner.name.starts_with("http://"), "{}", scanner.name);
        assert!(scanner.name.ends_with(":8123/eSCL"), "{}", scanner.name);
    }

    #[test]
    fn typed_addresses_become_escl_addresses() {
        assert_eq!(
            normalize_address(" 192.168.1.20 ").as_deref(),
            Some("http://192.168.1.20/eSCL")
        );
        assert_eq!(
            normalize_address("printer.local:8080/").as_deref(),
            Some("http://printer.local:8080/eSCL")
        );
        assert_eq!(
            normalize_address("https://10.0.0.5/scan/eSCL").as_deref(),
            Some("https://10.0.0.5/scan/eSCL")
        );
        assert_eq!(normalize_address(""), None);
        assert_eq!(normalize_address("my scanner"), None);
        assert_eq!(normalize_address("ftp://10.0.0.5"), None);
        assert_eq!(host_of("http://192.168.1.20:8080/eSCL"), "192.168.1.20");
        assert_eq!(host_of("https://[fe80::1]:443/eSCL"), "fe80::1");
    }

    /// A scanner added by its address is listed with the name it gives itself; one that
    /// doesn't answer is left out.
    #[test]
    fn a_scanner_added_by_address_is_listed() {
        if !crate::pdf::tool_present("curl") {
            return;
        }
        let (base, _) = fake_scanner(1);
        let backend = EsclBackend {
            search: false,
            addresses: vec![base.clone(), "http://127.0.0.1:9/eSCL".into()],
        };
        let devices = backend.list_devices().unwrap();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].name, base);
        assert_eq!(
            (devices[0].vendor.as_str(), devices[0].model.as_str()),
            ("Test", "MFC-1000")
        );
        assert_eq!(devices[0].extra, "127.0.0.1");
    }

    #[test]
    fn capabilities_read_like_scanimage_options() {
        let opts = parse_capabilities(CAPABILITIES);
        assert_eq!(
            opts.source_kinds(),
            vec![
                SourceKind::Flatbed,
                SourceKind::AdfSimplex,
                SourceKind::AdfDuplex
            ]
        );
        assert_eq!(
            opts.color_modes(),
            vec![ColorMode::Color, ColorMode::Gray, ColorMode::Lineart]
        );
        assert_eq!(opts.resolutions(), vec![100, 200, 300, 600]);
        assert_eq!(opts.current_resolution(), Some(300));
        assert_eq!(scan_area(CAPABILITIES, false), (2550, 3508));
        assert_eq!(scan_area(CAPABILITIES, true), (2550, 4200));

        // A flatbed that says almost nothing still gets usable options.
        let bare = parse_capabilities("<x:ScannerCapabilities><x:Platen/></x:ScannerCapabilities>");
        assert_eq!(bare.source_kinds(), vec![SourceKind::Flatbed]);
        assert!(bare.resolutions().contains(&300));
    }

    fn request(source: &str, mode: &str, batch: bool, device: Device) -> ScanRequest {
        ScanRequest {
            device,
            source_value: Some(source.into()),
            source_option_name: None,
            mode_value: Some(mode.into()),
            mode_option_name: None,
            resolution: Some(200),
            resolution_option_name: None,
            extra: Vec::new(),
            output_dir: crate::scanner::scan::make_temp_dir().unwrap(),
            batch,
        }
    }

    #[test]
    fn scan_settings_carry_the_choices() {
        let device = device(false, "10.0.0.2", 80, None, None);
        let xml = scan_settings(
            &request(SOURCE_DUPLEX, MODE_GRAY, true, device.clone()),
            CAPABILITIES,
        );
        assert_eq!(first(&xml, "InputSource"), Some("Feeder"));
        assert_eq!(first(&xml, "Duplex"), Some("true"));
        assert_eq!(first(&xml, "ColorMode"), Some("Grayscale8"));
        assert_eq!(first(&xml, "XResolution"), Some("200"));
        assert_eq!(first(&xml, "Height"), Some("4200"));
        assert_eq!(first(&xml, "Version"), Some("2.63"));
        let xml = scan_settings(
            &request(SOURCE_FLATBED, MODE_BW, false, device),
            CAPABILITIES,
        );
        assert_eq!(first(&xml, "InputSource"), Some("Platen"));
        assert_eq!(first(&xml, "Duplex"), Some("false"));
        assert_eq!(first(&xml, "ColorMode"), Some("BlackAndWhite1"));
    }

    #[test]
    fn job_location_keeps_the_scanners_address() {
        let base = "http://192.168.1.20:8080/eSCL";
        let headers =
            "HTTP/1.1 201 Created\r\nLocation: http://printer.local:8080/eSCL/ScanJobs/7\r\n";
        assert_eq!(
            job_url(base, headers).as_deref(),
            Some("http://192.168.1.20:8080/eSCL/ScanJobs/7")
        );
        assert_eq!(
            job_url(base, "location: /eSCL/ScanJobs/abc/\r\n").as_deref(),
            Some("http://192.168.1.20:8080/eSCL/ScanJobs/abc")
        );
        assert_eq!(job_url(base, "Content-Length: 0\r\n"), None);
    }

    #[test]
    fn feeder_states_become_errors() {
        let status = |s| {
            format!("<scan:ScannerStatus><scan:AdfState>{s}</scan:AdfState></scan:ScannerStatus>")
        };
        assert!(matches!(
            feeder_problem(&status("ScannerAdfEmpty")),
            Some(ScanError::EmptyFeeder)
        ));
        assert!(matches!(
            feeder_problem(&status("ScannerAdfJam")),
            Some(ScanError::PaperJam)
        ));
        assert!(feeder_problem(&status("ScannerAdfLoaded")).is_none());
        assert!(feeder_problem("<scan:ScannerStatus/>").is_none());
    }

    /// A stand-in scanner on a local port. It hands out `pages` pages per job; with none, its
    /// feeder is empty and it refuses jobs. Returns its eSCL address and what it was asked.
    fn fake_scanner(pages: usize) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/eSCL", listener.local_addr().unwrap());
        let log = Arc::new(Mutex::new(Vec::new()));
        let seen = log.clone();
        let mut jpeg = Vec::new();
        image::DynamicImage::ImageLuma8(image::GrayImage::from_pixel(60, 80, image::Luma([30])))
            .write_to(
                &mut std::io::Cursor::new(&mut jpeg),
                image::ImageFormat::Jpeg,
            )
            .unwrap();
        std::thread::spawn(move || {
            let mut handed_out = 0;
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request_line = String::new();
                if reader.read_line(&mut request_line).is_err() {
                    continue;
                }
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = v.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0; length];
                let _ = reader.read_exact(&mut body);
                let mut parts = request_line.split_whitespace();
                let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
                seen.lock().unwrap().push(format!(
                    "{method} {path} {}",
                    String::from_utf8_lossy(&body)
                ));
                let adf = if pages == 0 {
                    "ScannerAdfEmpty"
                } else {
                    "ScannerAdfLoaded"
                };
                let (status, extra, payload): (&str, String, Vec<u8>) = match (method, path) {
                    ("GET", "/eSCL/ScannerCapabilities") => ("200 OK", String::new(), CAPABILITIES.into()),
                    ("GET", "/eSCL/ScannerStatus") => (
                        "200 OK",
                        String::new(),
                        format!("<scan:ScannerStatus><scan:AdfState>{adf}</scan:AdfState></scan:ScannerStatus>").into(),
                    ),
                    ("POST", "/eSCL/ScanJobs") if pages > 0 => {
                        handed_out = 0;
                        // A host name this computer can't look up, as some scanners send.
                        ("201 Created", "Location: http://scanner.invalid/eSCL/ScanJobs/1\r\n".into(), Vec::new())
                    }
                    ("POST", "/eSCL/ScanJobs") => ("409 Conflict", String::new(), Vec::new()),
                    ("GET", "/eSCL/ScanJobs/1/NextDocument") if handed_out < pages => {
                        handed_out += 1;
                        ("200 OK", "Content-Type: image/jpeg\r\n".into(), jpeg.clone())
                    }
                    ("DELETE", "/eSCL/ScanJobs/1") => ("200 OK", String::new(), Vec::new()),
                    _ => ("404 Not Found", String::new(), Vec::new()),
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n",
                    payload.len()
                );
                let _ = stream.write_all(&payload);
            }
        });
        (base, log)
    }

    fn fake_device(base: &str) -> Device {
        Device {
            name: base.into(),
            backend: BACKEND.into(),
            vendor: "Test".into(),
            model: "Scanner".into(),
            extra: String::new(),
        }
    }

    /// The whole conversation with a scanner, over real HTTP through curl.
    #[test]
    fn scans_from_a_scanner_on_the_network() {
        if !crate::pdf::tool_present("curl") {
            return;
        }
        let (base, log) = fake_scanner(3);
        let device = fake_device(&base);
        let opts = EsclBackend::default().query_options(&device).unwrap();
        assert!(opts.has_adf());

        // A stack from the feeder: every page, until the scanner has no more.
        let (events, _) = std::sync::mpsc::channel();
        let stack = request(SOURCE_FEEDER, MODE_GRAY, true, device.clone());
        let pages = EsclBackend::default()
            .scan(&stack, CancelToken::new(), events.clone())
            .unwrap();
        assert_eq!(pages.len(), 3);
        let page = image::open(&pages[2]).unwrap();
        assert_eq!((page.width(), page.height()), (60, 80));
        assert!(pages[0].ends_with("page_1.jpg"));
        let _ = std::fs::remove_dir_all(&stack.output_dir);

        // The flatbed: one page, then the job is ended.
        let flat = request(SOURCE_FLATBED, MODE_COLOR, false, device.clone());
        let pages = EsclBackend::default()
            .scan(&flat, CancelToken::new(), events.clone())
            .unwrap();
        assert_eq!(pages.len(), 1);
        let _ = std::fs::remove_dir_all(&flat.output_dir);
        let asked = log.lock().unwrap().join("\n");
        assert!(asked.contains("<pwg:InputSource>Feeder</pwg:InputSource>"));
        assert!(asked.contains("<pwg:InputSource>Platen</pwg:InputSource>"));
        assert!(asked.contains("DELETE /eSCL/ScanJobs/1"));

        // Cancelled before the first page.
        let cancel = CancelToken::new();
        cancel.cancel();
        let cancelled = request(SOURCE_FEEDER, MODE_GRAY, true, device);
        assert!(matches!(
            EsclBackend::default().scan(&cancelled, cancel, events),
            Err(ScanError::Cancelled)
        ));
        let _ = std::fs::remove_dir_all(&cancelled.output_dir);
    }

    #[test]
    fn an_empty_feeder_and_a_missing_scanner_are_told_apart() {
        if !crate::pdf::tool_present("curl") {
            return;
        }
        let (events, _) = std::sync::mpsc::channel();
        let (base, _) = fake_scanner(0);
        let empty = request(SOURCE_FEEDER, MODE_GRAY, true, fake_device(&base));
        assert!(matches!(
            EsclBackend::default().scan(&empty, CancelToken::new(), events.clone()),
            Err(ScanError::EmptyFeeder)
        ));
        let _ = std::fs::remove_dir_all(&empty.output_dir);

        // Nothing listens on port 9 (discard).
        let gone = fake_device("http://127.0.0.1:9/eSCL");
        assert!(matches!(
            EsclBackend::default().query_options(&gone),
            Err(ScanError::DeviceNotFound(_))
        ));
    }
}
