// SPDX-License-Identifier: Apache-2.0
//! A paper's pages exactly as they were handed in, as a PDF. A PDF is its own pages. For a Word paper, the copy of Word on this computer
//! makes them: Word opens a temporary copy, read only and with macros off, and the copy is deleted straight away. Nothing is sent
//! anywhere, and links to outside files are taken out first (word_links.rs), so Word fetches nothing. Word is slow to start, so one
//! hidden Word stays for a short while after each paper, ready for the next. The pages are kept in memory while the course is open and
//! never written to the course folder.

use crate::project::Result;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

type Kept = HashMap<[u8; 32], Arc<Vec<u8>>>;

fn kept() -> &'static Mutex<Kept> {
    static KEPT: OnceLock<Mutex<Kept>> = OnceLock::new();
    KEPT.get_or_init(Default::default)
}

/// Counts the courses closed, so pages still being made for a closed course are not kept.
static CLOSED: AtomicU64 = AtomicU64::new(0);

/// Lets go of every page kept in memory, and of Word; called when a course closes.
pub fn forget() {
    CLOSED.fetch_add(1, Ordering::SeqCst);
    #[cfg(windows)]
    word::let_go();
    if let Ok(mut k) = kept().lock() {
        k.clear();
    }
}

/// The pages of a Word paper, as a PDF made by Word. One paper is made at a time.
pub fn of_word(docx: &[u8]) -> Result<Arc<Vec<u8>>> {
    static ONE: Mutex<()> = Mutex::new(());
    let key: [u8; 32] = Sha256::digest(docx).into();
    let have = || kept().lock().ok().and_then(|k| k.get(&key).cloned());
    if let Some(p) = have() {
        return Ok(p);
    }
    let _turn = ONE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = have() {
        return Ok(p);
    }
    let course = CLOSED.load(Ordering::SeqCst);
    let pages = Arc::new(make(&crate::word_links::without_links(docx)?)?);
    if let (Ok(mut k), true) = (kept().lock(), course == CLOSED.load(Ordering::SeqCst)) {
        if k.len() >= 60 {
            k.clear();
        }
        k.insert(key, pages.clone());
    }
    Ok(pages)
}

#[cfg(not(windows))]
fn make(_docx: &[u8]) -> Result<Vec<u8>> {
    Err("Showing a Word paper's own pages needs Word for Windows.".into())
}

#[cfg(windows)]
use word::make;

#[cfg(windows)]
mod word {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::os::windows::process::CommandExt;
    use std::path::PathBuf;
    use std::process::{Child, ChildStdin, Command, Stdio};
    use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
    use std::time::{Duration, Instant};

    const NO_WINDOW: u32 = 0x0800_0000;
    /// How long Word may take over one paper, its own start included.
    const PATIENCE: Duration = Duration::from_secs(90);
    /// How long Word stays after the last paper.
    const IDLE: Duration = Duration::from_secs(45);

    /// What Word is asked to do: for each number read, turn that paper into a PDF. It is a Word of its own, apart from any the
    /// instructor has open. Windows may hand a file the instructor opens meanwhile to this one; then it is shown to them and left open.
    /// When Grade closes its end, or stops for any reason, Word quits and the folder is deleted.
    const STEPS: &str = r#"
$ErrorActionPreference = 'Stop'
$dir = $env:OSG_DIR
$say = { param($x) [Console]::Out.WriteLine($x); [Console]::Out.Flush() }
$before = @(Get-Process WINWORD -ErrorAction SilentlyContinue | ForEach-Object { $_.Id })
$w = $null
try { $w = New-Object -ComObject Word.Application } catch { & $say 'none' }
if ($w) {
  $mine = @(Get-Process WINWORD -ErrorAction SilentlyContinue | Where-Object { $before -notcontains $_.Id })
  if ($mine.Count -eq 1) { & $say ('word ' + $mine[0].Id) }
  try { $w.DisplayAlerts = 0; $w.AutomationSecurity = 3; $safe = $true } catch { $safe = $false }
  while ($safe -and ($n = [Console]::In.ReadLine())) {
    $d = $null
    [string]$from = "$dir\$n.docx"
    [string]$to = "$dir\$n.pdf"
    try {
      $d = $w.Documents.Open($from, $false, $true, $false, 'x')
      $d.ExportAsFixedFormat($to, 17, $false, 0, 0, 1, 1, 0, $false, $true, 0, $true, $true)
      & $say "ok $n"
    } catch { & $say "no $n" }
    try { if ($d) { $d.Saved = $true; $d.Close() } } catch { }
    Remove-Item $from -Force -ErrorAction SilentlyContinue
    try { if ($w.Documents.Count -gt 0) { break } } catch { break }
  }
  try {
    if ($w.Documents.Count -eq 0) { $w.Quit() } else { $w.DisplayAlerts = -1; $w.Visible = $true }
  } catch { }
}
for ($i = 0; $i -lt 30 -and (Test-Path $dir); $i++) {
  Remove-Item $dir -Recurse -Force -ErrorAction SilentlyContinue
  Start-Sleep -Milliseconds 100
}
"#;

    struct Helper {
        child: Child,
        /// Closing this is how Word is told to quit.
        ask: Option<ChildStdin>,
        answers: Receiver<String>,
        dir: PathBuf,
        word: Option<u32>,
        papers: u32,
        used: Instant,
    }

    static HELPER: Mutex<Option<Helper>> = Mutex::new(None);

    fn problem(e: std::io::Error) -> String {
        format!("Word could not make this paper's pages: {e}")
    }

    impl Helper {
        fn start() -> Result<Helper> {
            let name = Sha256::digest(format!("{:?}{}", std::time::SystemTime::now(), std::process::id()));
            let name: String = name.iter().take(8).map(|b| format!("{b:02x}")).collect();
            let dir = std::env::temp_dir().join(format!("osg-pages-{name}"));
            std::fs::create_dir(&dir).map_err(problem)?;
            let child = Command::new("powershell.exe")
                .args(["-NoProfile", "-NonInteractive", "-Command", STEPS])
                .env("OSG_DIR", &dir)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .creation_flags(NO_WINDOW)
                .spawn();
            let mut child = match child {
                Ok(c) => c,
                Err(e) => {
                    let _ = std::fs::remove_dir_all(&dir);
                    return Err(problem(e));
                }
            };
            let (tell, answers) = channel();
            let out = child.stdout.take().expect("a piped output");
            std::thread::spawn(move || {
                for line in BufReader::new(out).lines().map_while(|l| l.ok()) {
                    if tell.send(line).is_err() {
                        break;
                    }
                }
            });
            Ok(Helper { ask: child.stdin.take(), child, answers, dir, word: None, papers: 0, used: Instant::now() })
        }

        /// The pages of one paper. `Err(None)` means this Word cannot be used any more, so another should be started.
        fn pages(&mut self, docx: &[u8]) -> std::result::Result<Vec<u8>, Option<String>> {
            self.papers += 1;
            let n = self.papers;
            std::fs::write(self.dir.join(format!("{n}.docx")), docx).map_err(|_| None)?;
            let ask = self.ask.as_mut().ok_or(None)?;
            writeln!(ask, "{n}").and_then(|()| ask.flush()).map_err(|_| None)?;
            let until = Instant::now() + PATIENCE;
            loop {
                let line = match self.answers.recv_timeout(until.saturating_duration_since(Instant::now())) {
                    Ok(l) => l,
                    Err(RecvTimeoutError::Disconnected) => return Err(None),
                    Err(RecvTimeoutError::Timeout) => {
                        self.stop();
                        return Err(Some("Word took too long to make this paper's pages.".into()));
                    }
                };
                self.used = Instant::now();
                if line == "none" {
                    return Err(Some("Showing a Word paper's own pages needs Word on this computer.".into()));
                } else if let Some(id) = line.strip_prefix("word ") {
                    self.word = id.trim().parse().ok();
                } else if line == format!("ok {n}") {
                    let out = self.dir.join(format!("{n}.pdf"));
                    let pages = std::fs::read(&out).map_err(|e| Some(problem(e)));
                    let _ = std::fs::remove_file(out);
                    return pages;
                } else if line == format!("no {n}") {
                    return Err(Some("Word could not open this paper to show its pages.".into()));
                }
            }
        }

        /// Stops a Word that does not answer: only the one started here.
        fn stop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
            if let Some(id) = self.word.take() {
                let _ = Command::new("taskkill").args(["/PID", &id.to_string(), "/F"]).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(NO_WINDOW).status();
            }
            for _ in 0..30 {
                if std::fs::remove_dir_all(&self.dir).is_ok() || !self.dir.exists() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }

    impl Drop for Helper {
        fn drop(&mut self) {
            // Word quits by itself once this is closed, and the folder goes with it.
            self.ask = None;
        }
    }

    pub fn let_go() {
        // While a paper is being made, Word is left to finish it and goes when idle.
        if let Ok(mut h) = HELPER.try_lock() {
            *h = None;
        }
    }

    pub fn make(docx: &[u8]) -> Result<Vec<u8>> {
        let mut helper = HELPER.lock().unwrap_or_else(|e| e.into_inner());
        for _ in 0..2 {
            if helper.is_none() {
                *helper = Some(Helper::start()?);
                std::thread::spawn(|| loop {
                    std::thread::sleep(Duration::from_secs(5));
                    if let Ok(mut h) = HELPER.try_lock() {
                        if h.as_ref().is_none_or(|h| h.used.elapsed() > IDLE) {
                            *h = None;
                            return;
                        }
                    }
                });
            }
            let Some(h) = helper.as_mut() else { break };
            match h.pages(docx) {
                Ok(p) => return Ok(p),
                // Word opened and said no to this paper; it is still good for others.
                Err(Some(e)) => {
                    if h.child.try_wait().map_or(true, |s| s.is_some()) || h.word.is_none() {
                        *helper = None;
                    }
                    return Err(e);
                }
                Err(None) => *helper = None,
            }
        }
        Err("Word could not make this paper's pages.".into())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn paper(words: &str) -> Vec<u8> {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let o = zip::write::SimpleFileOptions::default();
        for (name, body) in [
            ("[Content_Types].xml", r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#.to_string()),
            ("_rels/.rels", r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#.to_string()),
            ("word/document.xml", format!(r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>{words}</w:t></w:r></w:p></w:body></w:document>"#)),
        ] {
            z.start_file(name, o).unwrap();
            z.write_all(body.as_bytes()).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    /// Needs Word, so it is run by hand: `cargo test word_makes -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn word_makes_the_pages_of_papers_one_after_another() {
        let folders = || std::fs::read_dir(std::env::temp_dir()).unwrap().flatten().filter(|f| f.file_name().to_string_lossy().starts_with("osg-pages-")).count();
        let before = folders();
        for words in ["Alpha paper", "Beta paper", "Gamma paper", "Alpha paper"] {
            let t = std::time::Instant::now();
            let pages = of_word(&paper(words)).unwrap();
            println!("{words}: {:.1} s", t.elapsed().as_secs_f32());
            assert!(pdf_extract::extract_text_from_mem(&pages).unwrap().contains(words));
        }
        // A file Word cannot open is refused, and the next paper still works.
        assert!(of_word(b"not a Word file").is_err());
        assert!(of_word(&paper("Delta paper")).is_ok());
        forget();
        assert!(kept().lock().unwrap().is_empty());
        std::thread::sleep(std::time::Duration::from_secs(15));
        assert_eq!(folders(), before, "the temporary folder is gone");
    }
}
