//! Every text of the shared read-aloud corpus (the reading reviews' inputs,
//! BF322 onwards) and how it is read, in `snapshot.tsv`: a change to any
//! reading shows in that file's diff. Rows were seeded with the best of
//! the readings before the pronunciation list and its reviews, and main's
//! (the text as written) where none was right.
//!
//! To take a change on purpose: `SNAPSHOT_WRITE=1 cargo test -p voice
//! --test corpus_snapshot`, then review every changed row.
//!
//! In the file a line break is written `\n`, a tab `\t`, a backslash `\\`,
//! a combining mark `\u{30c}` (and old rows' UTF-8 bytes `\xcc\x8c`): the
//! reader gets the real characters.

use quiz_core::QuizLanguage;
use voice::Line;

const SNAPSHOT: &str = include_str!("snapshot.tsv");

/// The text a cell stands for: its escapes as the characters they are.
fn unescape(cell: &str) -> String {
    let mut bytes = Vec::new();
    let mut chars = cell.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            let mut buffer = [0; 4];
            bytes.extend_from_slice(c.encode_utf8(&mut buffer).as_bytes());
            continue;
        }
        match chars.next() {
            Some('n') => bytes.push(b'\n'),
            Some('t') => bytes.push(b'\t'),
            Some('r') => bytes.push(b'\r'),
            Some('\\') => bytes.push(b'\\'),
            Some('x') => {
                let hex: String = chars.by_ref().take(2).collect();
                bytes.push(u8::from_str_radix(&hex, 16).expect("two hex digits after \\x"));
            }
            Some('u') => {
                assert_eq!(chars.next(), Some('{'), "\\u{{...}} in {cell}");
                let hex: String = chars.by_ref().take_while(|c| *c != '}').collect();
                let c = char::from_u32(u32::from_str_radix(&hex, 16).expect("hex after \\u{")).expect("a character");
                let mut buffer = [0; 4];
                bytes.extend_from_slice(c.encode_utf8(&mut buffer).as_bytes());
            }
            other => panic!("unknown escape \\{other:?} in {cell}"),
        }
    }
    String::from_utf8(bytes).expect("UTF-8")
}

/// `text` as a cell: what `unescape` reads back.
fn escape(text: &str) -> String {
    let mut cell = String::new();
    for c in text.chars() {
        match c {
            '\\' => cell.push_str("\\\\"),
            '\n' => cell.push_str("\\n"),
            '\t' => cell.push_str("\\t"),
            '\r' => cell.push_str("\\r"),
            '\u{300}'..='\u{36f}' | '\u{feff}' | '\u{85}' | '\u{200b}'..='\u{200f}' => cell.push_str(&format!("\\u{{{:x}}}", c as u32)),
            c => cell.push(c),
        }
    }
    cell
}

fn read(kind: &str, text: &str) -> String {
    let language = if kind.starts_with("cs") { QuizLanguage::Cs } else { QuizLanguage::En };
    let correct = kind.ends_with('R');
    if !kind.ends_with('L') && !correct {
        return voice::speech::spoken(text, language);
    }
    let mut parts = text.split(";;").map(str::to_string);
    let question = parts.next().unwrap_or_default();
    // A right-answer row marks each right answer with a "*" before it.
    let (right, answers): (Vec<usize>, Vec<String>) = parts
        .enumerate()
        .map(|(i, answer)| match answer.strip_prefix('*').filter(|_| correct) {
            Some(rest) => (Some(i), rest.to_string()),
            None => (None, answer),
        })
        .fold((Vec::new(), Vec::new()), |(mut right, mut answers), (marked, answer)| {
            right.extend(marked);
            answers.push(answer);
            (right, answers)
        });
    let line = Line { title: String::new(), question, answers, correct, right, language, voice: 0, speed: 100 };
    line.parts().into_iter().map(|part| part.words).collect::<Vec<_>>().join(" | ")
}

#[test]
fn every_corpus_text_reads_as_its_snapshot() {
    let mut header = String::new();
    let mut rows = Vec::new();
    let mut wrong = Vec::new();
    for row in SNAPSHOT.lines() {
        if row.starts_with('#') {
            header = row.to_string();
            continue;
        }
        let mut columns = row.splitn(3, '\t');
        let (Some(kind), Some(text), Some(expected)) = (columns.next(), columns.next(), columns.next()) else {
            panic!("a row needs three columns: {row}");
        };
        let said = escape(&read(kind, &unescape(text)));
        if said != expected {
            wrong.push(format!("{kind}|{text}\n   said: {said}\n   want: {expected}"));
        }
        rows.push(format!("{kind}\t{}\t{said}", escape(&unescape(text))));
    }
    if std::env::var("SNAPSHOT_WRITE").as_deref() == Ok("1") {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/snapshot.tsv");
        std::fs::write(path, format!("{header}\n{}\n", rows.join("\n"))).expect("snapshot written");
        return;
    }
    assert!(wrong.is_empty(), "{} of {} read otherwise than their snapshot:\n{}", wrong.len(), rows.len(), wrong.join("\n"));
}
