//! Reading questions aloud offline (spec SN-10). The app keeps one neural
//! voice model (`model`), downloaded once; the voice process (`server`)
//! renders each question's words into a WAV clip with it (`engine`), and
//! the app keeps the clips by what they say (`clip_name`), so a show plays
//! them without waiting and without a network.

pub mod audio;
pub mod engine;
pub mod listen;
pub mod model;
pub mod server;
pub mod speech;
pub mod wav;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use quiz_core::QuizLanguage;
use ts_rs::TS;

pub use model::{LISTENER, MODEL, MODEL_FILES};

/// Longest text a clip is rendered for, in characters; more is cut.
pub const MAX_TEXT_CHARS: usize = 2000;

/// Raised when a change makes the same words sound different, so that
/// clips kept from before are rendered again.
const RENDER_VERSION: u32 = 2;

#[derive(Debug, thiserror::Error)]
pub enum VoiceError {
    #[error("download failed: {0}")]
    Download(String),
    /// The download or the archive is not the model it should be.
    #[error("the voice model is damaged")]
    Damaged,
    #[error("disk: {0}")]
    Disk(String),
    /// The one receiving it stopped the download (`model::receive`).
    #[error("the download was stopped")]
    Stopped,
    #[error("the voice model could not be loaded")]
    Load,
    #[error("the words could not be rendered")]
    Render,
}

impl VoiceError {
    pub(crate) fn download(e: std::io::Error) -> Self {
        VoiceError::Download(e.to_string())
    }

    pub(crate) fn disk(e: std::io::Error) -> Self {
        VoiceError::Disk(e.to_string())
    }
}

/// What to say, and how: one clip, a question and its answers, which of
/// them was right, or an info slide's title and text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, rename = "VoiceLine")]
#[serde(rename_all = "camelCase")]
pub struct Line {
    /// A heading said first, as a sentence of its own: a section slide's title.
    #[serde(default)]
    pub title: String,
    /// The question's words (`quiz_core::Question::read_as`, or its text),
    /// or an info slide's text.
    pub question: String,
    /// The answers read after it, each after its letter by its place: an
    /// empty one is passed over and keeps its letter.
    #[serde(default)]
    pub answers: Vec<String>,
    /// The line says which answer was right ("the right answer is B:
    /// Paris", `speech::right_answer`) in place of the question: the
    /// answers at `right`, or, with `right` empty, every answer given (the
    /// others left empty at their places).
    #[serde(default)]
    pub correct: bool,
    /// With `correct`, the places of the right answers among `answers`,
    /// which then hold the question's whole list, so that each right one
    /// is said as it reads among the others: without the letter typed
    /// before every answer ("A. Praha;;B. Brno"), and a letter of a series
    /// as a letter ("Série X"). The question is not said, but tells how
    /// they read ("Kdy?" reads times). Left out when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<usize>>", optional)]
    pub right: Vec<usize>,
    pub language: QuizLanguage,
    /// The model's voice, from 0.
    pub voice: u8,
    /// How fast it reads, in percent of its own pace
    /// (`quiz_core::QuizSettings::voice_speed`).
    #[serde(default = "default_speed")]
    pub speed: u8,
}

fn default_speed() -> u8 {
    quiz_core::DEFAULT_VOICE_SPEED
}

/// One piece of a clip, rendered on its own, and the silence after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub words: String,
    pub pause_ms: u32,
}

/// The silence after the question when answers follow it, after an
/// answer's letter, and after an answer [no source - common convention for
/// read-out lists; tuned by ear].
const PAUSE_AFTER_QUESTION_MS: u32 = 600;
const PAUSE_AFTER_LETTER_MS: u32 = 150;
const PAUSE_AFTER_ANSWER_MS: u32 = 450;
/// The silence after a title, and after the words that say which answer
/// was right [no source - tuned by ear like the pauses above].
const PAUSE_AFTER_TITLE_MS: u32 = 500;
const PAUSE_AFTER_RIGHT_MS: u32 = 250;

/// `answer`, the `index`th, without its letter written before it ("A) Praha",
/// "C: Ostrava"), which the voice says by itself; "B. Obama" is a name.
fn without_letter(answer: &str, index: usize) -> &str {
    let trimmed = answer.trim_start();
    let letter = u8::try_from(index).ok().filter(|i| *i < 26).map(|i| char::from(b'A' + i));
    let mut chars = trimmed.chars();
    match (letter, chars.next(), chars.next(), chars.next()) {
        (Some(letter), Some(first), Some(')' | ':'), Some(space)) if first.eq_ignore_ascii_case(&letter) && space.is_whitespace() => {
            let rest = trimmed[first.len_utf8() + 1..].trim_start();
            if rest.is_empty() { answer } else { rest }
        }
        // "d. čtyři", "A. 5": a letter and a dot before a number, or a small
        // letter before a lowercase word; "A. Lincoln", "A. thaliana" and
        // "a. s." keep their initial.
        (Some(letter), Some(first), Some('.'), Some(space)) if first.eq_ignore_ascii_case(&letter) && space.is_whitespace() => {
            let rest = trimmed[first.len_utf8() + 1..].trim_start();
            let mut rest_chars = rest.chars();
            let abbreviation = matches!((rest_chars.next(), rest_chars.next()), (Some(c), Some('.') | None) if c.is_alphabetic());
            // "A. thaliana", "E. coli": a capital initial before a small word is a genus.
            let starts = rest.starts_with(|c: char| c.is_ascii_digit() || (c.is_lowercase() && first.is_lowercase()));
            if starts && !abbreviation { rest } else { answer }
        }
        _ => answer,
    }
}

/// Whether `answer` starts with the `index`th letter, in either case, a
/// dot and a space ("C. žlutá").
fn has_own_letter(answer: &str, index: usize) -> bool {
    let letter = u8::try_from(index).ok().filter(|i| *i < 26).map(|i| char::from(b'A' + i));
    let mut chars = answer.trim_start().chars();
    matches!((letter, chars.next(), chars.next(), chars.next()), (Some(letter), Some(first), Some('.'), Some(space)) if first.eq_ignore_ascii_case(&letter) && space.is_whitespace())
}

/// The label of answers that each are one word and one capital letter
/// after it ("Série M;;Série X;;Série Z"), the same word in each, with at
/// least one letter that is no Roman numeral: a series of letters.
fn letter_series(typed: &[(usize, &String)]) -> Option<String> {
    if typed.len() < 2 {
        return None;
    }
    let mut label: Option<String> = None;
    let mut roman_only = true;
    for (_, answer) in typed {
        let (word, letter) = answer.trim().rsplit_once(' ')?;
        let mut chars = letter.chars();
        let one = chars.next().filter(|c| c.is_uppercase())?;
        if chars.next().is_some() || word.contains(' ') || !word.chars().all(char::is_alphabetic) {
            return None;
        }
        match &label {
            Some(seen) if seen.to_lowercase() != word.to_lowercase() => return None,
            Some(_) => {}
            None => label = Some(word.to_string()),
        }
        roman_only &= "IVXLCDM".contains(one);
    }
    label.filter(|_| !roman_only)
}

/// Whether every typed answer but the `index`th ends with a Roman numeral,
/// one of them of two letters or more ("Karel IV;;Jiří V;;Ludvík XIV",
/// "III;;IV;;V"): a one-letter numeral among them is a numeral too.
fn among_numerals(typed: &[(usize, &String)], index: usize) -> bool {
    let numeral = |answer: &str| {
        let last = answer.trim().trim_end_matches('.').rsplit(' ').next().unwrap_or_default();
        (!last.is_empty() && last.chars().all(|c| "IVXLCDM".contains(c))).then_some(last.len())
    };
    let others: Vec<Option<usize>> = typed.iter().filter(|(i, _)| *i != index).map(|(_, answer)| numeral(answer)).collect();
    !others.is_empty() && others.iter().all(Option::is_some) && others.iter().any(|length| length.is_some_and(|length| length >= 2))
}

/// `answer` without the letter and dot it starts with (`has_own_letter`);
/// any other answer, a blank one too, as it is.
fn own_letter_dropped(answer: &str) -> &str {
    let trimmed = answer.trim_start();
    let mut chars = trimmed.chars();
    let rest = match (chars.next(), chars.next()) {
        (Some(first), Some('.')) => trimmed[first.len_utf8() + 1..].trim_start(),
        _ => return answer,
    };
    if rest.is_empty() { answer } else { rest }
}

/// `text` on one line, with no control characters, at most `MAX_TEXT_CHARS`.
fn cleaned(text: &str) -> String {
    let cleaned: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).take(MAX_TEXT_CHARS).collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `words` said aloud, at most `MAX_TEXT_CHARS` (written out, a number is
/// longer than its digits): cut after the last whole word that fits.
fn bounded(words: String) -> String {
    match words.char_indices().nth(MAX_TEXT_CHARS) {
        None => words,
        Some((end, _)) => {
            let fits = &words[..end];
            fits[..fits.rfind(' ').unwrap_or(end)].to_string()
        }
    }
}

/// `words` ending as a sentence ends, so the voice falls at the end: a
/// comma or dash left at the end is dropped, and an end inside closing
/// quotes or brackets counts ("Řekl „Ahoj!“").
fn sentence(mut words: String) -> String {
    let kept = words.trim_end_matches([',', '-', '–', '—', ' ']).len();
    words.truncate(kept);
    let inside = words.trim_end_matches(['"', '“', '”', '\'', '’', ')', ']', '»', '«']);
    if !inside.ends_with(['.', '!', '?', '…', ':', ';']) {
        words.push('.');
    }
    words
}

impl Line {
    /// The line as the app takes it from a window: its texts cleaned, at
    /// most `quiz_core::MAX_ANSWERS` answers, and a voice and speed the
    /// model has, so that one clip is kept for what sounds the same.
    pub fn checked(self) -> Line {
        let mut answers: Vec<String> = self.answers.iter().take(quiz_core::MAX_ANSWERS).map(|answer| cleaned(answer)).collect();
        while answers.last().is_some_and(String::is_empty) {
            answers.pop();
        }
        let mut right: Vec<usize> = self.right.iter().copied().filter(|i| *i < answers.len()).collect();
        right.sort_unstable();
        right.dedup();
        // Right places none of which is an answer: no answer is said as the
        // right one (an empty list would say them all).
        if self.correct && !self.right.is_empty() && right.is_empty() {
            answers.clear();
        }
        Line {
            title: cleaned(&self.title),
            question: cleaned(&self.question),
            answers,
            right,
            voice: self.voice.min(quiz_core::MAX_VOICE),
            speed: self.speed.clamp(quiz_core::MIN_VOICE_SPEED, quiz_core::MAX_VOICE_SPEED),
            ..self
        }
    }

    /// What is said, piece by piece, as it is said (`speech::spoken`): the
    /// title, then the question and each answer's letter and the answer,
    /// or which of the answers was right (`correct`).
    pub fn parts(&self) -> Vec<Part> {
        // A text with nothing to say ("-", "?") is passed over as an empty one.
        // The answers to a question that asks when ("Kdy je otevřeno?") read "9.00 - 17.00" as times.
        let answers_when = speech::asks_when(&self.question, self.language);
        let said_as = |text: &str, answer: bool, among_numerals: bool| {
            let said = bounded(speech::spoken_answer(&cleaned(text), self.language, answer && answers_when, among_numerals));
            if said.chars().any(char::is_alphanumeric) { said } else { String::new() }
        };
        let spoken = |text: &str| said_as(text, false, false);
        let mut parts = Vec::new();
        let title = spoken(&self.title);
        if !title.is_empty() {
            parts.push(Part { words: sentence(title), pause_ms: PAUSE_AFTER_TITLE_MS });
        }
        // Each answer said, with its place: an empty one and one past the letters are passed over.
        // "A. modrá;;B. zelená;;C. žlutá": every answer typed with its own letter
        // and a dot; the letters go, as the voice says them.
        let typed: Vec<(usize, &String)> = self.answers.iter().enumerate().filter(|(_, answer)| !answer.trim().is_empty()).collect();
        // Letters that run A, B, C… in order are the answers' own, even before a
        // capital ("A. Praha;;B. Brno", "A. Lincoln;;B. Franklin" says "Á. Lincoln",
        // as the initial would). Before another initial ("A. C. Milan;;B. B. King")
        // they may be initials too: kept.
        let named = |rest: &str| {
            let mut chars = rest.chars();
            chars.next().is_some_and(char::is_uppercase) && chars.next() == Some('.')
        };
        let lettered_list = typed.len() >= 2 && typed.iter().all(|(i, answer)| has_own_letter(answer, *i) && !named(own_letter_dropped(answer)));
        // "Série M;;Série X;;Série Z", "Part V;;Part W;;Part X": one label and a
        // letter each, some not Roman: the letters name, so "X" is no ten (BF521).
        let series = letter_series(&typed);
        let answer_spoken = |text: &str, i: usize| said_as(text, true, among_numerals(&typed, i));
        let answers: Vec<(usize, String)> = self
            .answers
            .iter()
            .enumerate()
            .map(|(i, answer)| match series.as_ref().and_then(|_| answer.trim().rsplit_once(' ')) {
                // "Vitamín A;;Vitamín B": in Czech the letter by its Czech name (BF573).
                Some((label, letter)) => (i, format!("{} {}", answer_spoken(label, i), speech::letter_named(letter, self.language))),
                None => (i, answer_spoken(if lettered_list { own_letter_dropped(answer) } else { without_letter(answer, i) }, i)),
            })
            .filter(|(i, answer)| !answer.is_empty() && !speech::letter(*i, self.language).is_empty())
            // A right answer line with its whole list says only the right ones.
            .filter(|(i, _)| !self.correct || self.right.is_empty() || self.right.contains(i))
            .collect();
        let lettered = |parts: &mut Vec<Part>, answers: &[(usize, String)]| {
            for (i, answer) in answers {
                parts.push(Part { words: sentence(speech::letter(*i, self.language).into()), pause_ms: PAUSE_AFTER_LETTER_MS });
                parts.push(Part { words: sentence(answer.clone()), pause_ms: PAUSE_AFTER_ANSWER_MS });
            }
        };
        if self.correct {
            match answers.as_slice() {
                [] => {}
                [(i, answer)] => {
                    parts.push(Part { words: sentence(speech::right_answer(*i, self.language)), pause_ms: PAUSE_AFTER_RIGHT_MS });
                    parts.push(Part { words: sentence(answer.clone()), pause_ms: 0 });
                }
                several => {
                    parts.push(Part { words: speech::right_answers(self.language).into(), pause_ms: PAUSE_AFTER_RIGHT_MS });
                    lettered(&mut parts, several);
                }
            }
        } else {
            let question = spoken(&self.question);
            if !question.is_empty() {
                parts.push(Part { words: sentence(question), pause_ms: PAUSE_AFTER_QUESTION_MS });
            }
            lettered(&mut parts, &answers);
        }
        if let Some(last) = parts.last_mut() {
            last.pause_ms = 0;
        }
        parts
    }

    /// Everything said, in one text: for the system's voice, which reads
    /// when there is no clip, and to tell how long a clip takes.
    pub fn words(&self) -> String {
        self.parts().into_iter().map(|part| part.words).collect::<Vec<_>>().join(" ")
    }

    /// Whether there is anything to say.
    pub fn is_empty(&self) -> bool {
        self.parts().is_empty()
    }

    /// The file name a clip of this line is kept under: the same words,
    /// language, voice, speed and model always give the same name, and
    /// anything else another.
    pub fn clip_name(&self) -> String {
        let mut hasher = Sha256::new();
        let parts: Vec<(String, u32)> = self.parts().into_iter().map(|part| (part.words, part.pause_ms)).collect();
        let key = serde_json::json!([RENDER_VERSION, MODEL.id, self.language, self.voice, self.speed, parts]);
        hasher.update(key.to_string().as_bytes());
        format!("{}.wav", model::hex(&hasher.finalize()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(question: &str, answers: &[&str]) -> Line {
        Line { title: String::new(), question: question.into(), answers: answers.iter().map(|a| (*a).into()).collect(), correct: false, right: vec![], language: QuizLanguage::Cs, voice: 0, speed: 100 }
    }

    fn words(parts: &[Part]) -> Vec<&str> {
        parts.iter().map(|part| part.words.as_str()).collect()
    }

    #[test]
    fn a_checked_line_has_its_words_and_a_voice_and_speed_the_model_has() {
        let checked = Line { voice: 200, speed: 7, ..line(" Kdo\n je  tu? ", &["Já", "", " "]) }.checked();
        assert_eq!((checked.question.as_str(), checked.answers.as_slice(), checked.voice), ("Kdo je tu?", ["Já".to_string()].as_slice(), quiz_core::MAX_VOICE));
        assert_eq!(checked.speed, quiz_core::MIN_VOICE_SPEED);
        assert_eq!(checked.clip_name(), Line { voice: quiz_core::MAX_VOICE, ..checked.clone() }.clip_name());
    }

    #[test]
    fn a_line_is_said_in_parts_each_letter_alone_and_with_pauses_between() {
        let parts = line("Kolik nohou má pavouk", &["Šest", "", "Osm!"]).parts();
        assert_eq!(words(&parts), ["Kolik nohou má pavouk.", "Á.", "Šest.", "Cé.", "Osm!"]);
        let pauses: Vec<u32> = parts.iter().map(|part| part.pause_ms).collect();
        assert_eq!(pauses, [PAUSE_AFTER_QUESTION_MS, PAUSE_AFTER_LETTER_MS, PAUSE_AFTER_ANSWER_MS, PAUSE_AFTER_LETTER_MS, 0]);
        assert_eq!(words(&line("Kdo?", &[]).parts()), ["Kdo?"]);
        assert_eq!(words(&Line { language: QuizLanguage::En, ..line("Who", &["Me"]) }.parts()), ["Who.", "A.", "Me."]);
        assert!(line(" \n ", &["", " "]).is_empty());
    }

    #[test]
    fn a_series_of_letters_says_them_by_their_czech_names() {
        assert_eq!(words(&line("Jaký vitamín?", &["Vitamín A", "Vitamín B", "Vitamín W"]).parts()), ["Jaký vitamín?", "Á.", "Vitamín á.", "Bé.", "Vitamín bé.", "Cé.", "Vitamín dvojité vé."]);
        assert_eq!(words(&line("Která?", &["Série M", "Série X", "Série Z"]).parts()), ["Která?", "Á.", "Série em.", "Bé.", "Série iks.", "Cé.", "Série zet."], "a letter, not ten (BF521)");
        assert_eq!(words(&Line { language: QuizLanguage::En, ..line("Which?", &["Plan A", "Plan B"]) }.parts()), ["Which?", "A.", "Plan A.", "B.", "Plan B."]);
    }

    #[test]
    fn an_answer_does_not_say_its_letter_twice() {
        assert_eq!(words(&line("Kde?", &["A) Praha", "b) Brno", "C: Ostrava", "D)"]).parts()), ["Kde?", "Á.", "Praha.", "Bé.", "Brno.", "Cé.", "Ostrava.", "Dé.", "D)."]);
        assert_eq!(words(&line("Kde?", &["B) Praha"]).parts()), ["Kde?", "Á.", "B) Praha."], "another letter is the answer's own");
        assert_eq!(words(&Line { language: QuizLanguage::En, ..line("Who?", &["", "B. Obama"]) }.parts()), ["Who?", "B.", "B. Obama."], "an initial stays");
    }

    #[test]
    fn answers_typed_with_their_letters_and_blank_ones_between_are_said_without_a_panic() {
        assert_eq!(words(&line("Jaká?", &["A. modrá", "", "C. žlutá"]).parts()), ["Jaká?", "Á.", "modrá.", "Cé.", "žlutá."]);
        let right = Line { correct: true, ..line("Jaká?", &["A. modrá", "", "C. žlutá", ""]) };
        assert!(!right.parts().is_empty());
        let right = Line { correct: true, ..line("Jaká?", &["", "B. y", "", "D. w"]) };
        assert!(!right.parts().is_empty());
        assert!(!line("Kde?", &["Č. x", "", "Ř.", "ř"]).parts().is_empty());
    }

    #[test]
    fn any_list_of_answers_is_said_without_a_panic() {
        // Every list of up to four answers from pieces a quizmaster types: blank,
        // a letter and a dot, a letter alone, non-ASCII letters, a word.
        let pieces = ["", " ", "A.", "A. x", "a. modrá", "B. y", "B.", "C. Lincoln", "Č. x", "Ř", "ř.", ".", "D. w", "-", "E. coli", "A) z", "1. první"];
        let mut said = 0;
        for a in pieces {
            for b in pieces {
                for c in pieces {
                    for d in ["", "D. w", "Ž. ž"] {
                        for correct in [false, true] {
                            for language in [QuizLanguage::Cs, QuizLanguage::En] {
                                let one = Line { correct, language, ..line("Q?", &[a, b, c, d]) };
                                said += one.parts().len() + one.checked().parts().len();
                            }
                        }
                    }
                }
            }
        }
        assert!(said > 0);
    }

    #[test]
    fn a_right_answer_is_said_by_its_letter_and_words() {
        let right = |answers: &[&str], language| Line { correct: true, language, ..line("Kde?", answers) };
        let one = right(&["", "Praha", ""], QuizLanguage::Cs).parts();
        assert_eq!(words(&one), ["Správná odpověď je za Bé.", "Praha."], "the question is not said again");
        assert_eq!(one.iter().map(|part| part.pause_ms).collect::<Vec<_>>(), [PAUSE_AFTER_RIGHT_MS, 0]);
        assert_eq!(words(&right(&["Praha", "", "Brno"], QuizLanguage::Cs).parts()), ["Správné odpovědi jsou:", "Á.", "Praha.", "Cé.", "Brno."]);
        assert_eq!(words(&right(&["", "Paris"], QuizLanguage::En).parts()), ["The right answer is B.", "Paris."]);
        assert_eq!(words(&right(&["Paris", "Rome"], QuizLanguage::En).parts()), ["The right answers are:", "A.", "Paris.", "B.", "Rome."]);
        assert!(right(&["", " "], QuizLanguage::Cs).is_empty(), "nothing right to say");
        assert_ne!(right(&["", "Praha"], QuizLanguage::Cs).clip_name(), line("Kde?", &["", "Praha"]).clip_name());
    }

    /// The line that says which of `answers` (the whole list) were right, at `right`.
    fn right_of(question: &str, answers: &[&str], right: &[usize]) -> Line {
        Line { correct: true, right: right.to_vec(), ..line(question, answers) }
    }

    #[test]
    fn a_right_answer_typed_with_its_letter_says_the_letter_once() {
        let right = right_of("Kde?", &["A. Praha", "B. Brno", "C. Ostrava"], &[1]);
        assert_eq!(words(&right.parts()), ["Správná odpověď je za Bé.", "Brno."]);
    }

    #[test]
    fn a_right_answer_of_a_letter_series_says_its_letter_not_a_numeral() {
        let right = right_of("Která?", &["Série M", "Série X", "Série Z"], &[1]);
        assert_eq!(words(&right.parts()), ["Správná odpověď je za Bé.", "Série iks."]);
    }

    #[test]
    fn a_right_answer_to_a_question_that_asks_when_reads_a_time_as_the_question_does() {
        let question = line("V kolik začíná koncert?", &["19.30", "20.15", "21.00"]);
        let right = right_of("V kolik začíná koncert?", &["19.30", "20.15", "21.00"], &[1]);
        assert_eq!(words(&right.parts()), ["Správná odpověď je za Bé.", "dvacet patnáct."]);
        assert_eq!(words(&right.parts())[1], words(&question.parts())[4]);
    }

    #[test]
    fn several_right_answers_among_the_whole_list_are_said_each_after_its_letter() {
        let right = right_of("Kde?", &["Praha", "Brno", "Ostrava"], &[0, 2]);
        assert_eq!(words(&right.parts()), ["Správné odpovědi jsou:", "Á.", "Praha.", "Cé.", "Ostrava."]);
        assert!(right_of("Kde?", &["Praha", "", "Ostrava"], &[1]).is_empty(), "a blank right answer says nothing");
    }

    #[test]
    fn a_right_answer_line_names_the_same_clip_whether_it_sends_the_whole_list_or_only_the_right_ones() {
        let old = Line { correct: true, ..line("", &["", "Praha", ""]) };
        assert_eq!(right_of("Kde?", &["Brno", "Praha", "Ostrava"], &[1]).clip_name(), old.clip_name());
    }

    #[test]
    fn a_checked_line_keeps_only_right_places_among_its_answers() {
        let checked = right_of("Kde?", &["Brno", "Praha", "", ""], &[7, 1, 1, 3]).checked();
        assert_eq!((checked.answers.len(), checked.right.as_slice()), (2, [1].as_slice()));
    }

    #[test]
    fn a_right_answer_line_whose_right_places_all_fall_off_its_answers_says_none_of_them() {
        let checked = right_of("Kde?", &["Praha", "Brno", ""], &[2]).checked();
        assert!(checked.parts().is_empty(), "{:?}", words(&checked.parts()));
    }

    #[test]
    fn a_title_is_said_first_as_a_sentence_of_its_own() {
        let info = Line { title: "Kolo 2".into(), ..line("Zeměpis\na dějepis", &[]) };
        assert_eq!(words(&info.parts()), ["Kolo dva.", "Zeměpis a dějepis."]);
        assert_eq!(info.parts()[0].pause_ms, PAUSE_AFTER_TITLE_MS);
        assert_eq!(words(&Line { title: "Přestávka".into(), ..line("", &[]) }.parts()), ["Přestávka."]);
    }

    #[test]
    fn a_line_is_said_as_spoken_words() {
        assert_eq!(line("Kdy skončila 2. světová válka?", &["1945", "1918"]).words(), "Kdy skončila druhá světová válka? Á. tisíc devět set čtyřicet pět. Bé. tisíc devět set osmnáct.");
    }

    #[test]
    fn a_part_ends_as_a_sentence_and_one_with_nothing_to_say_is_passed_over() {
        assert_eq!(words(&line("Hlavní město Francie –", &["Paříž,", "-", "Lyon"]).parts()), ["Hlavní město Francie.", "Á.", "Paříž.", "Cé.", "Lyon."]);
        assert_eq!(words(&line("Kdo napsal „Babičku“", &[]).parts()), ["Kdo napsal „Babičku“."]);
        assert_eq!(words(&line("Řekl „Ahoj!“", &[]).parts()), ["Řekl „Ahoj!“"]);
        assert!(line("?", &["–", "…"]).is_empty());
    }

    #[test]
    fn words_are_on_one_line_without_control_characters() {
        assert_eq!(line("  Kolik\n nohou\0má\tpavouk? ", &[]).words(), "Kolik nohou má pavouk?");
        assert_eq!(cleaned(&"a".repeat(MAX_TEXT_CHARS + 10)).chars().count(), MAX_TEXT_CHARS);
    }

    #[test]
    fn each_part_says_at_most_the_longest_text_cut_after_a_whole_word() {
        let parts = line(&"7".repeat(MAX_TEXT_CHARS), &["Sedm"]).parts();
        let said = &parts[0].words;
        assert!(said.chars().count() <= MAX_TEXT_CHARS + 1, "{} chars", said.chars().count());
        assert!(said.trim_end_matches('.').ends_with("sedm"), "cut after a whole word: {said}");
        assert_eq!(bounded("krátká věta".into()), "krátká věta");
    }

    #[test]
    fn a_clip_is_named_by_what_it_says_and_how() {
        let name = line("Kolik nohou má pavouk?", &["Osm"]).clip_name();
        assert_eq!(name, line(" Kolik  nohou má\npavouk? ", &["Osm "]).clip_name());
        assert_ne!(name, line("Kolik nohou má moucha?", &["Osm"]).clip_name());
        assert_ne!(name, line("Kolik nohou má pavouk?", &[]).clip_name());
        assert_ne!(name, Line { voice: 1, ..line("Kolik nohou má pavouk?", &["Osm"]) }.clip_name());
        assert_ne!(name, Line { speed: 90, ..line("Kolik nohou má pavouk?", &["Osm"]) }.clip_name());
        assert_ne!(name, Line { language: QuizLanguage::En, ..line("Kolik nohou má pavouk?", &["Osm"]) }.clip_name());
        assert!(name.ends_with(".wav") && name.len() == 68);
    }
}
