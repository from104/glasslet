//! A small iCalendar (RFC 5545) reader and writer that keeps what it does
//! not know.
//!
//! Lines are unfolded on reading (CRLF or LF) and folded at 75 octets with
//! CRLF on writing. Every property keeps its unfolded original line, so a
//! property the caller does not touch is written back byte for byte.

/// One content line: `NAME;PARAM=V;…:VALUE`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prop {
    /// Upper-case name.
    pub name: String,
    /// Parameters as written (names upper-case, quotes removed).
    pub params: Vec<(String, String)>,
    /// The raw value (not unescaped).
    pub value: String,
    /// The unfolded line as read; empty for a property made in code.
    pub raw: String,
}

impl Prop {
    #[must_use]
    pub fn new(name: &str, value: &str) -> Prop {
        Prop {
            name: name.to_ascii_uppercase(),
            params: Vec::new(),
            value: value.to_string(),
            raw: String::new(),
        }
    }

    #[must_use]
    pub fn with(mut self, k: &str, v: &str) -> Prop {
        self.params.push((k.to_ascii_uppercase(), v.to_string()));
        self
    }

    #[must_use]
    pub fn param(&self, k: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(k))
            .map(|(_, v)| v.as_str())
    }

    /// The value as text (`\n`, `\,`, `\;`, `\\` unescaped).
    #[must_use]
    pub fn text(&self) -> String {
        unescape(&self.value)
    }

    /// The line to write: the original when untouched, else built.
    #[must_use]
    pub fn line(&self) -> String {
        if !self.raw.is_empty() {
            return self.raw.clone();
        }
        let mut s = self.name.clone();
        for (k, v) in &self.params {
            s.push(';');
            s.push_str(k);
            s.push('=');
            if v.contains([':', ';', ',']) {
                s.push('"');
                s.push_str(v);
                s.push('"');
            } else {
                s.push_str(v);
            }
        }
        s.push(':');
        s.push_str(&self.value);
        s
    }
}

/// `BEGIN:NAME … END:NAME` with its lines and sub-components in order.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Component {
    pub name: String,
    pub children: Vec<Node>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    Prop(Prop),
    Comp(Component),
}

impl Component {
    #[must_use]
    pub fn new(name: &str) -> Component {
        Component {
            name: name.to_ascii_uppercase(),
            children: Vec::new(),
        }
    }

    pub fn props(&self) -> impl Iterator<Item = &Prop> {
        self.children
            .iter()
            .filter_map(|n| if let Node::Prop(p) = n { Some(p) } else { None })
    }

    pub fn comps(&self) -> impl Iterator<Item = &Component> {
        self.children
            .iter()
            .filter_map(|n| if let Node::Comp(c) = n { Some(c) } else { None })
    }

    #[must_use]
    pub fn prop(&self, name: &str) -> Option<&Prop> {
        self.props().find(|p| p.name.eq_ignore_ascii_case(name))
    }

    pub fn push(&mut self, p: Prop) {
        self.children.push(Node::Prop(p));
    }

    /// The component as folded CRLF text.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        write(self, &mut out);
        out
    }
}

/// Escapes TEXT for a value.
#[must_use]
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c => out.push(c),
        }
    }
    out
}

#[must_use]
pub fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(o) => out.push(o),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Splits one unfolded line into a property.
fn parse_line(line: &str) -> Option<Prop> {
    // The name ends at the first ';' or ':'; params may hold quoted ':'.
    let mut i = 0;
    let b = line.as_bytes();
    while i < b.len() && b[i] != b';' && b[i] != b':' {
        i += 1;
    }
    if i == 0 || i >= b.len() {
        return None;
    }
    let name = line[..i].to_ascii_uppercase();
    let mut params = Vec::new();
    while i < b.len() && b[i] == b';' {
        i += 1;
        let ks = i;
        while i < b.len() && b[i] != b'=' && b[i] != b':' && b[i] != b';' {
            i += 1;
        }
        let k = line[ks..i].to_ascii_uppercase();
        let mut v = String::new();
        if i < b.len() && b[i] == b'=' {
            i += 1;
            loop {
                if i < b.len() && b[i] == b'"' {
                    let qs = i + 1;
                    i = qs;
                    while i < b.len() && b[i] != b'"' {
                        i += 1;
                    }
                    v.push_str(&line[qs..i.min(b.len())]);
                    i = (i + 1).min(b.len());
                } else {
                    let vs = i;
                    while i < b.len() && b[i] != b';' && b[i] != b':' && b[i] != b',' {
                        i += 1;
                    }
                    v.push_str(&line[vs..i]);
                }
                if i < b.len() && b[i] == b',' {
                    v.push(',');
                    i += 1;
                    continue;
                }
                break;
            }
        }
        params.push((k, v));
    }
    if i >= b.len() || b[i] != b':' {
        return None;
    }
    Some(Prop {
        name,
        params,
        value: line[i + 1..].to_string(),
        raw: line.to_string(),
    })
}

/// Unfolds `text` into logical lines (CRLF or LF; a line starting with a
/// space or a tab continues the one before).
fn unfold(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in text.split('\n') {
        let l = l.strip_suffix('\r').unwrap_or(l);
        if (l.starts_with(' ') || l.starts_with('\t')) && !out.is_empty() {
            if let Some(p) = out.last_mut() {
                p.push_str(&l[1..]);
            }
        } else if !l.is_empty() {
            out.push(l.to_string());
        }
    }
    out
}

/// Reads the top-level components (usually one VCALENDAR).
///
/// # Errors
///
/// When a line is not a content line or an END has no BEGIN, a property lies outside a component, or a component is not closed.
pub fn parse(text: &str) -> Result<Vec<Component>, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut stack: Vec<Component> = Vec::new();
    let mut top = Vec::new();
    for (n, line) in unfold(text).into_iter().enumerate() {
        let Some(p) = parse_line(&line) else {
            return Err(format!("line {}: not a content line", n + 1));
        };
        match p.name.as_str() {
            "BEGIN" => stack.push(Component::new(p.value.trim())),
            "END" => {
                let c = stack
                    .pop()
                    .ok_or_else(|| format!("line {}: END without BEGIN", n + 1))?;
                if !c.name.eq_ignore_ascii_case(p.value.trim()) {
                    return Err(format!(
                        "line {}: END:{} closes {}",
                        n + 1,
                        p.value.trim(),
                        c.name
                    ));
                }
                match stack.last_mut() {
                    Some(parent) => parent.children.push(Node::Comp(c)),
                    None => top.push(c),
                }
            }
            _ => match stack.last_mut() {
                Some(c) => c.children.push(Node::Prop(p)),
                None => return Err(format!("line {}: property outside a component", n + 1)),
            },
        }
    }
    if let Some(c) = stack.last() {
        return Err(format!("{} is not closed", c.name));
    }
    Ok(top)
}

/// Folds `line` at 75 octets (never inside a UTF-8 character) with CRLF.
fn fold(line: &str, out: &mut String) {
    let mut width = 0;
    for c in line.chars() {
        let w = c.len_utf8();
        if width + w > 75 {
            out.push_str("\r\n ");
            width = 1;
        }
        out.push(c);
        width += w;
    }
    out.push_str("\r\n");
}

pub fn write(c: &Component, out: &mut String) {
    fold(&format!("BEGIN:{}", c.name), out);
    for n in &c.children {
        match n {
            Node::Prop(p) => fold(&p.line(), out),
            Node::Comp(s) => write(s, out),
        }
    }
    fold(&format!("END:{}", c.name), out);
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "BEGIN:VCALENDAR\nVERSION:2.0\nPRODID:-//X//Y//EN\nBEGIN:VEVENT\nUID:a@b\nSUMMARY:Lunch\\, then a walk\nDESCRIPTION:Line one\\nLine two that is quite long and will need to be folded when it is written back out\n  to the file\nATTENDEE;CN=\"Kim, Ji\";ROLE=REQ-PARTICIPANT:mailto:kim@example.com\nX-FOO;BAR=1:baz\nEND:VEVENT\nEND:VCALENDAR\n";

    #[test]
    fn round_trip_keeps_lines() {
        let top = parse(SAMPLE).unwrap();
        assert_eq!(top.len(), 1);
        let ev = top[0].comps().next().unwrap();
        assert_eq!(ev.prop("summary").unwrap().text(), "Lunch, then a walk");
        assert!(
            ev.prop("DESCRIPTION")
                .unwrap()
                .text()
                .ends_with("written back out to the file")
        );
        let att = ev.prop("ATTENDEE").unwrap();
        assert_eq!(att.param("CN"), Some("Kim, Ji"));
        assert_eq!(att.value, "mailto:kim@example.com");
        // Written back and read again: the same tree, raw lines and all.
        let text = top[0].to_text();
        assert!(text.contains("\r\n"));
        assert!(text.lines().all(|l| l.trim_end_matches('\r').len() <= 75));
        let again = parse(&text).unwrap();
        assert_eq!(again, top);
        assert!(
            text.contains("ATTENDEE;CN=\"Kim, Ji\";ROLE=REQ-PARTICIPANT:mailto:kim@example.com")
        );
    }

    #[test]
    fn folds_korean_on_char_boundaries() {
        let mut c = Component::new("VEVENT");
        c.push(Prop::new(
            "SUMMARY",
            &escape(&"한글 제목이 아주 길어서 접혀야 합니다 ".repeat(5)),
        ));
        let text = c.to_text();
        assert!(text.split("\r\n").all(|l| l.len() <= 75));
        let back = parse(&text).unwrap();
        assert_eq!(
            back[0].prop("SUMMARY").unwrap().text(),
            "한글 제목이 아주 길어서 접혀야 합니다 ".repeat(5)
        );
    }

    #[test]
    fn errors() {
        assert!(parse("BEGIN:VCALENDAR\nEND:VEVENT\n").is_err());
        assert!(parse("BEGIN:VCALENDAR\n").is_err());
        assert!(parse("garbage\n").is_err());
        assert_eq!(unescape(&escape("a,b;c\\d\ne")), "a,b;c\\d\ne");
    }
}
