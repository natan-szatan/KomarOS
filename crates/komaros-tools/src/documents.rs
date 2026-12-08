use std::io::Read;
use std::path::Path;

use komaros_core::error::{KomarError, Result};
use serde::{Deserialize, Serialize};

const MAX_TEXT_BYTES: usize = 8 * 1024 * 1024;
const MAX_ARCHIVE_UNCOMPRESSED: u64 = 512 * 1024 * 1024;
const MAX_ARCHIVE_ENTRIES: usize = 20_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractedDocument {
    pub name: String,
    pub mime: String,
    pub text: String,
    pub truncated: bool,
    pub warnings: Vec<String>,
}

/// Map a file name to a MIME type. This is a display hint; content is validated
/// separately by each extractor.
pub fn detect_mime(name: &str) -> &'static str {
    let ext = Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "txt" | "log" => "text/plain",
        "md" | "markdown" => "text/markdown",
        "json" => "application/json",
        "xml" => "application/xml",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        "pdf" => "application/pdf",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "zip" => "application/zip",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "rs" => "text/x-rust",
        "py" => "text/x-python",
        "js" => "text/javascript",
        "ts" => "text/typescript",
        "c" | "h" | "cpp" => "text/x-c",
        "asm" | "s" => "text/x-asm",
        "sh" => "text/x-shellscript",
        _ => "application/octet-stream",
    }
}

pub fn is_text_mime(mime: &str) -> bool {
    mime.starts_with("text/")
        || matches!(
            mime,
            "application/json" | "application/xml" | "application/javascript"
        )
}

/// Extract text from a supported file. Binary formats that need external tools
/// say so instead of returning garbage.
pub fn extract(path: &Path, max_bytes: usize) -> Result<ExtractedDocument> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".into());
    let mime = detect_mime(&name);
    let meta = std::fs::metadata(path)?;
    if meta.len() > MAX_TEXT_BYTES as u64 && is_text_mime(mime) {
        return Err(KomarError::BadRequest(format!(
            "{} is {} bytes; text extraction is limited to {} bytes",
            name,
            meta.len(),
            MAX_TEXT_BYTES
        )));
    }
    let limit = max_bytes.clamp(256, MAX_TEXT_BYTES);

    match mime {
        "application/pdf" => extract_pdf(path, &name, limit),
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => {
            extract_docx(path, &name, limit)
        }
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => {
            extract_xlsx(path, &name, limit)
        }
        "application/zip" => list_zip(path, &name),
        "text/html" | "text/htm" => {
            let raw = read_limited(path, limit)?;
            Ok(ExtractedDocument {
                name,
                mime: mime.into(),
                text: html_to_text(&raw),
                truncated: raw.len() >= limit,
                warnings: vec![],
            })
        }
        m if is_text_mime(m) => {
            let raw = read_limited(path, limit)?;
            Ok(ExtractedDocument {
                name,
                mime: mime.into(),
                text: raw.clone(),
                truncated: raw.len() >= limit,
                warnings: vec![],
            })
        }
        _ => Err(KomarError::Unsupported(format!(
            "cannot extract text from {mime}; supported: text, markdown, json, xml, csv, html, pdf (pdftotext), docx, xlsx, zip"
        ))),
    }
}

fn read_limited(path: &Path, limit: usize) -> Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut buf = vec![0u8; limit];
    let n = file.read(&mut buf)?;
    buf.truncate(n);
    Ok(String::from_utf8_lossy(&buf).to_string())
}

fn extract_pdf(path: &Path, name: &str, limit: usize) -> Result<ExtractedDocument> {
    if crate::util::which("pdftotext").is_none() {
        return Err(KomarError::Unsupported(
            "PDF extraction needs pdftotext (poppler-utils). Install it or convert the document."
                .into(),
        ));
    }
    let out = crate::util::run_command(
        "pdftotext",
        &["-layout", &path.display().to_string(), "-"],
        std::time::Duration::from_secs(60),
    );
    if !out.success {
        return Err(KomarError::BadRequest(format!(
            "pdftotext failed: {}",
            crate::util::truncate(&out.stderr, 300)
        )));
    }
    let mut text = out.stdout;
    let truncated = text.len() > limit;
    if truncated {
        text.truncate(limit);
    }
    Ok(ExtractedDocument {
        name: name.into(),
        mime: "application/pdf".into(),
        text,
        truncated,
        warnings: vec![],
    })
}

fn open_zip(path: &Path) -> Result<zip::ZipArchive<std::fs::File>> {
    let file = std::fs::File::open(path)?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| KomarError::BadRequest(format!("invalid zip: {e}")))?;
    if archive.len() > MAX_ARCHIVE_ENTRIES {
        return Err(KomarError::BadRequest(format!(
            "archive has {} entries; limit is {MAX_ARCHIVE_ENTRIES}",
            archive.len()
        )));
    }
    let total: u64 = {
        let names: Vec<String> = archive.file_names().map(str::to_string).collect();
        names
            .iter()
            .filter_map(|n| archive.by_name(n).ok().map(|f| f.size()))
            .sum()
    };
    if total > MAX_ARCHIVE_UNCOMPRESSED {
        return Err(KomarError::BadRequest(
            "archive expands beyond the configured safety limit (possible zip bomb)".into(),
        ));
    }
    Ok(archive)
}

fn extract_docx(path: &Path, name: &str, limit: usize) -> Result<ExtractedDocument> {
    let mut archive = open_zip(path)?;
    let mut xml = String::new();
    archive
        .by_name("word/document.xml")
        .map_err(|_| KomarError::BadRequest("not a DOCX file: word/document.xml missing".into()))?
        .read_to_string(&mut xml)?;
    let text = html_to_text(&xml.replace("</w:p>", "\n"));
    let mut text = text;
    let truncated = text.len() > limit;
    if truncated {
        text.truncate(limit);
    }
    Ok(ExtractedDocument {
        name: name.into(),
        mime: detect_mime(name).into(),
        text,
        truncated,
        warnings: vec![],
    })
}

fn extract_xlsx(path: &Path, name: &str, limit: usize) -> Result<ExtractedDocument> {
    let mut archive = open_zip(path)?;
    let mut shared = String::new();
    if archive.by_name("xl/sharedStrings.xml").is_ok() {
        if let Ok(mut entry) = archive.by_name("xl/sharedStrings.xml") {
            entry.read_to_string(&mut shared)?;
        }
    }
    let strings: Vec<String> = shared.split("<si>").skip(1).map(html_to_text).collect();
    let mut sheet = String::new();
    let names: Vec<String> = archive.file_names().map(str::to_string).collect();
    let sheet_name = names
        .into_iter()
        .find(|n| n.starts_with("xl/worksheets/sheet") && n.ends_with(".xml"));
    if let Some(sheet_name) = sheet_name {
        if let Ok(mut entry) = archive.by_name(&sheet_name) {
            entry.read_to_string(&mut sheet)?;
        }
    }
    let mut out = String::new();
    for row in sheet.split("<row") {
        let mut cells = vec![];
        for cell in row.split("<c").skip(1) {
            let is_string = cell.contains("t=\"s\"");
            let value = html_to_text(cell);
            if is_string {
                if let Ok(index) = value.trim().parse::<usize>() {
                    if let Some(s) = strings.get(index) {
                        cells.push(s.trim().to_string());
                        continue;
                    }
                }
            }
            if !value.trim().is_empty() {
                cells.push(value.trim().to_string());
            }
        }
        if !cells.is_empty() {
            out.push_str(&cells.join("\t"));
            out.push('\n');
        }
    }
    let truncated = out.len() > limit;
    if truncated {
        out.truncate(limit);
    }
    Ok(ExtractedDocument {
        name: name.into(),
        mime: detect_mime(name).into(),
        text: out,
        truncated,
        warnings: vec!["sheet values are tab-separated; formulas are not evaluated".into()],
    })
}

/// Archives are listed, never silently unpacked into the model context.
fn list_zip(path: &Path, name: &str) -> Result<ExtractedDocument> {
    let archive = open_zip(path)?;
    let mut out = format!("Archive contents ({} entries):\n", archive.len());
    for entry in archive.file_names().take(2000) {
        out.push_str(entry);
        out.push('\n');
    }
    Ok(ExtractedDocument {
        name: name.into(),
        mime: "application/zip".into(),
        text: out,
        truncated: archive.len() > 2000,
        warnings: vec!["archive listing only; extraction requires an explicit request".into()],
    })
}

/// Turn HTML or WordprocessingML into readable text without external crates.
pub fn html_to_text(input: &str) -> String {
    use std::sync::OnceLock;
    static SCRIPT: OnceLock<regex::Regex> = OnceLock::new();
    static STYLE: OnceLock<regex::Regex> = OnceLock::new();
    static HEAD: OnceLock<regex::Regex> = OnceLock::new();
    static TAGS: OnceLock<regex::Regex> = OnceLock::new();
    let script =
        SCRIPT.get_or_init(|| regex::Regex::new(r"(?is)<script\b[^>]*>.*?</script\s*>").unwrap());
    let style =
        STYLE.get_or_init(|| regex::Regex::new(r"(?is)<style\b[^>]*>.*?</style\s*>").unwrap());
    let head = HEAD.get_or_init(|| regex::Regex::new(r"(?is)<head\b[^>]*>.*?</head\s*>").unwrap());
    let tags = TAGS.get_or_init(|| regex::Regex::new(r"(?s)<[^>]*>").unwrap());
    let stripped = script.replace_all(input, " ");
    let stripped = style.replace_all(&stripped, " ");
    let stripped = head.replace_all(&stripped, " ");
    let stripped = tags.replace_all(&stripped, " ");
    let decoded = decode_entities(&stripped);
    decoded
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn decode_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        rest = &rest[pos..];
        let Some(end) = rest.find(';').filter(|e| *e <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" => Some('\''),
            "nbsp" => Some(' '),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                u32::from_str_radix(&entity[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
            }
            _ if entity.starts_with('#') => {
                entity[1..].parse::<u32>().ok().and_then(char::from_u32)
            }
            _ => None,
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn mime_detection() {
        assert_eq!(detect_mime("a.rs"), "text/x-rust");
        assert_eq!(detect_mime("photo.PNG"), "image/png");
        assert_eq!(detect_mime("noext"), "application/octet-stream");
    }

    #[test]
    fn html_to_text_strips_markup_and_scripts() {
        let html = "<html><head><style>body{}</style><script>alert('x')</script></head>\
                    <body><h1>Title</h1><p>Hello &amp; welcome&nbsp;here</p></body></html>";
        let text = html_to_text(html);
        assert!(text.contains("Title"));
        assert!(text.contains("Hello & welcome here"));
        assert!(!text.contains("alert"));
        assert!(!text.contains("<p>"));
    }

    #[test]
    fn text_file_extraction_is_limited() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("note.md");
        std::fs::write(&path, "a".repeat(5000)).unwrap();
        let doc = extract(&path, 1000).unwrap();
        assert_eq!(doc.text.len(), 1000);
        assert!(doc.truncated);
        assert_eq!(doc.mime, "text/markdown");
    }

    #[test]
    fn docx_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.docx");
        {
            let f = std::fs::File::create(&path).unwrap();
            let mut zip = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            zip.start_file("word/document.xml", opts).unwrap();
            zip.write_all(b"<w:document><w:body><w:p><w:r><w:t>Hello DOCX</w:t></w:r></w:p></w:body></w:document>")
                .unwrap();
            zip.finish().unwrap();
        }
        let doc = extract(&path, 4096).unwrap();
        assert!(doc.text.contains("Hello DOCX"));
    }

    #[test]
    fn zip_is_listed_not_unpacked() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.zip");
        {
            let f = std::fs::File::create(&path).unwrap();
            let mut zip = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            zip.start_file("hello.txt", opts).unwrap();
            zip.write_all(b"hi").unwrap();
            zip.finish().unwrap();
        }
        let doc = extract(&path, 4096).unwrap();
        assert!(doc.text.contains("hello.txt"));
        assert!(doc.warnings.iter().any(|w| w.contains("listing only")));
    }

    #[test]
    fn unsupported_binary_is_explicit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.bin");
        std::fs::write(&path, b"\x00\x01").unwrap();
        assert!(matches!(
            extract(&path, 100),
            Err(KomarError::Unsupported(_))
        ));
    }

    #[test]
    fn entities_decode() {
        assert_eq!(decode_entities("a &lt; b &#65; &#x42;"), "a < b A B");
    }
}
