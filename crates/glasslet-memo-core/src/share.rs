//! Shared in: text or files other apps hand to Memo become new memos
//! (docs/MEMO-SHARE-PLAN.md). One set of rules for every way in: Android's
//! share and text-selection menus, `glasslet-memo --new -` and `--import`
//! (a file manager's "Open with", Windows' Send to), and the running app
//! taking them from its inbox.

use std::path::Path;

/// The most a share may hold (bytes of UTF-8 text).
pub const MAX_BYTES: usize = 1 << 20;
/// The most files one `--import` takes.
pub const MAX_FILES: usize = 10;

/// Why a share could not become a memo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// Nothing but blanks.
    Empty,
    /// Over [`MAX_BYTES`].
    TooBig,
    /// Not UTF-8 text (a picture, a PDF, an EUC-KR file).
    NotText,
    /// More than [`MAX_FILES`] files at once (the first ones were taken).
    TooMany,
}

impl Refused {
    /// The message key (glasslet-memo `t()`).
    #[must_use]
    pub fn message(self) -> &'static str {
        match self {
            Refused::Empty => "There was nothing to put in a memo.",
            Refused::TooBig => "Only text up to 1 MB can be taken.",
            Refused::NotText => "Only text and Markdown files can be taken.",
            Refused::TooMany => "Only the first 10 files were taken.",
        }
    }

    fn from_message(m: &str) -> Option<Refused> {
        [
            Refused::Empty,
            Refused::TooBig,
            Refused::NotText,
            Refused::TooMany,
        ]
        .into_iter()
        .find(|r| r.message() == m)
    }
}

/// One thing handed in, as the running Memo takes it from its inbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Incoming {
    /// A new memo: `title` (a share's subject) over `text`. Both empty: a
    /// blank memo (`glasslet-memo --new`).
    New { title: Option<String>, text: String },
    /// Something that could not be taken: say why.
    Refused(Refused),
}

impl Incoming {
    /// The inbox command (`glasslet_shell::instance`), also written by
    /// Android's share receiver (Share.java).
    #[must_use]
    pub fn to_json(&self) -> String {
        match self {
            Incoming::New { title, text } => {
                serde_json::json!({"v": 1, "cmd": "new", "title": title, "text": text})
            }
            Incoming::Refused(r) => {
                serde_json::json!({"v": 1, "cmd": "refused", "why": r.message()})
            }
        }
        .to_string()
    }

    /// An inbox command read back; `None` when it is not one of these.
    pub fn from_json(v: &serde_json::Value) -> Option<Incoming> {
        let s = |k: &str| v.get(k).and_then(|x| x.as_str());
        match s("cmd")? {
            // A file sent from a phone carries its name (Share.java).
            "new" => {
                let text = s("text").unwrap_or("").to_string();
                let title = s("title")
                    .filter(|t| !t.trim().is_empty())
                    .map(str::to_string)
                    .or_else(|| file_title(&text, s("name")));
                Some(Incoming::New { title, text })
            }
            "refused" => Some(Incoming::Refused(
                s("why")
                    .and_then(Refused::from_message)
                    .unwrap_or(Refused::NotText),
            )),
            _ => None,
        }
    }

    /// The memo text to make; `Ok("")` for a blank memo.
    ///
    /// # Errors
    ///
    /// `Refused::Empty` for a share with nothing in it, `TooBig` or `NotText` for bad content.
    pub fn memo(&self) -> Result<String, Refused> {
        match self {
            Incoming::New { title, text }
                if text.is_empty() && title.as_deref().is_none_or(|t| t.trim().is_empty()) =>
            {
                Ok(String::new())
            }
            Incoming::New { title, text } => memo_text(title.as_deref(), text),
            Incoming::Refused(r) => Err(*r),
        }
    }
}

/// What the command line hands in (args without the program's name):
/// `--new` (a blank memo), `--new -` (standard input), `--new TEXT`,
/// `--title TITLE` over either, `--import FILE…` (one memo per file, a file
/// manager's "Open with", Windows' Send to). `stdin` is read only for `-`.
pub fn from_args(args: &[String], stdin: impl FnOnce() -> Vec<u8>) -> Vec<Incoming> {
    let mut out = Vec::new();
    let title = args
        .iter()
        .position(|a| a == "--title")
        .and_then(|i| args.get(i + 1))
        .cloned();
    if let Some(i) = args.iter().position(|a| a == "--new") {
        let text = match args.get(i + 1).map(String::as_str) {
            Some("-") => text_of(&stdin()).and_then(|t| {
                if t.trim().is_empty() {
                    Err(Refused::Empty)
                } else {
                    Ok(t)
                }
            }),
            Some(t) if !t.starts_with("--") => Ok(t.to_string()),
            _ => Ok(String::new()),
        };
        out.push(match text {
            Ok(text) => Incoming::New {
                title: title.clone(),
                text,
            },
            Err(r) => Incoming::Refused(r),
        });
    }
    if let Some(i) = args.iter().position(|a| a == "--import") {
        let files: Vec<&String> = args[i + 1..]
            .iter()
            .take_while(|a| !a.starts_with("--"))
            .collect();
        for f in files.iter().take(MAX_FILES) {
            out.push(match file_in(Path::new(f)) {
                Ok((title, text)) => Incoming::New { title, text },
                Err(r) => Incoming::Refused(r),
            });
        }
        if files.len() > MAX_FILES {
            out.push(Incoming::Refused(Refused::TooMany));
        }
    }
    out
}

/// Text from bytes: UTF-8 without NUL, BOM dropped, CRLF and CR made LF.
///
/// # Errors
///
/// `Refused::TooBig` over the size limit, `NotText` when the bytes hold a NUL or are not UTF-8.
pub fn text_of(bytes: &[u8]) -> Result<String, Refused> {
    if bytes.len() > MAX_BYTES {
        return Err(Refused::TooBig);
    }
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let text = std::str::from_utf8(bytes).map_err(|_| Refused::NotText)?;
    if text.contains('\0') {
        return Err(Refused::NotText);
    }
    Ok(text.replace("\r\n", "\n").replace('\r', "\n"))
}

/// The memo's text for a share: `title` (Android's subject, `--title`) as a
/// heading over the body unless the body already starts with it. A link
/// alone stays the body under its page's title.
///
/// # Errors
///
/// `Refused::TooBig` over the size limit, `Empty` when the body is blank.
pub fn memo_text(title: Option<&str>, body: &str) -> Result<String, Refused> {
    if body.len() > MAX_BYTES {
        return Err(Refused::TooBig);
    }
    if body.contains('\0') || title.is_some_and(|t| t.contains('\0')) {
        return Err(Refused::NotText);
    }
    let body = body
        .strip_prefix('\u{feff}')
        .unwrap_or(body)
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let body = body.trim_matches('\n');
    // A subject is one line; a long one is cut.
    let title: Option<String> = title
        .and_then(|t| t.lines().map(str::trim).find(|l| !l.is_empty()))
        .map(|t| t.chars().take(200).collect());
    let title = title.as_deref();
    if body.trim().is_empty() {
        return match title {
            Some(t) => Ok(format!("# {t}\n")),
            None => Err(Refused::Empty),
        };
    }
    match title {
        Some(t) if crate::names::title_of(body) != t => Ok(format!("# {t}\n\n{body}\n")),
        _ => Ok(format!("{body}\n")),
    }
}

/// A file's memo text: its text, under its name (without the extension)
/// unless it starts with a `# ` heading of its own. Only `.md`, `.markdown`,
/// `.txt` and names without an extension are read.
///
/// # Errors
///
/// `Refused` when the file cannot be read as text, is too big, or is blank.
pub fn file_text(path: &Path) -> Result<String, Refused> {
    let (title, text) = file_in(path)?;
    memo_text(title.as_deref(), &text)
}

/// A file's title (see [`file_text`]) and text, as the inbox carries them.
fn file_in(path: &Path) -> Result<(Option<String>, String), Refused> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    if !matches!(
        ext.as_deref(),
        None | Some("md" | "markdown" | "txt" | "text")
    ) {
        return Err(Refused::NotText);
    }
    let meta = std::fs::metadata(path).map_err(|_| Refused::NotText)?;
    if !meta.is_file() {
        return Err(Refused::NotText);
    }
    if meta.len() > MAX_BYTES as u64 {
        return Err(Refused::TooBig);
    }
    let bytes = std::fs::read(path).map_err(|_| Refused::NotText)?;
    let text = text_of(&bytes)?;
    Ok((
        file_title(&text, path.file_name().and_then(|n| n.to_str())),
        text,
    ))
}

/// A file's name (without the extension) as its memo's title, unless the
/// text starts with a `# ` heading of its own.
fn file_title(text: &str, name: Option<&str>) -> Option<String> {
    let has_heading = text
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .is_some_and(|l| l.starts_with("# "));
    let stem = Path::new(name?).file_stem()?.to_str()?.trim();
    (!has_heading && !stem.is_empty()).then(|| stem.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_text_is_cleaned_or_refused() {
        assert_eq!(text_of(b"\xEF\xBB\xBFa\r\nb\rc").unwrap(), "a\nb\nc");
        assert_eq!(text_of(&[0xB0, 0xA1]), Err(Refused::NotText)); // EUC-KR 가
        assert!(text_of(&vec![b'a'; MAX_BYTES]).is_ok());
        assert_eq!(text_of(&vec![b'a'; MAX_BYTES + 1]), Err(Refused::TooBig));
        // The title goes on top once.
        let memo = |title, text| memo_text(Some(title), text).unwrap();
        assert_eq!(memo("기사", "https://a.b"), "# 기사\n\nhttps://a.b\n");
        assert_eq!(memo("우유", "우유\n빵"), "우유\n빵\n");
        assert_eq!(memo_text(None, " \n\t"), Err(Refused::Empty));
        // A phone sends a file by its name and text.
        let v = serde_json::json!({"cmd": "new", "name": "장보기.txt", "text": "우유\r\n빵"});
        let memo = Incoming::from_json(&v).unwrap().memo();
        assert_eq!(memo, Ok("# 장보기\n\n우유\n빵\n".into()));
    }
}
