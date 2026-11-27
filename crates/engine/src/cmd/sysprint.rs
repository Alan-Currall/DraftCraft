//! System printers: discover CUPS queues and submit a plotted PDF with `lp`.
//!
//! A real printer (a CUPS queue, or a page-setup device that is not a built-in / user file
//! plotter) receives the job through the print system. File devices (`DraftCraft PDF` and the
//! rest) still write a file. Tests inject the queue list and the submit function so nothing
//! is sent to a physical printer.

use std::sync::Mutex;

use draftcraft_doc::{DevicePaper, Orientation, PlotOutput, PlotterConfig};

/// A plotted sheet ready to send to a printer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrintJob {
    /// CUPS queue name (`-d`).
    pub queue: String,
    /// CUPS `media=` value (`A4`, `Letter`, …).
    pub media: String,
    pub landscape: bool,
    pub copies: u32,
    /// Arguments `lp` would be invoked with (no path yet; the last `--` + file is added by the
    /// default submitter). Exposed so tests can assert the command without running it.
    pub lp_args: Vec<String>,
}

type ListFn = fn() -> Vec<String>;
type SubmitFn = fn(&PrintJob, &[u8]) -> Result<(), String>;

static LIST: Mutex<Option<ListFn>> = Mutex::new(None);
static SUBMIT: Mutex<Option<SubmitFn>> = Mutex::new(None);

static HOOK_LOCK: Mutex<()> = Mutex::new(());

/// Install the functions that list queues and submit jobs (tests: a dry-run).
pub fn set_hooks(list: Option<ListFn>, submit: Option<SubmitFn>) {
    *LIST.lock().unwrap_or_else(|e| e.into_inner()) = list;
    *SUBMIT.lock().unwrap_or_else(|e| e.into_inner()) = submit;
}

/// Held by tests that install hooks, so parallel tests do not overwrite each other. Clearing
/// happens when the guard is dropped.
pub struct HookGuard {
    _lock: std::sync::MutexGuard<'static, ()>,
}

impl Drop for HookGuard {
    fn drop(&mut self) {
        set_hooks(None, None);
    }
}

/// Install test hooks until the returned guard is dropped.
pub fn install_hooks(list: Option<ListFn>, submit: Option<SubmitFn>) -> HookGuard {
    let g = HookGuard { _lock: HOOK_LOCK.lock().unwrap_or_else(|e| e.into_inner()) };
    set_hooks(list, submit);
    g
}

/// Queue names from `lpstat -p`, or the test hook.
pub fn printers() -> Vec<String> {
    match *LIST.lock().unwrap_or_else(|e| e.into_inner()) {
        Some(f) => f(),
        None => list_lpstat(),
    }
}

/// A plotter configuration for the CUPS queue `name`, with the standard papers.
pub fn printer_device(name: &str) -> PlotterConfig {
    let mut c = PlotterConfig {
        name: name.trim().chars().filter(|c| !c.is_control()).take(draftcraft_doc::MAX_PLOTTER_NAME).collect(),
        description: "System printer".into(),
        output: PlotOutput::Pdf,
        resolution: 300,
        orientation: Orientation::Portrait,
        default_paper: draftcraft_render::paper_size("A4").map(|p| p.name.to_string()).unwrap_or_else(|| "A4".into()),
        papers: draftcraft_render::PAPER_SIZES
            .iter()
            .map(|p| DevicePaper { name: p.name.into(), width: p.width_mm, height: p.height_mm, margins: p.margins_mm() })
            .collect(),
        system_printer: true,
    };
    if c.name.is_empty() {
        c.name = "Printer".into();
    }
    c
}

/// The device for `name` when it matches a live CUPS queue.
pub fn queue_device(name: &str) -> Option<PlotterConfig> {
    match_queue(name.trim()).map(|q| printer_device(&q))
}

fn match_queue(name: &str) -> Option<String> {
    let want = key(name);
    if want.is_empty() {
        return None;
    }
    printers().into_iter().find(|q| key(q) == want)
}

fn key(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace() && *c != '_' && *c != '-').collect::<String>().to_ascii_lowercase()
}

/// CUPS `media=` name for a paper (`ISO A4 (210.00 x 297.00 MM)` → `A4`).
pub fn cups_media(paper: &str) -> String {
    let u = paper.to_ascii_uppercase();
    let words: Vec<&str> = u.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect();
    const NAMES: &[&str] = &["A0", "A1", "A2", "A3", "A4", "A5", "A6", "B0", "B1", "B2", "B3", "B4", "B5", "LETTER", "LEGAL", "TABLOID"];
    if let Some(&n) = NAMES.iter().find(|n| words.iter().any(|w| w == *n)) {
        return n.to_string();
    }
    if words.iter().any(|w| *w == "ANSI") && words.iter().any(|w| *w == "A") {
        return "Letter".into();
    }
    "A4".into()
}

/// Validate a CUPS queue name (no shell metacharacters; `lp` is invoked with separate args).
pub fn valid_queue(name: &str) -> bool {
    let n = name.trim();
    !n.is_empty()
        && n.len() <= 127
        && n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// The `lp` arguments for `job` (queue, copies, media, orientation), not including the file.
pub fn lp_args(queue: &str, media: &str, landscape: bool, copies: u32) -> Result<Vec<String>, String> {
    if !valid_queue(queue) {
        return Err(format!("invalid printer name `{queue}`"));
    }
    let copies = copies.clamp(1, 999);
    let media = media.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(32).collect::<String>();
    let media = if media.is_empty() { "A4".into() } else { media };
    let mut a = vec![
        "-d".into(),
        queue.trim().into(),
        "-n".into(),
        copies.to_string(),
        "-o".into(),
        format!("media={media}"),
        "-o".into(),
        if landscape { "landscape".into() } else { "portrait".into() },
    ];
    a.push("--".into());
    Ok(a)
}

/// Build a [`PrintJob`] and submit the PDF (via the hook, or `lp`).
pub fn submit(queue: &str, paper: &str, landscape: bool, copies: u32, pdf: &[u8]) -> Result<PrintJob, String> {
    let queue = match_queue(queue).unwrap_or_else(|| queue.trim().to_string());
    if !valid_queue(&queue) {
        return Err(format!("invalid printer name `{queue}`"));
    }
    if match_queue(&queue).is_none() {
        let have = printers();
        let list = if have.is_empty() { "no printers are installed".into() } else { have.join(", ") };
        return Err(format!("printer `{queue}` is not installed (available: {list})"));
    }
    if pdf.is_empty() {
        return Err("the plot produced no pages".into());
    }
    let media = cups_media(paper);
    let mut args = lp_args(&queue, &media, landscape, copies)?;
    let job = PrintJob { queue: queue.clone(), media, landscape, copies: copies.clamp(1, 999), lp_args: args.clone() };
    match *SUBMIT.lock().unwrap_or_else(|e| e.into_inner()) {
        Some(f) => f(&job, pdf)?,
        None => default_lp(&mut args, pdf)?,
    }
    Ok(job)
}

fn default_lp(args: &mut Vec<String>, pdf: &[u8]) -> Result<(), String> {
    let dir = std::env::temp_dir();
    let path = dir.join(format!("draftcraft-plot-{}.pdf", std::process::id()));
    std::fs::write(&path, pdf).map_err(|e| e.to_string())?;
    args.push(path.to_string_lossy().into_owned());
    let out = std::process::Command::new("lp").args(args.as_slice()).output().map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&path);
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn list_lpstat() -> Vec<String> {
    let Ok(out) = std::process::Command::new("lpstat").arg("-p").output() else { return Vec::new() };
    if !out.status.success() {
        return Vec::new();
    }
    parse_lpstat(&String::from_utf8_lossy(&out.stdout))
}

/// Parse `lpstat -p` lines: `printer <queue> is idle. …` / `printer <queue> disabled …`.
pub fn parse_lpstat(text: &str) -> Vec<String> {
    let mut v = Vec::new();
    for line in text.lines() {
        let rest = match line.strip_prefix("printer ") {
            Some(r) => r,
            None => continue,
        };
        let name = rest.split_whitespace().next().unwrap_or("");
        if valid_queue(name) && !v.iter().any(|q| q == name) {
            v.push(name.to_string());
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lpstat_lines_yield_queue_names() {
        let text = "printer HP_DeskJet_2800_series is idle.  enabled since Fri Nov 13 09:43:41 2026\n\
                    printer Brother_DCP_J4110DW disabled since Jan 01 00:00:00 2020 -\n\
                    printer bad/name is idle.\n";
        assert_eq!(parse_lpstat(text), ["HP_DeskJet_2800_series", "Brother_DCP_J4110DW"]);
    }

    #[test]
    fn cups_media_recognises_iso_and_letter() {
        assert_eq!(cups_media("ISO A4 (210.00 x 297.00 MM)"), "A4");
        assert_eq!(cups_media("A3"), "A3");
        assert_eq!(cups_media("ANSI A (Letter)"), "LETTER");
        assert_eq!(cups_media("Letter"), "LETTER");
        assert_eq!(cups_media("mystery"), "A4");
    }

    #[test]
    fn lp_args_are_separate_tokens_and_reject_hostile_names() {
        let a = lp_args("HP_DeskJet_2800_series", "A4", false, 2).unwrap();
        assert_eq!(a, [ "-d", "HP_DeskJet_2800_series", "-n", "2", "-o", "media=A4", "-o", "portrait", "--" ]);
        let b = lp_args("Brother_DCP_J4110DW", "A4", true, 1).unwrap();
        assert!(b.contains(&"landscape".into()) && b.contains(&"Brother_DCP_J4110DW".into()));
        assert!(lp_args("foo;rm -rf /", "A4", false, 1).is_err());
        assert!(lp_args("foo/bar", "A4", false, 1).is_err());
    }

    #[test]
    fn submit_uses_the_hook_and_does_not_need_a_real_printer() {
        let _g = install_hooks(Some(|| vec!["HP_DeskJet_2800_series".into()]), Some(|job, pdf| {
            assert_eq!(job.queue, "HP_DeskJet_2800_series");
            assert_eq!(job.media, "A4");
            assert!(!job.landscape);
            assert_eq!(job.copies, 1);
            assert_eq!(pdf, b"%PDF-1.7\n");
            assert_eq!(job.lp_args[1], "HP_DeskJet_2800_series");
            Ok(())
        }));
        let job = submit("HP DeskJet 2800 series", "ISO A4 (210.00 x 297.00 MM)", false, 1, b"%PDF-1.7\n").unwrap();
        assert_eq!(job.queue, "HP_DeskJet_2800_series");
        let err = submit("Brother_DCP_J4110DW", "A4", false, 1, b"%PDF-1.7\n").unwrap_err();
        assert!(err.contains("not installed") && err.contains("HP_DeskJet_2800_series"), "{err}");
    }
}
