import AppKit
import PDFKit
import SwiftRs

/// Extracts plain text from a PDF or a Word/RTF document at `path`, locally.
@_cdecl("extract_document_text")
public func extractDocumentText(path: SRString) -> SRString {
    let url = URL(fileURLWithPath: path.toString())
    switch url.pathExtension.lowercased() {
    case "pdf":
        guard let document = PDFDocument(url: url) else { return json(["ok": false, "error": "unreadable"]) }
        if document.isLocked { return json(["ok": false, "error": "locked"]) }
        return json(["ok": true, "text": document.string ?? ""])
    case "docx", "rtf":
        do {
            let text = try NSAttributedString(url: url, options: [:], documentAttributes: nil).string
            return json(["ok": true, "text": text])
        } catch {
            return json(["ok": false, "error": "unreadable"])
        }
    default:
        return json(["ok": false, "error": "unsupported"])
    }
}
