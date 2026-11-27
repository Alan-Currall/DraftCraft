//! Host system clipboard integration (macOS pasteboard).
//!
//! - Read: recognise AutoCAD LT's public pasteboard types and DWG/DXF/text payloads, returning
//!   a SystemPaste offer to the engine on demand. File-URL and filenames types are followed to
//!   the `.dwg`/`.dxf` they name when that file looks like a drawing.
//! - Write: when the in-app clipboard updates, write a temporary WBLOCK-like DWG (as AutoCAD
//!   COPYCLIP does) and publish only a file URL / filenames type pointing at it. Plain text is
//!   only the visible TEXT/MTEXT contents, never DXF: AutoCAD LT pastes ASCII text as MText.
//!   We never publish `com.autodesk.autocad.drawing`: that name is LT's private native format,
//!   and raw DWG bytes under it have crashed AutoCAD LT for Mac. The read path still accepts
//!   that type when another app offers it.
//!
//! Clean-room: type names and the temp-DWG + file-URL shape come from public Autodesk docs and
//! forums, Apple pasteboard documentation, and from inspecting the public pasteboard types
//! present when a CAD application copies. No Autodesk code is used.

use std::path::{Path, PathBuf};

// Shared helpers for selection logic, testable headlessly.
#[cfg(any(test, target_os = "macos"))]
fn sp_looks_like_dwg(bytes: &[u8]) -> bool {
    bytes.len() >= 4 && &bytes[0..2] == b"AC"
}

#[cfg(any(test, target_os = "macos"))]
fn sp_looks_like_dxf(bytes: &[u8]) -> bool {
    if bytes.starts_with(b"AutoCAD Binary DXF") {
        return true;
    }
    let Ok(s) = std::str::from_utf8(bytes) else {
        return false;
    };
    let n = s.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
    let mut lines = n.lines();
    let first = lines.next().map(str::trim);
    let second = lines.next().map(str::trim);
    first == Some("0") && second == Some("SECTION")
}

#[cfg(any(test, target_os = "macos"))]
fn sp_is_cad_drawing_type(name: &str) -> bool {
    let n = name.trim().to_ascii_lowercase();
    n == "com.autodesk.autocad.drawing"
        || n.starts_with("autocad.r")
        || n == "cf_idrop.dwg"
        || n == "embedded object"
        || n == "embed source"
        || n == "native"
}

#[cfg(any(test, target_os = "macos"))]
fn sp_is_file_type(name: &str) -> bool {
    let n = name.trim().to_ascii_lowercase();
    n == "public.file-url"
        || n == "nspasteboardtypefileurl"
        || n == "nsfilenamespboardtype"
        || n == "nspasteboardtypeurl"
        || n == "apple url pasteboard type"
        || n.contains("fileurl")
        || n.contains("filenames")
}

#[cfg(any(test, target_os = "macos"))]
fn sp_is_text_type(name: &str) -> bool {
    let n = name.trim().to_ascii_lowercase();
    n == "public.utf8-plain-text" || n == "nspasteboardtypestring" || n == "nspasteboardtypertf" || n == "public.rtf"
}

#[cfg(any(test, target_os = "macos"))]
fn sp_is_cad_path(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "dwg" | "dxf"))
}

/// Percent-decode a path or file URL (no extra crate).
#[cfg(any(test, target_os = "macos"))]
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(b) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""), 16) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

#[cfg(any(test, target_os = "macos"))]
fn path_from_url_or_path(s: &str) -> Option<PathBuf> {
    let s = s.trim().trim_end_matches('\0');
    if s.is_empty() {
        return None;
    }
    if let Some(rest) = s.strip_prefix("file:") {
        // file:///path or file://localhost/path
        let rest = rest.trim_start_matches("//localhost").trim_start_matches("//");
        let decoded = percent_decode(rest);
        let path = PathBuf::from(&decoded);
        return path.is_absolute().then_some(path);
    }
    if s.starts_with('/') {
        return Some(PathBuf::from(s));
    }
    None
}

/// Paths named by a file-URL or filenames pasteboard item (URL / path text, or a tiny XML plist).
#[cfg(any(test, target_os = "macos"))]
fn paths_from_item(name: &str, bytes: &[u8]) -> Vec<PathBuf> {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim_end_matches('\0');
    let mut out = Vec::new();
    if let Some(p) = path_from_url_or_path(text) {
        out.push(p);
    }
    if sp_is_file_type(name) || text.contains("<plist") || text.contains("<string>") {
        for cap in text.split("<string>").skip(1) {
            if let Some(inner) = cap.split("</string>").next() {
                if let Some(p) = path_from_url_or_path(inner.trim()) {
                    if !out.contains(&p) {
                        out.push(p);
                    }
                }
            }
        }
    }
    out
}

/// If this item names a CAD file on disk, return that file's bytes.
#[cfg(any(test, target_os = "macos"))]
fn follow_cad_path(name: &str, bytes: &[u8]) -> Option<Vec<u8>> {
    if !sp_is_file_type(name) && !String::from_utf8_lossy(bytes).trim_start().starts_with("file:") {
        return None;
    }
    for path in paths_from_item(name, bytes) {
        if !sp_is_cad_path(&path) {
            continue;
        }
        let Ok(file) = std::fs::read(&path) else { continue };
        if sp_looks_like_dwg(&file) || sp_looks_like_dxf(&file) {
            return Some(file);
        }
    }
    None
}

#[cfg(any(test, target_os = "macos"))]
fn resolve_items(items: &[(String, Vec<u8>)]) -> Vec<(String, Vec<u8>)> {
    items
        .iter()
        .map(|(name, bytes)| match follow_cad_path(name, bytes) {
            Some(file) => (name.clone(), file),
            None => (name.clone(), bytes.clone()),
        })
        .collect()
}

#[cfg(any(test, target_os = "macos"))]
fn choose_system_paste(items: &[(String, Vec<u8>)]) -> Option<draftcraft_engine::cmd::clipboard::SystemPaste> {
    use draftcraft_engine::cmd::clipboard::SystemPaste;
    let items = resolve_items(items);
    for (name, bytes) in &items {
        if sp_is_cad_drawing_type(name) || sp_is_file_type(name) {
            if sp_looks_like_dwg(bytes) {
                return Some(SystemPaste::Drawing { bytes: bytes.clone(), name: "clipboard.dwg".into() });
            }
            if sp_looks_like_dxf(bytes) {
                return Some(SystemPaste::Drawing { bytes: bytes.clone(), name: "clipboard.dxf".into() });
            }
        }
    }
    for (_, bytes) in &items {
        if sp_looks_like_dwg(bytes) {
            return Some(SystemPaste::Drawing { bytes: bytes.clone(), name: "clipboard.dwg".into() });
        }
    }
    for (_, bytes) in &items {
        if sp_looks_like_dxf(bytes) {
            return Some(SystemPaste::Drawing { bytes: bytes.clone(), name: "clipboard.dxf".into() });
        }
    }
    for (name, bytes) in &items {
        if sp_is_text_type(name) {
            if let Ok(s) = String::from_utf8(bytes.clone()) {
                return Some(SystemPaste::Text(s));
            }
        }
    }
    for (_, bytes) in &items {
        if let Ok(s) = String::from_utf8(bytes.clone()) {
            return Some(SystemPaste::Text(s));
        }
    }
    None
}

#[cfg(target_os = "macos")]
mod mac {
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU32, Ordering};

    use draftcraft_engine::cmd::clipboard::{SystemPaste, system_drawing, system_plain_text};
    use objc2_app_kit::NSPasteboard;
    use objc2_foundation::{NSArray, NSData, NSString, NSURL};

    struct Cache {
        change: isize,
        value: Option<SystemPaste>,
    }
    static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
    static LAST_PUBLISHED: Mutex<Option<u64>> = Mutex::new(None);
    static TEMP_DWG: Mutex<Option<PathBuf>> = Mutex::new(None);
    static TEMP_SEQ: AtomicU32 = AtomicU32::new(1);

    pub fn install() {
        draftcraft_engine::cmd::clipboard::set_system_paste(read_general);
    }

    fn read_general() -> Option<SystemPaste> {
        inspect(&NSPasteboard::generalPasteboard())
    }

    fn inspect(pb: &NSPasteboard) -> Option<SystemPaste> {
        let change = pb.changeCount();
        if let Ok(guard) = CACHE.lock()
            && let Some(c) = guard.as_ref()
            && c.change == change
        {
            return c.value.clone();
        }
        let types = pb.types()?;
        let mut items: Vec<(String, Vec<u8>)> = Vec::new();
        for typ in types.iter() {
            let name = typ.to_string();
            let mut bytes = pb.dataForType(&typ).map(|d| d.to_vec()).unwrap_or_default();
            if bytes.is_empty() {
                if let Some(s) = pb.stringForType(&typ) {
                    bytes = s.to_string().into_bytes();
                }
            }
            if let Some(more) = paths_from_filenames(pb, &typ, &name) {
                bytes = more;
            }
            items.push((name, bytes));
        }
        let value = super::choose_system_paste(&items);
        if let Ok(mut guard) = CACHE.lock() {
            *guard = Some(Cache { change, value: value.clone() });
        }
        value
    }

    fn paths_from_filenames(pb: &NSPasteboard, typ: &NSString, name: &str) -> Option<Vec<u8>> {
        if !super::sp_is_file_type(name) {
            return None;
        }
        // Prefer a path we can follow; property lists are used for NSFilenamesPboardType.
        if let Some(s) = pb.stringForType(typ) {
            let b = s.to_string().into_bytes();
            if super::follow_cad_path(name, &b).is_some() {
                return Some(b);
            }
        }
        let obj = pb.propertyListForType(typ)?;
        if let Ok(arr) = obj.downcast::<NSArray>() {
            for item in arr.iter() {
                let path = item.downcast::<NSString>().ok()?.to_string();
                let bytes = path.into_bytes();
                if super::follow_cad_path("nsfilenamespboardtype", &bytes).is_some() {
                    return Some(bytes);
                }
            }
        }
        None
    }

    fn clipboard_temp_dir() -> PathBuf {
        if let Some(home) = std::env::var_os("HOME") {
            let p = PathBuf::from(home).join("Library/Caches/TemporaryItems");
            if p.is_dir() || std::fs::create_dir_all(&p).is_ok() {
                return p;
            }
        }
        std::env::temp_dir()
    }

    fn write_temp_dwg(bytes: &[u8]) -> Option<PathBuf> {
        let dir = clipboard_temp_dir();
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos() as u32;
        let path = dir.join(format!("A$C{seq:04X}{nanos:04X}.DWG"));
        std::fs::write(&path, bytes).ok()?;
        if let Ok(mut guard) = TEMP_DWG.lock() {
            if let Some(old) = guard.replace(path.clone()) {
                let _ = std::fs::remove_file(old);
            }
        }
        Some(path)
    }

    fn xml_escape(s: &str) -> String {
        s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
    }

    fn publish_file_url(pb: &NSPasteboard, path: &Path) {
        let path_str = path.to_string_lossy();
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path_str));
        if let Some(s) = url.absoluteString() {
            let typ = NSString::from_str("public.file-url");
            let _ = pb.setString_forType(&s, &typ);
        }
        // XML plist, set as data, so we never need the unsafe setPropertyList API
        // (this crate is built with -F unsafe-code).
        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><array><string>{}</string></array></plist>"#,
            xml_escape(&path_str)
        );
        let typ = NSString::from_str("NSFilenamesPboardType");
        let data = NSData::with_bytes(plist.as_bytes());
        let _ = pb.setData_forType(Some(&data), &typ);
    }

    /// Publish the current DraftCraft clipboard to the macOS pasteboard (temp DWG + file URL).
    /// Never writes `com.autodesk.autocad.drawing`.
    pub fn mirror_if_new(session: &draftcraft_engine::Session) {
        let Some(src) = &session.clipboard_source else { return };
        let serial = src.serial;
        let Ok(mut last) = LAST_PUBLISHED.lock() else { return };
        if last.is_some_and(|s| s == serial) {
            return;
        }
        *last = Some(serial);
        let pb = NSPasteboard::generalPasteboard();
        pb.clearContents();
        if let Some(d) = system_drawing(session)
            && let Ok(bytes) = draftcraft_io::write(&d, "clipboard.dwg")
        {
            if let Some(path) = write_temp_dwg(&bytes) {
                publish_file_url(&pb, &path);
            }
            // Do not also put those bytes under com.autodesk.autocad.drawing. LT for Mac
            // treats that type as its own private structure; a raw DWG payload has crashed it.
        }
        if let Some(text) = system_plain_text(session) {
            let data = NSData::with_bytes(text.as_bytes());
            let typ = NSString::from_str("public.utf8-plain-text");
            let _ = pb.setData_forType(Some(&data), &typ);
        } else {
            // writeObjects / file-URL offers can also put the path on the text type; never leave
            // that for LT to paste as MText.
            let typ = NSString::from_str("public.utf8-plain-text");
            let _ = pb.setData_forType(None, &typ);
        }
        // Our own write bumps the change count; forget the cached read so the next paste re-reads.
        if let Ok(mut guard) = CACHE.lock() {
            *guard = None;
        }
    }
}

#[cfg(target_os = "macos")]
pub use mac::install;

#[cfg(target_os = "macos")]
pub fn mirror_if_new(session: &draftcraft_engine::Session) {
    mac::mirror_if_new(session);
}

#[cfg(not(target_os = "macos"))]
#[allow(dead_code)] // compiled in tests on other OSes so the chooser tests can run
pub fn install() {}

#[cfg(not(target_os = "macos"))]
#[allow(dead_code)]
pub fn mirror_if_new(_session: &draftcraft_engine::Session) {}

#[cfg(test)]
mod tests {

    use super::*;
    use draftcraft_engine::cmd::clipboard::SystemPaste;

    #[test]
    fn chooser_prefers_cad_type_and_detects_magic() {
        // DWG bytes with an AC10xx header
        let dwg = b"AC1027\x00rest".to_vec();
        let text = b"0\nSECTION\n2\nHEADER\n0\nENDSEC\n0\nEOF\n".to_vec();
        // Prefer explicit DWG type first
        let items = vec![("public.utf8-plain-text".into(), text.clone()), ("com.autodesk.autocad.drawing".into(), dwg.clone())];
        let p = choose_system_paste(&items).expect("offer");
        match p {
            SystemPaste::Drawing { name, bytes } => {
                assert_eq!(name, "clipboard.dwg");
                assert_eq!(bytes, dwg);
            }
            _ => panic!("expected Drawing"),
        }
        // Magic fallback DWG
        let items = vec![("other/type".into(), dwg.clone())];
        assert!(matches!(choose_system_paste(&items), Some(SystemPaste::Drawing { .. })));
        // Magic fallback DXF
        let items = vec![("other/type".into(), text.clone())];
        assert!(matches!(choose_system_paste(&items), Some(SystemPaste::Drawing { name, .. }) if name.ends_with(".dxf")));
        // Padded CRLF DXF (as some writers emit)
        let crlf = b"  0\r\nSECTION\r\n  2\r\nHEADER\r\n".to_vec();
        let items = vec![("public.utf8-plain-text".into(), crlf)];
        assert!(matches!(choose_system_paste(&items), Some(SystemPaste::Drawing { name, .. }) if name.ends_with(".dxf")));
        // Text fallback when nothing else fits
        let plain = b"Hello".to_vec();
        let items = vec![("public.utf8-plain-text".into(), plain.clone())];
        assert!(matches!(choose_system_paste(&items), Some(SystemPaste::Text(t)) if t == "Hello"));
    }

    #[test]
    fn chooser_follows_a_file_url_to_a_dwg() {
        let dir = std::env::temp_dir();
        let path = dir.join("A$C0000TEST.DWG");
        let dwg = b"AC1027\x00from-file";
        std::fs::write(&path, dwg).unwrap();
        let url = format!("file://{}", path.display());
        let items = vec![("public.file-url".into(), url.into_bytes()), ("public.utf8-plain-text".into(), b"ignore me".to_vec())];
        let p = choose_system_paste(&items).expect("offer");
        match p {
            SystemPaste::Drawing { name, bytes } => {
                assert_eq!(name, "clipboard.dwg");
                assert_eq!(bytes, dwg);
            }
            _ => panic!("expected Drawing from file URL"),
        }
        let plist = format!(r#"<?xml version="1.0"?><plist><array><string>{}</string></array></plist>"#, path.display());
        let items = vec![("NSFilenamesPboardType".into(), plist.into_bytes())];
        assert!(matches!(choose_system_paste(&items), Some(SystemPaste::Drawing { bytes, .. }) if bytes == dwg));
        let _ = std::fs::remove_file(path);
    }

    /// Types we may write on the OS pasteboard. The Autodesk drawing UTI is read, never written.
    #[test]
    fn write_types_do_not_include_the_private_autocad_drawing_type() {
        let published = ["public.file-url", "NSFilenamesPboardType", "public.utf8-plain-text"];
        assert!(published.iter().all(|t| !sp_is_cad_drawing_type(t)));
        assert!(sp_is_cad_drawing_type("com.autodesk.autocad.drawing"));
    }
}
