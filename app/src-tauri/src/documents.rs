//! Local text extraction for attached documents. Only the extracted text is stored and sent; the original file is never modified.
use std::path::Path;

use serde::Deserialize;
use swift_rs::{swift, SRString};
use tauri::State;

use crate::{
    context,
    error::{AppError, AppResult},
    model::{Attachment, AttachmentKind},
    turns::Turns,
};

const MAX_DOCUMENT_BYTES: u64 = 20 * 1024 * 1024;

/// Read as UTF-8 text.
pub const TEXT_EXTENSIONS: &[&str] = &[
    "txt", "md", "markdown", "json", "yaml", "yml", "toml", "csv", "log", "xml", "html", "css", "sql", "sh", "rs", "ts", "tsx",
    "js", "jsx", "mjs", "py", "go", "java", "kt", "swift", "c", "h", "cpp", "hpp", "cs", "rb", "php",
];
/// Extracted by the native library.
pub const RICH_EXTENSIONS: &[&str] = &["pdf", "docx", "rtf"];

swift!(fn extract_document_text(path: &SRString) -> SRString);

#[derive(Deserialize)]
struct Extraction {
    ok: bool,
    text: Option<String>,
    error: Option<String>,
}

fn refuse(path: &Path, reason: &str) -> AppError {
    let name = path.file_name().map_or_else(|| path.to_string_lossy(), |n| n.to_string_lossy());
    AppError::InvalidInput(format!("{name}: {reason}. Nothing was attached."))
}

/// Returns the document's text, or an error that says why it cannot be used.
pub fn extract(path: &Path) -> AppResult<String> {
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase();
    if context::excluded(path, false) {
        return Err(refuse(path, "looks like a secret or lock file"));
    }
    let size = std::fs::metadata(path).map_err(|e| refuse(path, &e.to_string()))?.len();
    if size > MAX_DOCUMENT_BYTES {
        return Err(refuse(path, "is larger than 20 MB"));
    }
    let text = if TEXT_EXTENSIONS.contains(&extension.as_str()) {
        let bytes = std::fs::read(path).map_err(|e| refuse(path, &e.to_string()))?;
        String::from_utf8(bytes).ok().filter(|text| !text.contains('\0')).ok_or_else(|| refuse(path, "is not UTF-8 text"))?
    } else if RICH_EXTENSIONS.contains(&extension.as_str()) {
        let raw = unsafe { extract_document_text(&SRString::from(path.to_string_lossy().as_ref())) }.to_string();
        let extraction: Extraction = serde_json::from_str(&raw).map_err(|e| refuse(path, &e.to_string()))?;
        match (extraction.ok, extraction.error.as_deref()) {
            (true, _) => extraction.text.unwrap_or_default(),
            (false, Some("locked")) => return Err(refuse(path, "is password-protected")),
            (false, _) => return Err(refuse(path, "could not be read")),
        }
    } else {
        return Err(refuse(path, "is not a supported type (text, Markdown, JSON, YAML, code, PDF, DOCX or RTF)"));
    };
    if text.trim().is_empty() {
        return Err(refuse(path, "has no readable text (scanned PDFs need OCR, which this app does not do)"));
    }
    Ok(text)
}

/// Extracts `path` and keeps it as an unsent draft of `conversation_id`.
#[tauri::command]
#[specta::specta]
pub async fn attach_document(turns: State<'_, Turns>, conversation_id: String, path: String) -> AppResult<Attachment> {
    turns.store().conversation(&conversation_id).await?;
    let text = {
        let path = path.clone();
        tauri::async_runtime::spawn_blocking(move || extract(Path::new(&path))).await.map_err(|e| AppError::InvalidInput(e.to_string()))??
    };
    turns.store().add_attachment(&conversation_id, AttachmentKind::Document, &path, (0, 0), Some(&text)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("documents-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn text_files_are_read_and_unusable_files_are_refused_with_a_reason() {
        assert_eq!(extract(&write("notes.md", b"# Notes\nship it\n")).unwrap(), "# Notes\nship it\n");
        let refusals = [
            (write(".env", b"KEY=sk-fake"), "secret"),
            (write("image.bin", b"\x00\x01"), "not a supported type"),
            (write("binary.txt", b"a\x00b"), "not UTF-8"),
            (write("empty.txt", b"  \n"), "no readable text"),
            (write("broken.pdf", b"not a pdf"), "could not be read"),
        ];
        for (path, reason) in refusals {
            let error = extract(&path).unwrap_err().to_string();
            assert!(error.contains(reason), "{error}");
        }
    }

    #[test]
    fn pdf_text_is_extracted_natively() {
        let source = write("memo.txt", b"The synthetic codeword is KESTREL-17.\n");
        let output = std::process::Command::new("/usr/sbin/cupsfilter").arg(&source).stderr(std::process::Stdio::null()).output().unwrap();
        let pdf = write("memo.pdf", &output.stdout);
        assert!(extract(&pdf).unwrap().contains("KESTREL-17"));
    }

    #[test]
    fn docx_text_is_extracted_natively() {
        let source = write("memo.txt", b"The synthetic codeword is WREN-5.\n");
        let docx = source.with_extension("docx");
        let converted = std::process::Command::new("/usr/bin/textutil").args(["-convert", "docx", "-output"]).arg(&docx).arg(&source).status().unwrap();
        assert!(converted.success());
        assert!(extract(&docx).unwrap().contains("WREN-5"));
    }

    #[test]
    fn rtf_text_is_extracted_natively() {
        let rtf = br"{\rtf1\ansi{\fonttbl\f0 Helvetica;}\f0 The synthetic codeword is HERON-42.}";
        assert!(extract(&write("memo.rtf", rtf)).unwrap().contains("HERON-42"));
    }
}
