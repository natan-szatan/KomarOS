use std::path::{Path, PathBuf};

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let web = root.join("..").join("..").join("web");
    let branding = root.join("..").join("..").join("assets").join("branding");
    println!("cargo:rerun-if-changed={}", web.display());
    println!("cargo:rerun-if-changed={}", branding.display());
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let fallback = out.join("index.html");
    std::fs::write(
        &fallback,
        b"<!doctype html><meta charset=\"utf-8\"><title>KomarOS</title>\
          <body style=\"background:#090B10;color:#F4F7FA;font-family:system-ui;padding:2rem\">\
          <h1>KomarOS</h1><p>The web interface was not bundled with this build. \
          The API is available at <code>/v1</code> and <code>/openapi.json</code>.</p></body>",
    )
    .unwrap();

    let mut entries: Vec<(String, String, PathBuf)> = vec![];
    collect(&web, &web, "", &mut entries);
    collect(&branding, &branding, "branding", &mut entries);
    if !entries.iter().any(|(p, _, _)| p == "index.html") {
        entries.push(("index.html".into(), "text/html".into(), fallback));
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));

    let mut code = String::from("pub static WEB_ASSETS: &[(&str, &str, &[u8])] = &[\n");
    for (path, mime, file) in &entries {
        code.push_str(&format!(
            "    ({:?}, {:?}, include_bytes!({:?})),\n",
            path,
            mime,
            file.display().to_string()
        ));
    }
    code.push_str("];\n");
    std::fs::write(out.join("web_assets.rs"), code).unwrap();
}

fn collect(base: &Path, dir: &Path, prefix: &str, out: &mut Vec<(String, String, PathBuf)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(base, &path, prefix, out);
            continue;
        }
        let Ok(rel) = path.strip_prefix(base) else {
            continue;
        };
        let rel = rel.to_string_lossy().replace('\\', "/");
        if rel.starts_with('_') || rel.ends_with(".map") {
            continue;
        }
        let url = if prefix.is_empty() {
            rel.clone()
        } else {
            format!("{prefix}/{rel}")
        };
        let mime = match path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .as_deref()
        {
            Some("html") => "text/html; charset=utf-8",
            Some("css") => "text/css; charset=utf-8",
            Some("js") | Some("mjs") => "text/javascript; charset=utf-8",
            Some("svg") => "image/svg+xml",
            Some("png") => "image/png",
            Some("jpg") | Some("jpeg") => "image/jpeg",
            Some("webp") => "image/webp",
            Some("ico") => "image/x-icon",
            Some("json") | Some("toml") => "application/json",
            Some("woff2") => "font/woff2",
            _ => "application/octet-stream",
        };
        out.push((url, mime.into(), path));
    }
}
