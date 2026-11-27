//! Host system clipboard integration (macOS pasteboard).
//!
//! - Read: recognise AutoCAD LT’s public pasteboard types and DWG/DXF/text payloads, returning
//!   a SystemPaste offer to the engine on demand.
//! - Write: when the in-app clipboard updates, publish DWG bytes under the DWG pasteboard type
//!   plus DXF text under `public.utf8-plain-text`, so LT can paste DraftCraft objects as objects.
//!
//! Clean-room: type names and selection heuristics derive from inspecting the pasteboard types
//! present when LT copies, and from public platform documentation. No Autodesk code is used.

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
    if let Ok(s) = std::str::from_utf8(bytes) {
        let s = s.trim_start_matches('\u{feff}');
        s.starts_with("0\nSECTION")
    } else {
        false
    }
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
        || n == "nspasteboardtypefileurl"
}
#[cfg(any(test, target_os = "macos"))]
fn sp_is_text_type(name: &str) -> bool {
    let n = name.trim().to_ascii_lowercase();
    n == "public.utf8-plain-text" || n == "nspasteboardtypestring" || n == "nspasteboardtypertf" || n == "public.rtf"
}
#[cfg(any(test, target_os = "macos"))]
fn choose_system_paste(items: &[(String, Vec<u8>)]) -> Option<draftcraft_engine::cmd::clipboard::SystemPaste> {
    use draftcraft_engine::cmd::clipboard::SystemPaste;
    for (name, bytes) in items {
        if sp_is_cad_drawing_type(name) {
            if sp_looks_like_dwg(bytes) {
                return Some(SystemPaste::Drawing { bytes: bytes.clone(), name: "clipboard.dwg".into() });
            }
            if sp_looks_like_dxf(bytes) {
                return Some(SystemPaste::Drawing { bytes: bytes.clone(), name: "clipboard.dxf".into() });
            }
        }
    }
    for (_, bytes) in items {
        if sp_looks_like_dwg(bytes) {
            return Some(SystemPaste::Drawing { bytes: bytes.clone(), name: "clipboard.dwg".into() });
        }
    }
    for (_, bytes) in items {
        if sp_looks_like_dxf(bytes) {
            return Some(SystemPaste::Drawing { bytes: bytes.clone(), name: "clipboard.dxf".into() });
        }
    }
    for (name, bytes) in items {
        if sp_is_text_type(name) {
            if let Ok(s) = String::from_utf8(bytes.clone()) {
                return Some(SystemPaste::Text(s));
            }
        }
    }
    for (_, bytes) in items {
        if let Ok(s) = String::from_utf8(bytes.clone()) {
            return Some(SystemPaste::Text(s));
        }
    }
    None
}

#[cfg(target_os = "macos")]
mod mac {
    use std::sync::Mutex;

    use draftcraft_engine::cmd::clipboard::{SystemPaste, system_drawing, system_text};
    use objc2_app_kit::NSPasteboard;
    use objc2_foundation::{NSData, NSString};

    struct Cache {
        change: isize,
        value: Option<SystemPaste>,
    }
    static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
    static LAST_PUBLISHED: Mutex<Option<u64>> = Mutex::new(None);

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
            let bytes = pb.dataForType(&typ).map(|d| d.to_vec()).unwrap_or_default();
            items.push((name, bytes));
        }
        let value = super::choose_system_paste(&items);
        if let Ok(mut guard) = CACHE.lock() {
            *guard = Some(Cache { change, value: value.clone() });
        }
        value
    }

    /// Publish the current DraftCraft clipboard to the macOS pasteboard (DWG + UTF-8 text).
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
            let data = NSData::with_bytes(&bytes);
            let _ = pb.setData_forType(Some(&data), &NSString::from_str("com.autodesk.autocad.drawing"));
        }
        if let Some(text) = system_text(session) {
            let data = NSData::with_bytes(text.as_bytes());
            let _ = pb.setData_forType(Some(&data), &NSString::from_str("public.utf8-plain-text"));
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
pub fn install() {}

#[cfg(not(target_os = "macos"))]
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
        let items = vec![
            ("public.utf8-plain-text".into(), text.clone()),
            ("com.autodesk.autocad.drawing".into(), dwg.clone()),
        ];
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
        // Text fallback when nothing else fits
        let plain = b"Hello".to_vec();
        let items = vec![("public.utf8-plain-text".into(), plain.clone())];
        assert!(matches!(choose_system_paste(&items), Some(SystemPaste::Text(t)) if t == "Hello"));
    }
}
