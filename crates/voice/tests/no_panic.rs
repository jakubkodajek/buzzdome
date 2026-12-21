//! The reader must never panic: a panic aborts the release app while it
//! prepares the show's clips. Many texts put together from the pieces
//! quizmasters type, in both languages, as questions and as answer lists.

use quiz_core::QuizLanguage::{Cs, En};
use voice::Line;

const PIECES: &[&str] = &[
    "", " ", "\n", ".", ",", ":", ";", "-", "–", "?", "!", "…", "(", ")", "„", "“", "/", "%", "‰", "°", "²", "³", "⁻", "⁺", "√", "½",
    "A.", "a", "B", "C.", "Č.", "Ř", "ž.", "S", "s", "s.", "St.", "Sv.", "sv.", "Jr.", "nám.", "ft.", "in.", "tzv.", "r.", "př. n. l.",
    "0", "1", "2", "3.", "12.", "1.000", "1.618", "3,5", "0.01", "1945", "1939-1945", "3:2", "7-1", "10 000", "45 500", "1.9.0", "17.8.1945",
    "IV.", "XX.", "MCMXC", "V", "X", "km", "kg", "KG", "MB", "Kč", "h", "min", "ms",
    "Praha", "PRAHA", "Karel", "Václava", "Baker", "Street", "kolo", "KOLO", "otázka", "OTÁZKA", "the", "THE", "won", "by", "iPhone", "5s",
    "USA", "ČR", "NATO", "IBM", "KLDR", "WWII", "Ⅳ", "ǅ", "İ", "ß", "\u{feff}", "\u{85}", "\u{200b}", "😀",
];

/// A small deterministic generator, so a failure can be replayed.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self, below: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % below
    }
}

fn text(rng: &mut Lcg) -> String {
    let words = rng.next(9);
    let mut text = String::new();
    for _ in 0..words {
        text.push_str(PIECES[rng.next(PIECES.len())]);
        if rng.next(3) > 0 {
            text.push(' ');
        }
    }
    text
}

#[test]
fn no_text_or_answer_list_makes_the_reader_panic() {
    let mut rng = Lcg(0x5eed);
    for round in 0..15_000 {
        let language = if round % 2 == 0 { Cs } else { En };
        // Every other list typed with each answer's own letter ("A. modrá"), some left blank.
        let lettered = round % 4 < 2;
        let answers: Vec<String> = (0..rng.next(5))
            .map(|i| match (lettered, rng.next(3)) {
                (true, 0) => String::new(),
                (true, _) => format!("{}. {}", char::from(b'A' + i as u8), text(&mut rng)),
                (false, _) => text(&mut rng),
            })
            .collect();
        let line = Line { title: text(&mut rng), question: text(&mut rng), answers, correct: round % 3 == 0, right: vec![], language, voice: 0, speed: 100 };
        let _ = line.parts();
        let _ = line.checked().parts();
    }
}

#[test]
fn a_long_run_of_brackets_after_a_title_is_read_without_overflowing_the_stack() {
    for language in [Cs, En] {
        for opening in ["(", "„", "\""] {
            let text = format!("DR. {} HOUSE", opening.repeat(1995));
            assert!(!voice::speech::spoken(&text, language).is_empty());
        }
    }
}
