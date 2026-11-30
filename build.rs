// Embeds the app icon into the Windows executable (Explorer, taskbar, shortcuts), and lists
// the language files (locales/<code>.toml) for src/i18n.rs.
fn main() {
    println!("cargo:rerun-if-changed=assets/logo/papercrab.ico");
    locales();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/logo/papercrab.ico")
            .compile()
            .expect("failed to embed the Windows icon");
    }
}

// `const LOCALES: &[(&str, &str)]`: the code (the file's name) and content of every language
// file, so adding a language is adding a file.
fn locales() {
    let dir = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("locales");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .map(|rd| rd.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    files.retain(|p| p.extension().is_some_and(|x| x == "toml"));
    files.sort();
    let mut out = String::from("const LOCALES: &[(&str, &str)] = &[\n");
    for file in files {
        println!("cargo:rerun-if-changed={}", file.display());
        let code = file.file_stem().unwrap().to_string_lossy();
        out += &format!(
            "    ({code:?}, include_str!({:?})),\n",
            file.display().to_string()
        );
    }
    out += "];\n";
    let target = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("locales.rs");
    std::fs::write(target, out).unwrap();
}
