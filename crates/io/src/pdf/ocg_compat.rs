//! Make optional-content defaults visible in Apple PDFKit / Preview.app.
//!
//! Krilla writes `/OCProperties /D` with `/Name` and `/Order` (and `/OFF` for hidden
//! groups) but omits `/BaseState`. ISO 32000 defaults BaseState to ON; poppler follows
//! that, so plots look right there. PDFKit treats a missing BaseState as all groups off,
//! and because every mark is inside `/OC /ocN BDC … EMC`, Preview.app shows a blank white
//! page. We insert `/BaseState /ON` and an `/ON` array of the visible groups, then move
//! `startxref` by the number of bytes inserted (the catalog is the last object).

/// Insert `/BaseState /ON` and `/ON […]` into an uncompressed `/OCProperties /D` dictionary.
pub(crate) fn ensure_default_visible(mut pdf: Vec<u8>) -> Vec<u8> {
    let Some(oc) = find(&pdf, b"/OCProperties") else { return pdf };
    let Some(endobj) = pdf[oc..].windows(7).position(|w| w == b"endobj\n").map(|p| oc + p) else { return pdf };
    let region = &pdf[oc..endobj];
    if contains(region, b"/BaseState") {
        return pdf;
    }
    let Some(d) = find(region, b"/D<<").map(|p| oc + p) else { return pdf };
    // `/D<<` is 4 bytes; insert immediately after it.
    let insert_at = d + 4;
    let Some(ocgs) = array_after(region, b"/OCGs") else { return pdf };
    let off = array_after(region, b"/OFF").unwrap_or_default();
    let on: Vec<&[u8]> = ocgs.iter().copied().filter(|r| !off.iter().any(|o| o == r)).collect();
    let mut ins = b"/BaseState/ON/ON[".to_vec();
    for (i, r) in on.iter().enumerate() {
        if i > 0 {
            ins.push(b' ');
        }
        ins.extend_from_slice(r);
    }
    ins.extend_from_slice(b"]");
    let n = ins.len();
    pdf.splice(insert_at..insert_at, ins);
    bump_startxref(&mut pdf, n);
    pdf
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Object references inside the first array that follows `needle` (`12 0 R` tokens).
fn array_after<'a>(hay: &'a [u8], needle: &[u8]) -> Option<Vec<&'a [u8]>> {
    let at = find(hay, needle)?;
    let rest = &hay[at + needle.len()..];
    let open = rest.iter().position(|&b| b == b'[')?;
    let close = rest[open + 1..].iter().position(|&b| b == b']')?;
    let inner = &rest[open + 1..open + 1 + close];
    let mut out = Vec::new();
    let mut i = 0;
    let bytes = inner;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        // `12 0 R`
        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if start == i {
            break;
        }
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'0' {
            i += 1;
        }
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'R' {
            i += 1;
            out.push(&bytes[start..i]);
        } else {
            break;
        }
    }
    Some(out)
}

fn bump_startxref(pdf: &mut Vec<u8>, by: usize) {
    const MARK: &[u8] = b"startxref";
    let Some(at) = pdf.windows(MARK.len()).rposition(|w| w == MARK) else { return };
    let rest = &pdf[at + MARK.len()..];
    let num_at = match rest.iter().position(|b| b.is_ascii_digit()) {
        Some(p) => at + MARK.len() + p,
        None => return,
    };
    let num_end = pdf[num_at..].iter().position(|b| !b.is_ascii_digit()).map(|p| num_at + p).unwrap_or(pdf.len());
    let Ok(old) = std::str::from_utf8(&pdf[num_at..num_end]).unwrap_or("").parse::<usize>() else { return };
    let new = (old + by).to_string();
    pdf.splice(num_at..num_end, new.into_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mini(d: &str) -> Vec<u8> {
        let catalog = format!("1 0 obj\n<</Type/Catalog/OCProperties<</OCGs[5 0 R 6 0 R]/D<<{d}>>>>/PageMode/UseOC>>\nendobj\n");
        let mut s = String::from("%PDF-1.7\n");
        s.push_str(&catalog);
        let xref = s.len();
        s.push_str(&format!("xref\n0 2\n0000000000 65535 f \n0000000009 00000 n \ntrailer\n<</Size 2/Root 1 0 R>>\nstartxref\n{xref}\n%%EOF\n"));
        s.into_bytes()
    }

    #[test]
    fn inserts_basestate_on_and_on_array_and_keeps_startxref_pointing_at_xref() {
        let d = "/Name(Layers)/Order[5 0 R 6 0 R]";
        let out = ensure_default_visible(mini(d));
        let text = String::from_utf8(out.clone()).unwrap();
        assert!(text.contains("/BaseState/ON"), "{text}");
        assert!(text.contains("/ON[5 0 R 6 0 R]"), "{text}");
        assert!(!text.contains("/BaseState/ON/BaseState"), "not inserted twice");
        let again = ensure_default_visible(out.clone());
        assert_eq!(again, out);

        let sx = find(&out, b"startxref\n").unwrap() + "startxref\n".len();
        let sx_end = sx + out[sx..].iter().position(|&b| b == b'\n').unwrap();
        let got: usize = std::str::from_utf8(&out[sx..sx_end]).unwrap().parse().unwrap();
        let xref = find(&out, b"xref\n").unwrap();
        assert_eq!(got, xref, "startxref must still point at the xref table");
    }

    #[test]
    fn on_array_omits_groups_listed_in_off() {
        let d = "/Name(Layers)/Order[5 0 R 6 0 R]/OFF[6 0 R]";
        let raw = mini(d);
        let out = ensure_default_visible(raw);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("/ON[5 0 R]"), "{text}");
        assert!(text.contains("/OFF[6 0 R]"), "{text}");
    }
}
