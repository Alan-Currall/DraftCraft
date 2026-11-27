//! CTB/STB reader (best-effort).
//!
//! AutoCAD plot style tables (`.ctb` colour-dependent, `.stb` named) are binary files that
//! carry a short ASCII header followed by a zlib-compressed text payload. The exact text
//! format varies by version and vendor. For v1 we implement a conservative reader:
//! - Detect the first zlib stream in the file and decompress it.
//! - Try to parse the payload as JSON compatible with `PlotStyleTable` (our own schema).
//! - Otherwise, return an error.
//!
//! This is intentionally strict and read-only. It never panics; unknown formats return
//! an error message.

use crate::{EndStyle, FillStyle, JoinStyle, PlotStyle, PlotStyleKind, PlotStyleTable};

/// Parse a `.ctb` (colour-dependent) or `.stb` (named) file from `bytes`.
pub fn parse_ctb_or_stb(name: &str, bytes: &[u8]) -> Result<PlotStyleTable, String> {
    let payload = decompress_first_zlib(bytes).map_err(|e| format!("not a CTB/STB (zlib payload not found or invalid): {e}"))?;
    // First try the real plaintext key=value format with nested brace blocks.
    let text = std::str::from_utf8(&payload).map_err(|_| "decompressed payload is not UTF-8 text")?;
    if let Ok(t) = parse_ctb_stb_text(name, text) {
        return Ok(t);
    }
    // Fallback: accept a bare PlotStyleTable JSON or an object with a "table" field.
    // 1) Plain table JSON
    if let Ok(mut t) = serde_json::from_str::<PlotStyleTable>(text) {
        if t.name.trim().is_empty() {
            t.name = name.to_string();
        }
        return Ok(t.sanitized());
    }
    // 2) Wrapped in {"table": {..}}
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(text) {
        if let Some(obj) = v.get("table") {
            if let Ok(mut t) = serde_json::from_value::<PlotStyleTable>(obj.clone()) {
                if t.name.trim().is_empty() {
                    t.name = name.to_string();
                }
                return Ok(t.sanitized());
            }
        }
        // 3) A minimal color-to-lineweight mapping: {"kind":"ctb","lineweights":{"1":50,"2":35,...}}
        if let Some(kind) = v.get("kind").and_then(|k| k.as_str()) {
            if kind.eq_ignore_ascii_case("ctb") {
                if let Some(map) = v.get("lineweights").and_then(|m| m.as_object()) {
                    let mut styles: Vec<PlotStyle> = Vec::with_capacity(crate::CTB_STYLES);
                    for i in 1..=255u8 {
                        let key = i.to_string();
                        let lw = map.get(&key).and_then(|n| n.as_f64()).map(|mm| (mm * 100.0).round() as u16);
                        let mut st = PlotStyle::object(&format!("Color_{i}"));
                        st.lineweight = lw;
                        styles.push(st);
                    }
                    return Ok(PlotStyleTable { name: name.to_string(), description: String::new(), kind: PlotStyleKind::ColorDependent, styles }
                        .sanitized());
                }
            } else if kind.eq_ignore_ascii_case("stb") {
                if let Some(arr) = v.get("styles").and_then(|s| s.as_array()) {
                    let mut styles: Vec<PlotStyle> = Vec::new();
                    for it in arr {
                        if let Ok(st) = serde_json::from_value::<PlotStyle>(it.clone()) {
                            if st.name.trim().is_empty() {
                                continue;
                            }
                            styles.push(st);
                        }
                    }
                    return Ok(PlotStyleTable::named(name, "", styles));
                }
            }
        }
    }
    Err("unsupported CTB/STB payload (not JSON)".into())
}

/// Parse the AutoCAD plaintext CTB/STB payload: key=value lines with nested blocks in `{}`.
fn parse_ctb_stb_text(name: &str, text: &str) -> Result<PlotStyleTable, String> {
    let mut p = KeyBlockParser::new(text);
    let root = p.parse().map_err(|e| format!("ctb text: {e}"))?;
    let lower_ext = name.to_ascii_lowercase();
    let is_ctb = if lower_ext.ends_with(".ctb") {
        true
    } else if lower_ext.ends_with(".stb") {
        false
    } else {
        !root.get("filetype").is_some_and(|t| t.eq_ignore_ascii_case("stb"))
    };
    let desc = root.get("description").unwrap_or_default();
    let styles = root.child("plot_style").ok_or_else(|| "no plot_style block".to_string())?;
    let is_pia = root.get("aci_table_available").is_some() || root.child("custom_lineweight_table").is_some() || root.get("filetype").is_some();
    let lineweights = custom_lineweight_table(&root);
    if is_ctb {
        // Real AutoCAD CTBs key `plot_style` entries 0..=254 (with `name="Color_1"`..`"Color_255"`);
        // simplified/synthetic inputs may use 1..=255.
        let zero_based = is_pia || styles.objects.contains_key("0");
        let mut out: Vec<PlotStyle> = (1..=255u16).map(|i| PlotStyle::object(&format!("Color_{i}"))).collect();
        for (k, v) in &styles.objects {
            let aci = v.get("name").as_deref().and_then(parse_color_index_name).or_else(|| {
                let n = k.parse::<usize>().ok()?;
                let aci = if zero_based { n.checked_add(1)? } else { n };
                (1..=255).contains(&aci).then_some(aci)
            });
            let Some(i) = aci else { continue };
            if let Some(st) = out.get_mut(i - 1) {
                apply_fields(st, v, is_pia, &lineweights);
            }
        }
        Ok(PlotStyleTable { name: name.to_string(), description: desc, kind: PlotStyleKind::ColorDependent, styles: out }.sanitized())
    } else {
        // Named plot styles from entries under plot_style (sorted by numeric key when present).
        let mut items: Vec<(&String, &KeyBlock)> = styles.objects.iter().collect();
        items.sort_by_key(|(k, _)| (k.parse::<usize>().ok().is_none(), k.parse::<usize>().unwrap_or(usize::MAX), k.as_str()));
        let mut out: Vec<PlotStyle> = Vec::new();
        for (_k, v) in items {
            let name = v.get("name").filter(|n| !n.is_empty()).unwrap_or_else(|| "Style".to_string());
            let mut s = PlotStyle::object(&name);
            s.description = v.get("description").unwrap_or_default();
            apply_fields(&mut s, v, is_pia, &lineweights);
            out.push(s);
        }
        Ok(PlotStyleTable::named(name, desc.as_str(), out))
    }
}

fn parse_color_index_name(name: &str) -> Option<usize> {
    let rest = name.trim().strip_prefix("Color_").or_else(|| name.trim().strip_prefix("color_"))?;
    let n = rest.parse::<usize>().ok()?;
    (1..=255).contains(&n).then_some(n)
}

fn custom_lineweight_table(root: &KeyBlock) -> std::collections::HashMap<String, u16> {
    let mut map = std::collections::HashMap::new();
    let Some(table) = root.child("custom_lineweight_table") else { return map };
    for (k, v) in &table.scalars {
        if let Ok(mm) = v.trim().parse::<f64>()
            && mm.is_finite()
            && mm >= 0.0
        {
            map.insert(k.clone(), (mm * 100.0).round().clamp(0.0, 211.0) as u16);
        }
    }
    map
}

fn apply_fields(s: &mut PlotStyle, v: &KeyBlock, is_pia: bool, lineweights: &std::collections::HashMap<String, u16>) {
    if is_pia {
        // AutoCAD PIA `color_policy` bitflags: bit 0 = dither, bit 1 (2) = grayscale, bit 2 (4) = use `color`.
        let cp = v.get("color_policy").and_then(|t| t.parse::<i32>().ok()).unwrap_or(1);
        if cp & 2 != 0 {
            s.grayscale = true;
        }
        if cp & 4 != 0
            && let Some(c) = v.get("color")
            && let Some(rgb) = parse_pia_color(&c)
        {
            s.color = Some(rgb);
        }
    } else {
        // Simplified inputs: color_policy 1 = monochrome (black), 2 = grayscale.
        if let Some(cp) = v.get("color_policy").and_then(|t| t.parse::<i32>().ok()) {
            match cp {
                1 => s.color = Some(crate::color::Rgb(0, 0, 0)),
                2 => s.grayscale = true,
                _ => {}
            }
        }
        if let Some(c) = v.get("color")
            && let Some(rgb) = parse_rgb_triplet(&c)
                .map(|(r, g, b)| crate::color::Rgb(r, g, b))
                .or_else(|| crate::color::Rgb::parse_hex(c.trim().trim_start_matches('#')))
        {
            s.color = Some(rgb);
        }
    }
    if let Some(screen) = v.get("screen").and_then(|t| t.parse::<i32>().ok()) {
        s.screening = screen.clamp(0, 100) as u8;
    }
    if let Some(lt) = v.get("linetype").filter(|t| !t.eq_ignore_ascii_case("object") && !t.trim().is_empty()) {
        if is_pia {
            // In PIA tables, 31 = "Use object linetype"; 0 = Solid/Continuous.
            match lt.trim() {
                "31" => {}
                "0" => s.linetype = Some("Continuous".into()),
                other if other.parse::<i32>().is_err() => s.linetype = Some(other.to_string()),
                _ => {}
            }
        } else {
            s.linetype = Some(lt.to_string());
        }
    }
    if let Some(lw_raw) = v.get("lineweight") {
        let lw_trim = lw_raw.trim();
        if !lw_trim.contains('.')
            && let Some(&w) = lineweights.get(lw_trim)
        {
            s.lineweight = Some(w);
        } else if let Ok(w) = lw_trim.parse::<f64>()
            && w.is_finite()
            && w >= 0.0
        {
            s.lineweight = Some((w * 100.0).round().clamp(0.0, 211.0) as u16);
        }
    }
    if let Some(e) = v.get("end_style") {
        s.end = match e.to_ascii_lowercase().as_str() {
            "butt" | "0" => EndStyle::Butt,
            "square" | "1" => EndStyle::Square,
            "round" | "2" => EndStyle::Round,
            "diamond" | "3" => EndStyle::Diamond,
            _ => EndStyle::Object,
        };
    }
    if let Some(j) = v.get("join_style") {
        s.join = match j.to_ascii_lowercase().as_str() {
            "miter" | "0" => JoinStyle::Miter,
            "bevel" | "1" => JoinStyle::Bevel,
            "round" | "2" => JoinStyle::Round,
            "diamond" | "3" => JoinStyle::Diamond,
            _ => JoinStyle::Object,
        };
    }
    if let Some(f) = v.get("fill_style") {
        s.fill = match f.to_ascii_lowercase().as_str() {
            "solid" | "64" => FillStyle::Solid,
            "checkerboard" | "65" => FillStyle::Checkerboard,
            "crosshatch" | "66" => FillStyle::Crosshatch,
            "diamonds" | "67" => FillStyle::Diamonds,
            "horizontalbars" | "68" => FillStyle::HorizontalBars,
            "slantleft" | "69" => FillStyle::SlantLeft,
            "slantright" | "70" => FillStyle::SlantRight,
            "squaredots" | "71" => FillStyle::SquareDots,
            "verticalbars" | "72" => FillStyle::VerticalBars,
            _ => FillStyle::Object,
        };
    }
}

fn parse_pia_color(t: &str) -> Option<crate::color::Rgb> {
    if let Some((r, g, b)) = parse_rgb_triplet(t) {
        return Some(crate::color::Rgb(r, g, b));
    }
    if let Some(rgb) = crate::color::Rgb::parse_hex(t.trim().trim_start_matches('#')) {
        return Some(rgb);
    }
    let n = t.trim().parse::<i64>().ok()?;
    if n == -1 {
        return None;
    }
    let u = n as i32 as u32;
    Some(crate::color::Rgb(((u >> 16) & 0xff) as u8, ((u >> 8) & 0xff) as u8, (u & 0xff) as u8))
}

fn parse_rgb_triplet(t: &str) -> Option<(u8, u8, u8)> {
    let parts: Vec<&str> = t.split(',').map(str::trim).collect();
    if parts.len() != 3 {
        return None;
    }
    let r = parts[0].parse::<u16>().ok()?;
    let g = parts[1].parse::<u16>().ok()?;
    let b = parts[2].parse::<u16>().ok()?;
    if r <= 255 && g <= 255 && b <= 255 { Some((r as u8, g as u8, b as u8)) } else { None }
}

#[derive(Clone, Debug, Default)]
struct KeyBlock {
    scalars: std::collections::HashMap<String, String>,
    objects: std::collections::HashMap<String, KeyBlock>,
}
impl KeyBlock {
    fn get(&self, k: &str) -> Option<String> {
        self.scalars.get(&k.to_ascii_lowercase()).cloned()
    }
    fn child(&self, k: &str) -> Option<&KeyBlock> {
        self.objects.get(&k.to_ascii_lowercase())
    }
}

struct KeyBlockParser<'a> {
    s: &'a [u8],
    i: usize,
}
impl<'a> KeyBlockParser<'a> {
    fn new(text: &'a str) -> Self {
        Self { s: text.as_bytes(), i: 0 }
    }
    fn parse(&mut self) -> Result<KeyBlock, String> {
        self.skip_ws();
        let mut root = KeyBlock::default();
        // Top-level is a sequence of key=value or key{...}
        while self.i < self.s.len() {
            self.skip_ws();
            if self.i >= self.s.len() {
                break;
            }
            let key = self.read_key();
            if key.is_empty() {
                self.consume_line();
                continue;
            }
            self.skip_ws();
            match self.peek_char() {
                Some('{') => {
                    self.i += 1;
                    let child = self.parse_block()?;
                    root.objects.insert(key.to_ascii_lowercase(), child);
                }
                Some('=') => {
                    self.i += 1;
                    let val = self.read_value();
                    root.scalars.insert(key.to_ascii_lowercase(), val);
                }
                _ => self.consume_line(),
            }
        }
        Ok(root)
    }
    fn parse_block(&mut self) -> Result<KeyBlock, String> {
        let mut b = KeyBlock::default();
        loop {
            self.skip_ws();
            if self.peek_char() == Some('}') {
                self.i += 1;
                break;
            }
            if self.i >= self.s.len() {
                break;
            }
            let key = self.read_key();
            if key.is_empty() {
                self.consume_line();
                continue;
            }
            self.skip_ws();
            match self.peek_char() {
                Some('{') => {
                    self.i += 1;
                    let child = self.parse_block()?;
                    b.objects.insert(key.to_ascii_lowercase(), child);
                }
                Some('=') => {
                    self.i += 1;
                    let val = self.read_value();
                    b.scalars.insert(key.to_ascii_lowercase(), val);
                }
                Some('}') => {
                    // Empty entry, consume and end
                    self.i += 1;
                    break;
                }
                _ => self.consume_line(),
            }
        }
        Ok(b)
    }
    fn read_key(&mut self) -> String {
        let start = self.i;
        while let Some(c) = self.peek_char() {
            if c.is_whitespace() || c == '\0' || c == '=' || c == '{' || c == '}' {
                break;
            }
            self.i += 1;
        }
        String::from_utf8_lossy(&self.s[start..self.i]).trim().to_string()
    }
    fn read_value(&mut self) -> String {
        let start = self.i;
        while let Some(c) = self.peek_char() {
            if c == '\n' || c == '\r' || c == '}' || c == '\0' {
                break;
            }
            self.i += 1;
        }
        let v = String::from_utf8_lossy(&self.s[start..self.i]).to_string();
        // Leave '}' for the caller if we stopped there.
        if self.peek_char() != Some('}') {
            self.consume_line();
        }
        v.trim().trim_matches('"').to_string()
    }
    fn consume_line(&mut self) {
        while let Some(c) = self.peek_char() {
            if matches!(c, '\n' | '\r' | '\0') {
                break;
            }
            self.i += 1;
        }
        while let Some(c) = self.peek_char() {
            if matches!(c, '\n' | '\r' | '\0') {
                self.i += 1;
            } else {
                break;
            }
        }
    }
    fn skip_ws(&mut self) {
        while let Some(c) = self.peek_char() {
            if c.is_whitespace() || c == '\0' {
                self.i += 1;
            } else {
                break;
            }
        }
    }
    fn peek_char(&self) -> Option<char> {
        self.s.get(self.i).copied().map(char::from)
    }
}
fn decompress_first_zlib(bytes: &[u8]) -> Result<Vec<u8>, String> {
    // Look for a zlib header: CMF/FLG where CM = 8 (deflate) and (CMF*256 + FLG) % 31 == 0.
    for i in 0..bytes.len().saturating_sub(2) {
        let cmf = bytes[i];
        let flg = bytes[i + 1];
        if (cmf & 0x0F) == 8 && ((u16::from(cmf) << 8 | u16::from(flg)) % 31 == 0) {
            // Best-effort: try inflating from here.
            if let Ok(out) = miniz_oxide::inflate::decompress_to_vec_zlib(&bytes[i..]) {
                if !out.is_empty() {
                    return Ok(out);
                }
            }
        }
    }
    Err("no zlib stream found".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_ctb_bytes(body: &str) -> Vec<u8> {
        let mut out = Vec::from(b"PIAFILEVERSION_2.0\n"[..].to_vec());
        let mut comp = miniz_oxide::deflate::compress_to_vec_zlib(body.as_bytes(), 6);
        out.append(&mut comp);
        out
    }

    #[test]
    fn json_payload_round_trips() {
        let t =
            PlotStyleTable::named("pens.stb", "office pens", vec![PlotStyle { name: "Thick".into(), lineweight: Some(70), ..PlotStyle::default() }]);
        let bytes = make_ctb_bytes(&serde_json::to_string(&t).unwrap());
        let got = parse_ctb_or_stb("pens.stb", &bytes).unwrap();
        assert_eq!(got, t);
    }

    #[test]
    fn minimal_lineweight_map_builds_a_ctb() {
        let body = r#"{"kind":"ctb","lineweights":{"1":0.50,"2":0.35,"255":0.13}}"#;
        let bytes = make_ctb_bytes(body);
        let got = parse_ctb_or_stb("map.ctb", &bytes).unwrap();
        assert!(got.is_color_dependent());
        assert_eq!(got.by_color(1).unwrap().lineweight, Some(50));
        assert_eq!(got.by_color(2).unwrap().lineweight, Some(35));
        assert_eq!(got.by_color(255).unwrap().lineweight, Some(13));
    }

    #[test]
    fn plaintext_ctb_monochrome_and_screening_parse() {
        let body = r#"
description=Demo
plot_style{
 1{
  name=Color_1
  color_policy=1
  screen=50
  lineweight=0.50
 }
}
"#;
        let bytes = make_ctb_bytes(body);
        let t = parse_ctb_or_stb("demo.ctb", &bytes).unwrap();
        assert!(t.is_color_dependent());
        let s = t.by_color(1).unwrap();
        assert_eq!(s.color, Some(crate::color::Rgb(0, 0, 0)));
        assert_eq!(s.screening, 50);
        assert_eq!(s.lineweight, Some(50));
    }

    #[test]
    fn pia_ctb_trailing_nul_does_not_panic_and_parses_zero_based_tables() {
        let body = concat!(
            "description=Office CTB\n",
            "aci_table_available=TRUE\n",
            "custom_lineweight_table{\n",
            " 0=0.0\n",
            " 8=0.25\n",
            " 11=0.4\n",
            "}\n",
            "plot_style{\n",
            " 0{\n",
            "  name=Color_1\n",
            "  color=-16777216\n",
            "  color_policy=5\n",
            "  linetype=31\n",
            "  end_style=4\n",
            "  join_style=5\n",
            "  fill_style=73\n",
            "  lineweight=8\n",
            " }\n",
            " 1{\n",
            "  name=Color_2\n",
            "  color=-1006632961\n",
            "  color_policy=3\n",
            "  linetype=0\n",
            "  lineweight=11\n",
            " }\n",
            " 2{\n",
            "  name=Color_3\n",
            "  color=-1023410176\n",
            "  color_policy=1\n",
            "  lineweight=0\n",
            " }\n",
            "}\n",
            "\0"
        );
        let bytes = make_ctb_bytes(body);
        let t = parse_ctb_or_stb("office.ctb", &bytes).unwrap();
        assert!(t.is_color_dependent());
        let c1 = t.by_color(1).unwrap();
        assert_eq!(c1.color, Some(crate::color::Rgb(0, 0, 0)));
        assert_eq!(c1.lineweight, Some(25));
        assert_eq!(c1.linetype, None);
        assert_eq!(c1.end, crate::plotstyle::EndStyle::Object);
        assert_eq!(c1.join, crate::plotstyle::JoinStyle::Object);
        assert_eq!(c1.fill, crate::plotstyle::FillStyle::Object);

        let c2 = t.by_color(2).unwrap();
        assert!(c2.grayscale);
        assert_eq!(c2.color, None);
        assert_eq!(c2.linetype.as_deref(), Some("Continuous"));
        assert_eq!(c2.lineweight, Some(40));

        let c3 = t.by_color(3).unwrap();
        assert!(!c3.grayscale);
        assert_eq!(c3.color, None);
        assert_eq!(c3.lineweight, Some(0));
        assert_eq!(t.by_color(4).unwrap().lineweight, None);
    }

    #[test]
    fn pia_stb_sorts_styles_numerically_and_handles_trailing_nul() {
        let body = concat!(
            "filetype=stb\n",
            "plot_style{\n",
            " 10{\n  name=Ten\n  color_policy=5\n  color=-16777216\n }\n",
            " 2{\n  name=Two\n  color_policy=1\n }\n",
            "}\0"
        );
        let bytes = make_ctb_bytes(body);
        let t = parse_ctb_or_stb("office.stb", &bytes).unwrap();
        assert!(!t.is_color_dependent());
        let names: Vec<&str> = t.styles.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["Normal", "Two", "Ten"]);
    }
}
