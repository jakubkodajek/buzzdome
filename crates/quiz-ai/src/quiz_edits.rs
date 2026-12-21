//! Changes a model on this computer makes to the quiz open in Studio, for
//! the AI panel (docs/ai-assistants.md): whatever the editor can change. The
//! model reads the quiz as `quiz.json` writes it, its slides numbered from 1
//! (`quiz_view`), and answers with changes (`edits_schema`): slides added,
//! edited, deleted or moved, and the quiz's own fields (title, theme,
//! settings, sounds, welcome screen, categories). They are read leniently
//! (`read_edits`) and made into `QuizChange`s against the slides' ids
//! (`resolve`), which the editor applies as one undo step: each slide and
//! value is read by the quiz model itself, so what the model writes is what
//! a quiz file may hold, and a change it cannot read is left out.

use quiz_core::{AnswerMode, Category, Problem, Pronunciation, Quiz, QuizLanguage, QuizSettings, QuizSounds, Slide, SlideStyle, ValidationError, Welcome, MAX_ANSWERS};
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use ts_rs::TS;

/// Most changes one reply makes.
pub const MAX_CHANGES: usize = 200;

/// Most slides one reply adds; the rest are left out.
pub const MAX_ADDED_SLIDES: usize = 500;

/// Characters of a slide's JSON shown in full while the view has room;
/// the rest are shown in short (`short_slide`).
const SHORT_SLIDE_CHARS: usize = 120;
/// Characters a slide's line takes besides the slide: its number and its end.
const LINE_START: usize = 6;

/// What the model is told about how a quiz is written: the slide types and
/// their fields, and the fields of the quiz's settings, sounds, welcome
/// screen, categories and slide styles as the quiz model describes them.
pub fn format_guide() -> String {
    use quiz_core::text_limits::{
        MAX_ANSWER_CHARS, MAX_NOTES_CHARS, MAX_PRONUNCIATIONS, MAX_PRONUNCIATION_CHARS, MAX_QUESTION_CHARS, MAX_QUIZ_TITLE_CHARS, MAX_SLIDE_TEXT_CHARS, MAX_TITLE_CHARS,
    };
    let everyone = AnswerMode::Everyone.answer_limits();
    format!(
        "Slides, as quiz.json writes them:\n\
         - Question: {{\"type\":\"question\",\"text\":\"...\",\"mode\":\"everyone\" or \"fastestFinger\",\"answers\":[\"...\"],\
         \"correct\":[{{\"answer\":0}}],\"timeLimitS\":30,\"points\":100,\"pointsEnd\":null,\"penalty\":0,\"readAs\":\"\"}}. \
         \"everyone\": every team presses A to D, {}-{} answers. \"fastestFinger\": the first team to buzz answers aloud and \
         the quizmaster judges, 0-{} answers shown at the reveal. \"correct\" lists the right answers by their index from 0 \
         (\"share\": percent of the points, 100 when left out). \"timeLimitS\": seconds, 0 for no clock. \"points\" fall to \
         \"pointsEnd\" as the clock runs when it is set. \"penalty\": points taken for a wrong answer. \"readAs\": how the voice \
         reads the question, empty for its text. For a new question you may write \"reason\" (the fact that answers it, kept \
         in the notes), then \"right\" (the correct answer) and \"wrong\" (the wrong answers) in place of \"answers\" and \"correct\".\n\
         - Billboard: {{\"type\":\"billboard\",\"title\":\"...\",\"text\":\"...\"}}: a round's title or an announcement.\n\
         - Explanation: {{\"type\":\"explanation\",\"text\":\"...\"}}: explains the answer of the question before it.\n\
         - End of round: {{\"type\":\"endOfRound\",\"title\":\"...\"}}: ends a round and shows the scores.\n\
         - Final: {{\"type\":\"final\",\"title\":\"...\"}}: the final ranking, at the end of the quiz.\n\
         Every slide may also have \"notes\" (only the quizmaster sees them), \"picture\": file, \"video\": {{\"file\": file}}, \
         \"sound\": {{\"file\": file}}, \"background\": {{\"file\": file}}, \"category\": a category's id, and \"style\" (below). \
         A file is \"attachment:N\" for the quizmaster's attachment N, or a file the quiz already uses (\"media/...\"). A slide \
         has a picture or a video, not both; an end of round and the final have neither.\n\
         {}\n\
         Longest texts: quiz title {MAX_QUIZ_TITLE_CHARS}, question {MAX_QUESTION_CHARS}, answer {MAX_ANSWER_CHARS}, \
         slide title {MAX_TITLE_CHARS}, slide text {MAX_SLIDE_TEXT_CHARS}, notes {MAX_NOTES_CHARS} characters.\n\
         The quiz's own fields: \"title\", \"theme\" (one of the themes listed), \"settings\", \"sounds\", \"welcome\", \"categories\" (named looks: a slide with \"category\" takes on its style and background), \
         \"pronunciations\" ([{{\"word\":\"Connery\",\"sayAs\":\"Koneri\"}}]: how the voice says a word it reads wrongly, wherever it reads it; \
         a whole word, in small or capital letters alike, but a word of one letter or all in capitals only as written (\"NATO\" is not \"nato\"); \
         an inflected form needs its own entry; two entries for one word are one, the first kept; at most {MAX_PRONUNCIATIONS} entries of {MAX_PRONUNCIATION_CHARS} characters; \
         a list is the whole list as it is to be (a value that is no list changes nothing), and \"addPronunciations\" and \"removePronunciations\" change single entries).\n\
         A slide takes on a category's look when its \"category\" changes; to apply a changed category again, set \"category\" to null \
         in one change and to the id in the next. Leave a sound's \"gainDb\" 0 (the quizmaster's Normalize sets it), and give a \
         sound or video a \"part\" only with times the quizmaster gives: you cannot tell how long a file is.\n\
         {}\n\
         {}\n\
         Fields of the quiz, of a slide's files and of its style (a field left out keeps its default; colours are \"#rrggbb\"; a \"font\" is one installed on the computer, else the theme's is used):\n{}",
        everyone.fewest,
        everyone.most,
        MAX_ANSWERS,
        layout_guide(),
        reading_guide(),
        text_size_guide(),
        [
            ("settings", schema_of::<QuizSettings>()),
            ("sounds", schema_of::<QuizSounds>()),
            ("welcome", schema_of::<Welcome>()),
            ("categories[]", json!({ "type": "object", "properties": { "id": { "type": "string" }, "name": { "type": "string" }, "background": { "const": "as a slide's" }, "style": { "const": "as a slide's" } } })),
            ("style", schema_of::<SlideStyle>()),
            ("video", schema_of::<quiz_core::VideoClip>()),
            ("sound", schema_of::<quiz_core::SoundClip>()),
            ("background", schema_of::<quiz_core::Background>()),
        ]
        .iter()
        .map(|(name, schema)| format!("- {name}: {}", outline(schema, schema, 0)))
        .chain(std::iter::once(sound_moments()))
        .collect::<Vec<_>>()
        .join("\n")
    )
}

/// How the quiz is read aloud: its settings, and what a question's
/// "readAs" and the pronunciation list are for.
fn reading_guide() -> String {
    use quiz_core::{FIRST_MALE_VOICE, MAX_VOICE};
    format!(
        "Reading aloud, by the quiz's settings: \"readAloud\" (\"off\", \"question\", or \"questionAndAnswers\" with each \
         answer after its letter), \"readCorrectAnswer\" (the right answer once shown), \"readInfoSlides\" (billboards and \
         explanations), \"language\" (\"cs\" or \"en\": the language the quiz is written in), \"voice\" (0-{last_female} sound \
         female, {FIRST_MALE_VOICE}-{MAX_VOICE} male), \"voiceSpeed\" (percent of the voice's own pace) and \"clockAfterReading\" \
         (a question's clock starts once it is read). A question's \"readAs\" changes how that one question is said; a word read \
         wrongly everywhere (a foreign name) goes into \"pronunciations\" instead. Numbers, dates, units and common \
         abbreviations are said by the voice itself.",
        last_female = FIRST_MALE_VOICE - 1,
    )
}

/// How a text's size is written, and the editor's text levels (normal
/// text and headings 1 to 4) in it.
fn text_size_guide() -> String {
    use quiz_core::{stored_text_size, NORMAL_TEXT_PX, TEXT_LEVELS, TEXT_PX};
    let px = |name: &str| TEXT_PX.iter().find(|(text, _)| *text == name).map_or(NORMAL_TEXT_PX, |(_, px)| *px);
    let drawn = [("a title", "title"), ("an end of round's or the final's title", "smallTitle"), ("a question", "question"), ("a question beside a picture or video", "mediaQuestion"), ("a slide's text or a text box", "text"), ("an explanation", "explanation"), ("an answer", "answer")]
        .iter()
        .map(|(what, name)| format!("{what} {} px", px(name)))
        .collect::<Vec<_>>()
        .join(", ");
    let levels = TEXT_LEVELS
        .iter()
        .filter(|(name, ..)| *name != "normal")
        .map(|(name, shown, bold)| {
            let on = |name: &str| stored_text_size(*shown, px(name)).map_or_else(|| "-".to_string(), |size| size.to_string());
            format!("{} {shown} % (size {} on a slide's text, {} on a question, {} on a title{})", name.to_uppercase(), on("text"), on("question"), on("title"), if *bold { ", bold" } else { "" })
        })
        .collect::<Vec<_>>()
        .join("; ");
    format!(
        "A text's \"size\" is in percent of the size the theme draws that text at, in stage pixels: {drawn}. The editor's \
         text styles are sizes in percent of normal text ({NORMAL_TEXT_PX} px), as in Markdown: {levels}. So a size is the \
         percent wanted times {NORMAL_TEXT_PX} divided by the text's own pixels, rounded."
    )
}

/// How a slide's free layout is written: its objects, and the parts of
/// each slide type that it places.
fn layout_guide() -> String {
    use quiz_core::{SlideType, MAX_LAYOUT_ITEMS, STAGE_HEIGHT, STAGE_WIDTH};
    let name = |value: Value| value.as_str().unwrap_or_default().to_string();
    let parts = SlideType::ALL
        .into_iter()
        .filter(|kind| !kind.parts().is_empty())
        .map(|kind| {
            let parts: Vec<String> = kind.parts().iter().filter_map(|part| serde_json::to_value(part).ok()).map(name).collect();
            format!("{}: {}", serde_json::to_value(kind).map(name).unwrap_or_default(), parts.join(", "))
        })
        .collect::<Vec<_>>()
        .join("; ");
    format!(
        "Only when asked to place things freely, a slide that is no end of round or final may have \"layout\": the objects it shows \
         anywhere on the {STAGE_WIDTH}x{STAGE_HEIGHT} stage, each over those before it, at most {MAX_LAYOUT_ITEMS}. Each is \
         {{\"x\":..,\"y\":..,\"w\":..,\"h\":..}} in stage pixels from the top left, with one of {{\"kind\":\"part\",\"part\": a part of the \
         slide}}, {{\"kind\":\"picture\",\"file\": file}} or {{\"kind\":\"text\",\"text\":\"...\",\"style\": as style.text}} (in the theme's font and colour of a slide's text, kept \
         to the left unless its style sets \"align\"). The parts \
         ({parts}; media is the slide's picture or video, explained the question an explanation explains) keep their texts in \
         the slide's fields; a part left out is drawn in a fixed default frame for the slide's type, under the rest. On a \
         question keep the answers above y 910: the buzz bar and the joker strip slide in over the stage's foot, and the \
         answers are lifted clear of them. A text shrinks to fit its box. \"layout\" is written whole; null lays the slide out by its type again."
    )
}

/// What each moment of the show (`sounds.slots`) can play: nothing, a
/// sound file of the quiz, or one of the app's own sounds by its id: the
/// effects at the effects' moments, the music at the music's.
fn sound_moments() -> String {
    let name = |slot: quiz_core::SoundSlot| serde_json::to_value(slot).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
    let kind = |music: bool| {
        let slots: Vec<quiz_core::SoundSlot> = quiz_core::SoundSlot::ALL.into_iter().filter(|slot| slot.is_music() == music).collect();
        let ids = slots.first().map(|slot| slot.playable().join("|")).unwrap_or_default();
        format!("{} take {ids}", slots.into_iter().map(name).collect::<Vec<_>>().join(", "))
    };
    format!("- sounds.slots.<moment>: \"none\", {{\"file\": file}} or {{\"builtIn\": id}}: {}; {}", kind(false), kind(true))
}

fn schema_of<T: schemars::JsonSchema>() -> Value {
    serde_json::to_value(schemars::schema_for!(T)).expect("a JSON Schema serializes: it is plain JSON values")
}

/// How deep `outline` goes into objects within objects.
const OUTLINE_DEPTH: usize = 3;

/// A short text of what `schema` (within `root`, for its `$defs`) holds:
/// an object's fields with what each takes, the allowed values of an enum.
fn outline(schema: &Value, root: &Value, depth: usize) -> String {
    let schema = resolved(schema, root);
    if let Some(values) = schema.get("enum").and_then(Value::as_array) {
        return values.iter().map(Value::to_string).collect::<Vec<_>>().join("|");
    }
    if let Some(value) = schema.get("const") {
        return value.to_string();
    }
    for key in ["oneOf", "anyOf"] {
        if let Some(options) = schema.get(key).and_then(Value::as_array) {
            let named: Vec<String> = options.iter().map(|option| outline(option, root, depth)).filter(|text| text != "null").collect();
            return named.join(" or ");
        }
    }
    let kind = match schema.get("type") {
        Some(Value::Array(kinds)) => kinds.iter().filter_map(Value::as_str).find(|kind| *kind != "null").unwrap_or("value").to_string(),
        Some(Value::String(kind)) => kind.clone(),
        _ => "value".to_string(),
    };
    match kind.as_str() {
        "object" if depth < OUTLINE_DEPTH => match schema.get("properties").and_then(Value::as_object) {
            Some(fields) => {
                let fields: Vec<String> = fields.iter().map(|(name, field)| format!("{name}: {}", outline(field, root, depth + 1))).collect();
                format!("{{{}}}", fields.join(", "))
            }
            None => "object".to_string(),
        },
        "array" => format!("[{}]", schema.get("items").map_or_else(|| "value".to_string(), |items| outline(items, root, depth))),
        "integer" | "number" => match (schema.get("minimum"), schema.get("maximum")) {
            (Some(min), Some(max)) => format!("{kind} {min}-{max}"),
            _ => kind,
        },
        _ => kind,
    }
}

/// `schema`, or what its `$ref` points at in `root`.
fn resolved<'a>(schema: &'a Value, root: &'a Value) -> &'a Value {
    match schema.get("$ref").and_then(Value::as_str).and_then(|path| path.strip_prefix("#/")) {
        Some(path) => root.pointer(&format!("/{path}")).unwrap_or(schema),
        None => schema,
    }
}

/// The quiz as the model reads it, in at most about `max_chars`
/// characters: its own fields as `quiz.json` writes them, then each slide
/// on a line of its own after its number, from 1, without its id. The
/// selected slide and those nearest it are shown in full while there is
/// room, then in short (`short_slide`); the slides farthest from it are
/// left out when even that does not fit, said by their numbers. Then the
/// slide the quizmaster has selected and the themes the quiz can take.
pub fn quiz_view(quiz: &Quiz, selected: Option<usize>, themes: &[(String, String)], max_chars: usize) -> String {
    let mut own = serde_json::to_value(quiz).expect("a quiz serializes");
    if let Some(fields) = own.as_object_mut() {
        fields.remove("slides");
        fields.remove("schemaVersion");
    }
    let mut head = format!("The quiz now: {own}");
    // The quiz's own fields take at most a third: categories then by their id and name, and the rest cut.
    let most = max_chars / 3;
    if head.len() > most {
        own["categories"] = json!(quiz.categories.iter().map(|c| json!({ "id": c.id, "name": c.name })).collect::<Vec<_>>());
        head = format!("The quiz now: {own}");
    }
    if head.len() > most {
        head = format!("{}… (shortened)", head.chars().take(most).collect::<String>());
    }
    let mut left = max_chars.saturating_sub(head.len());
    // Nearest the selected slide first (the start when none is), so what the quizmaster works on is seen best.
    let centre = selected.filter(|index| *index < quiz.slides.len()).unwrap_or(0);
    let mut order: Vec<usize> = (0..quiz.slides.len()).collect();
    order.sort_by_key(|index| index.abs_diff(centre));
    let mut shown: Vec<Option<String>> = vec![None; quiz.slides.len()];
    for index in order {
        let full = slide_json(&quiz.slides[index]).to_string();
        let short = short_slide(&quiz.slides[index]);
        // Its number and the line's end take a few characters too.
        let line = if full.len() + LINE_START <= left { full } else if short.len() + LINE_START <= left { short } else { continue };
        left -= line.len() + LINE_START;
        shown[index] = Some(line);
    }
    let mut lines = vec![head];
    if quiz.slides.is_empty() {
        lines.push("It has no slides yet.".to_string());
    }
    let mut missing: Option<(usize, usize)> = None;
    let tell_missing = |lines: &mut Vec<String>, missing: &mut Option<(usize, usize)>| {
        if let Some((from, to)) = missing.take() {
            lines.push(if from == to { format!("{from}. (not shown: the quiz is too long to show whole)") } else { format!("{from}-{to}. (not shown: the quiz is too long to show whole)") });
        }
    };
    for (number, line) in (1..).zip(&shown) {
        match line {
            Some(line) => {
                tell_missing(&mut lines, &mut missing);
                lines.push(format!("{number}. {line}"));
            }
            None => missing = Some((missing.map_or(number, |(from, _)| from), number)),
        }
    }
    tell_missing(&mut lines, &mut missing);
    if let Some(index) = selected.filter(|index| *index < quiz.slides.len()) {
        lines.push(format!("The quizmaster has slide {} selected.", index + 1));
    }
    if !themes.is_empty() {
        let names: Vec<String> = themes.iter().map(|(id, name)| format!("\"{id}\" ({name})")).collect();
        lines.push(format!("Themes the quiz can take (\"theme\"): {}.", names.join(", ")));
    }
    lines.join("\n")
}

/// Most characters of the installed fonts' names the model is told.
const MAX_FONT_CHARS: usize = 3_000;

/// The fonts installed on this computer, which a style's `font` can name,
/// in at most `MAX_FONT_CHARS` characters; none when there are none.
pub fn fonts_line(fonts: &[String]) -> Option<String> {
    let mut names = String::new();
    for font in fonts {
        if names.len() + font.len() + 2 > MAX_FONT_CHARS {
            break;
        }
        if !names.is_empty() {
            names.push_str(", ");
        }
        names.push_str(font);
    }
    (!names.is_empty()).then(|| format!("Fonts installed on this computer (a style's \"font\"): {names}."))
}

/// A slide as `quiz.json` writes it, without its id.
fn slide_json(slide: &Slide) -> Value {
    let mut value = serde_json::to_value(slide).expect("a slide serializes");
    if let Some(fields) = value.as_object_mut() {
        fields.remove("id");
    }
    value
}

/// A slide in short: its type and the start of its text.
fn short_slide(slide: &Slide) -> String {
    let value = slide_json(slide);
    let text: String = ["text", "title"].iter().find_map(|key| value.get(*key).and_then(Value::as_str)).unwrap_or_default().chars().take(SHORT_SLIDE_CHARS).collect();
    json!({ "type": value["type"], "text": text, "shortened": true }).to_string()
}

/// The JSON Schema of the model's reply: the changes and a summary for the
/// quizmaster. Small, so models of a few billion parameters keep to it; a
/// slide and the fields to set are objects of the quiz's format, which
/// `format_guide` describes.
pub fn edits_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "changes": {
                "type": "array",
                "maxItems": MAX_CHANGES,
                "items": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["add", "edit", "delete", "move", "quiz"] },
                        "after": { "type": "integer", "minimum": 0 },
                        "set": { "type": "object" },
                        "slide": { "type": "integer", "minimum": 1 },
                        "slides": { "type": "array", "items": { "type": "object" } }
                    },
                    "required": ["action"]
                }
            },
            "summary": { "type": "string" }
        },
        "required": ["changes", "summary"]
    })
}

/// What a change does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Add,
    Edit,
    Delete,
    Move,
    Quiz,
}

/// A change as the model wrote it, slides by their number from 1.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ModelChange {
    pub action: Option<Action>,
    pub slide: Option<usize>,
    /// Where added slides go, or a slide moves to: after this slide, 0 for the start.
    pub after: Option<usize>,
    pub set: Map<String, Value>,
    pub slides: Vec<Map<String, Value>>,
}

/// The changes and the summary the model wrote.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ModelEdits {
    pub changes: Vec<ModelChange>,
    pub summary: String,
    /// Changes written that are not in `changes`: not a change at all, or past `MAX_CHANGES`.
    pub unread: usize,
}

impl ModelChange {
    /// The change in `value`, read field by field: a number may be written
    /// as text, a slide or the fields to set as the only one of a list.
    fn read(value: &Value) -> Option<ModelChange> {
        let object = value.as_object()?;
        let number = |key: &str| match object.get(key) {
            Some(Value::Number(n)) => n.as_u64().and_then(|n| usize::try_from(n).ok()),
            Some(Value::String(s)) => s.trim().parse().ok(),
            _ => None,
        };
        let action = match object.get("action").and_then(Value::as_str).map(|a| a.trim().to_ascii_lowercase()).as_deref() {
            Some("add" | "insert") => Some(Action::Add),
            Some("edit" | "change" | "update") => Some(Action::Edit),
            Some("delete" | "remove") => Some(Action::Delete),
            Some("move") => Some(Action::Move),
            Some("quiz") => Some(Action::Quiz),
            _ => None,
        };
        let objects = |key: &str| match object.get(key) {
            Some(Value::Array(items)) => items.iter().filter_map(Value::as_object).cloned().collect(),
            Some(Value::Object(one)) => vec![one.clone()],
            _ => Vec::new(),
        };
        let set = match object.get("set") {
            Some(Value::Object(set)) => set.clone(),
            Some(Value::Array(items)) => items.iter().find_map(Value::as_object).cloned().unwrap_or_default(),
            _ => Map::new(),
        };
        Some(ModelChange { action, slide: number("slide"), after: number("after"), set, slides: objects("slides") })
    }
}

/// Most places in a reply where the changes' JSON is looked for: prose
/// before it rarely has more braces than this.
pub(crate) const JSON_STARTS: usize = 64;

/// The changes the model wrote as `content` (without a reasoning model's
/// thinking): the first JSON value from where a `{` or `[` begins that
/// holds changes, so a code block's fences or a sentence around it does
/// not hide it. None when there is none.
pub fn read_edits(content: &str) -> Option<ModelEdits> {
    let edits = |value: Value| -> Option<ModelEdits> {
        let (list, summary) = match value {
            // A bare list is the changes only when it holds one: a list in prose (slides [1, 2]) is not.
            Value::Array(list) if list.iter().any(|item| item.get("action").is_some()) => (list, String::new()),
            Value::Object(mut object) => match object.remove("changes")? {
                Value::Array(list) => (list, object.get("summary").and_then(Value::as_str).unwrap_or_default().trim().to_string()),
                _ => return None,
            },
            _ => return None,
        };
        let changes: Vec<ModelChange> = list.iter().filter_map(ModelChange::read).take(MAX_CHANGES).collect();
        Some(ModelEdits { unread: list.len() - changes.len(), changes, summary })
    };
    content
        .match_indices(['{', '['])
        .take(JSON_STARTS)
        .find_map(|(start, _)| serde_json::Deserializer::from_str(&content[start..]).into_iter::<Value>().next()?.ok().and_then(edits))
}

/// What marks the start of a change in the model's text.
const CHANGE_KEY: &str = "\"action\"";

/// How many changes the model began in `content` after its first `from`
/// bytes, which were counted before: the panel counts as the model writes,
/// without reading the whole text again each time.
pub fn changes_begun(content: &str, from: usize) -> usize {
    // A key that the last piece cut in two is counted now.
    let mut start = from.saturating_sub(CHANGE_KEY.len() - 1).min(content.len());
    while !content.is_char_boundary(start) {
        start -= 1;
    }
    content[start..].matches(CHANGE_KEY).count()
}

/// A change to the quiz, as the editor applies it (`history.ts`), by the
/// slides' ids. The changes are made in order, each on the quiz the ones
/// before it left (`apply`).
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum QuizChange {
    /// New slides after the slide `after` (none: at the start). Their ids
    /// are this reply's own (`NEW_ID_PREFIX`), which a later change may
    /// name as its `after`; the quiz gives them ids of its own.
    #[serde(rename_all = "camelCase")]
    InsertSlides { after: Option<String>, slides: Vec<Slide> },
    /// The slide with this id, changed.
    #[serde(rename_all = "camelCase")]
    ReplaceSlide { slide: Box<Slide> },
    #[serde(rename_all = "camelCase")]
    RemoveSlide { id: String },
    /// The slide `id` after the slide `after` (none: at the start).
    #[serde(rename_all = "camelCase")]
    MoveSlide { id: String, after: Option<String> },
    #[serde(rename_all = "camelCase")]
    SetTitle { title: String },
    #[serde(rename_all = "camelCase")]
    SetTheme { theme: String },
    #[serde(rename_all = "camelCase")]
    SetSettings { settings: QuizSettings },
    #[serde(rename_all = "camelCase")]
    SetSounds { sounds: QuizSounds },
    #[serde(rename_all = "camelCase")]
    SetWelcome { welcome: Welcome },
    /// The quiz's categories, the whole list as it is to be: the editor
    /// adds, changes and removes them by id.
    #[serde(rename_all = "camelCase")]
    SetCategories { categories: Vec<Category> },
    /// The quiz's pronunciation list, the whole list as it is to be
    /// (`Quiz::pronunciations`). A model may also change single entries
    /// (`addPronunciations`, `removePronunciations`): they are made into
    /// the whole list here.
    #[serde(rename_all = "camelCase")]
    SetPronunciations { pronunciations: Vec<quiz_core::Pronunciation> },
}

/// What the ids of slides added by a reply start with, before the quiz
/// gives them its own.
pub const NEW_ID_PREFIX: &str = "ai-new-";

/// The changes the editor applies, and how many of the model's it left out.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Resolved {
    pub changes: Vec<QuizChange>,
    pub left_out: usize,
    /// Values the changes made wrote that the quiz model could not read,
    /// so the changed slide or field goes without them (a size past its
    /// range, say), as `Quiz::read_json` lists them (`ReadQuiz::dropped`).
    /// A slide added is named "new N", N counting the slides added.
    pub dropped: Vec<ValidationError>,
    /// The entries of `dropped` on a slide added, by their place in it,
    /// each with the id the reply gives that slide (`NEW_ID_PREFIX`),
    /// which `apply_resolved` names them by.
    pub dropped_on_added: Vec<(usize, String)>,
}

/// An attachment as a slide can show it: its reference in the draft, and
/// whether it is a video, a picture or a sound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachedFile {
    pub reference: String,
    pub kind: quiz_core::MediaKind,
}

/// What `edits` change in `quiz`, as `QuizChange`s by the slides' ids:
/// slides numbered as `quiz_view` showed them, attachments (`attachment:N`
/// in a file field) as `attachments` has them in the draft, a theme only
/// one of `themes`. The changes are made one by one on a copy of the quiz,
/// so each is said against the quiz as the ones before it left it: a
/// second edit of a slide builds on the first, slides added at one place
/// follow each other in the order written, and a place after a slide
/// deleted is after the slide that was before it. A slide or value the
/// quiz model cannot read, a change of a slide that is not there, and a
/// change that changes nothing are left out. Added slides go after the
/// selected slide when the model says nowhere. `seed` shuffles the answers
/// of a question written with `right` and `wrong`.
pub fn resolve(quiz: &Quiz, edits: &ModelEdits, attachments: &[Option<AttachedFile>], selected: Option<usize>, themes: &[String], seed: u64) -> Resolved {
    let mut resolved = Resolved { left_out: edits.unread, ..Resolved::default() };
    let mut shuffle = Shuffler(seed | 1);
    let id_of = |number: usize| number.checked_sub(1).and_then(|i| quiz.slides.get(i)).map(|slide| slide.id.clone());
    let mut working = quiz.clone();
    let mut ids = Ids::kept();
    // A slide deleted: the slide that was before it then (none: the start).
    let mut deleted: HashMap<String, Option<String>> = HashMap::new();
    // The last slide added at a place, so the next one added there follows it.
    let mut last_added: HashMap<Option<String>, String> = HashMap::new();
    let mut added = 0;
    let mut slides_added = 0;
    // The categories change first, so a slide added in the same reply takes on its new category's look.
    let sets_categories = |change: &&ModelChange| change.action == Some(Action::Quiz) && change.set.contains_key("categories");
    let ordered = edits.changes.iter().filter(sets_categories).chain(edits.changes.iter().filter(|change| !sets_categories(change)));
    // Slides whose id another slide has too (a quiz written so, which its
    // check reports): a change aimed at one, found by its id, would change
    // or remove the other, so it is left out.
    let repeated = |number: usize| {
        let at = number.min(quiz.slides.len()).checked_sub(1).and_then(|i| quiz.slides.get(i));
        at.is_some_and(|slide| quiz.slides.iter().filter(|other| other.id == slide.id).count() > 1)
    };
    for change in ordered {
        let aimed = match change.action {
            Some(Action::Add) => vec![change.after.or(change.slide).unwrap_or_else(|| selected.map_or(quiz.slides.len(), |index| index + 1))],
            Some(Action::Edit | Action::Delete | Action::Move) => change.slide.into_iter().chain(change.after.filter(|_| change.action == Some(Action::Move))).collect(),
            Some(Action::Quiz) | None => Vec::new(),
        };
        if aimed.into_iter().any(repeated) {
            resolved.left_out += 1;
            continue;
        }
        // After slide `number`: 0 is the start, past the end is the end; after a slide deleted, after the one before it.
        // The places on the way, from the slide named to the one it now means.
        let places = |number: usize| -> Vec<Option<String>> {
            let mut at = vec![if number == 0 { None } else { id_of(number.min(quiz.slides.len())) }];
            while let Some(before) = at.last().and_then(Option::as_ref).and_then(|id| deleted.get(id)) {
                at.push(before.clone());
            }
            at
        };
        let place = |number: usize| -> Option<String> { places(number).pop().flatten() };
        // What the change wrote that did not read: on a slide (by its name), or of the quiz.
        // A slide added also has the id the reply gives it.
        let mut pending: Vec<(String, Option<String>, Vec<Problem>)> = Vec::new();
        let mut quiz_dropped: Vec<ValidationError> = Vec::new();
        let is_there = |id: &String| working.slides.iter().any(|slide| slide.id == *id);
        let made: Vec<QuizChange> = match change.action {
            Some(Action::Add) => {
                let readable: Vec<(Slide, Vec<Problem>)> = change.slides.iter().filter_map(|written| new_slide(written, attachments, &working.categories, &mut shuffle)).collect();
                // Slides past MAX_ADDED_SLIDES are left out: a change that loses some counts as left out.
                let room = MAX_ADDED_SLIDES - slides_added;
                if readable.len() > room && room > 0 {
                    resolved.left_out += 1;
                }
                let slides: Vec<Slide> = readable
                    .into_iter()
                    .take(room)
                    .map(|(mut slide, problems)| {
                        added += 1;
                        let name = format!("new {}", slides_added + pending.len() + 1);
                        slide.id = (added..).map(|k| format!("{NEW_ID_PREFIX}{k}")).find(|id| !quiz.slides.iter().any(|s| s.id == *id)).expect("an id is free");
                        added = slide.id[NEW_ID_PREFIX.len()..].parse().unwrap_or(added);
                        pending.push((name, Some(slide.id.clone()), problems));
                        slide
                    })
                    .collect();
                slides_added += slides.len();
                let keys = places(change.after.or(change.slide).unwrap_or_else(|| selected.map_or(quiz.slides.len(), |index| index + 1)));
                // After the last slide added at the place named, also when its slide was deleted
                // since, or else at a place it now means.
                let after = keys.iter().find_map(|key| last_added.get(key).filter(|id| is_there(id)).cloned()).or_else(|| keys.last().cloned().flatten());
                if let Some(last) = slides.last() {
                    for key in keys {
                        last_added.insert(key, last.id.clone());
                    }
                }
                if slides.is_empty() { Vec::new() } else { vec![QuizChange::InsertSlides { after, slides }] }
            }
            Some(Action::Edit) => change
                .slide
                .and_then(id_of)
                .and_then(|id| working.slides.iter().find(|slide| slide.id == id))
                .and_then(|slide| edited_slide(slide, &change.set, attachments, &working.categories, &mut shuffle))
                .map(|(edited, problems)| {
                    pending.push((edited.id.clone(), None, problems));
                    vec![QuizChange::ReplaceSlide { slide: Box::new(edited) }]
                })
                .unwrap_or_default(),
            Some(Action::Delete) => match change.slide.and_then(id_of).filter(is_there) {
                Some(id) => {
                    let at = working.slides.iter().position(|slide| slide.id == id).expect("it is there");
                    deleted.insert(id.clone(), at.checked_sub(1).map(|i| working.slides[i].id.clone()));
                    vec![QuizChange::RemoveSlide { id }]
                }
                None => Vec::new(),
            },
            Some(Action::Move) => match (change.slide.and_then(id_of).filter(is_there), change.after) {
                (Some(id), Some(to)) if place(to).as_ref() != Some(&id) => vec![QuizChange::MoveSlide { id, after: place(to) }],
                _ => Vec::new(),
            },
            Some(Action::Quiz) => {
                let (changes, unread) = quiz_changes(&working, &change.set, themes);
                quiz_dropped = unread;
                changes
            }
            None => Vec::new(),
        };
        let mut done = false;
        for mut one in made {
            quiz_dropped.extend(unsafe_media(&one).into_iter().map(ValidationError::of_quiz));
            without_unsafe_media(&mut one);
            let before = working.clone();
            apply_one(&mut working, &one, &mut ids);
            if working == before {
                continue;
            }
            done = true;
            // One change for each slide and each of the quiz's fields, however often the model changes it.
            let same = |earlier: &QuizChange| match (earlier, &one) {
                (QuizChange::ReplaceSlide { slide: a }, QuizChange::ReplaceSlide { slide: b }) => a.id == b.id,
                (QuizChange::InsertSlides { .. } | QuizChange::RemoveSlide { .. } | QuizChange::MoveSlide { .. } | QuizChange::ReplaceSlide { .. }, _) => false,
                (earlier, one) => std::mem::discriminant(earlier) == std::mem::discriminant(one),
            };
            match resolved.changes.iter_mut().find(|earlier| same(earlier)) {
                Some(earlier) => *earlier = one,
                None => resolved.changes.push(one),
            }
        }
        // What the quiz's fields lost is said even when nothing else changed (a word to remove that is not there).
        resolved.dropped.extend(quiz_dropped);
        if !done {
            resolved.left_out += 1;
            continue;
        }
        for (slide, reply_id, problems) in pending {
            for problem in problems {
                if let Some(id) = &reply_id {
                    resolved.dropped_on_added.push((resolved.dropped.len(), id.clone()));
                }
                resolved.dropped.push(ValidationError::on_slide(slide.clone(), problem));
            }
        }
    }
    // A slide keeps only a category the quiz has once the changes are made.
    let categories: HashSet<&str> = working.categories.iter().map(|category| category.id.as_str()).collect();
    let known = |slide: &mut Slide| {
        if slide.category.as_deref().is_some_and(|id| !categories.contains(id)) {
            slide.category = None;
        }
    };
    for change in &mut resolved.changes {
        match change {
            QuizChange::InsertSlides { slides, .. } => slides.iter_mut().for_each(known),
            QuizChange::ReplaceSlide { slide } => known(slide),
            _ => {}
        }
    }
    resolved
}

/// The ids of slides added by a reply as a quiz has them.
struct Ids {
    /// Whether added slides get new ids (`apply`), or keep the reply's (`resolve`).
    fresh: bool,
    renamed: HashMap<String, String>,
    next: usize,
}

impl Ids {
    fn kept() -> Ids {
        Ids { fresh: false, renamed: HashMap::new(), next: 1 }
    }

    fn fresh() -> Ids {
        Ids { fresh: true, renamed: HashMap::new(), next: 1 }
    }

    /// The id an added slide gets in `quiz`.
    fn add(&mut self, quiz: &Quiz, id: &str) -> String {
        if !self.fresh {
            return id.to_string();
        }
        let taken = |candidate: &str| quiz.slides.iter().any(|slide| slide.id == candidate);
        let fresh = (self.next..).map(|n| format!("slide-{n}")).find(|candidate| !taken(candidate)).expect("an id is free");
        self.next = fresh["slide-".len()..].parse::<usize>().map_or(self.next, |n| n + 1);
        self.renamed.insert(id.to_string(), fresh.clone());
        fresh
    }

    /// The id the slide `id` has in the quiz.
    fn of(&self, id: &str) -> String {
        self.renamed.get(id).cloned().unwrap_or_else(|| id.to_string())
    }
}

/// `quiz` with `changes` made one by one, as the editor makes them
/// (`ai-changes.ts`), for an assistant that changes a quiz folder (`mcp.rs`
/// `change_quiz`). Added slides get ids no slide has; a change of a slide
/// that is not there does nothing.
pub fn apply(quiz: &Quiz, changes: &[QuizChange]) -> Quiz {
    applied(quiz, changes).0
}

/// `apply` of `resolved`'s changes, and what they left out
/// (`Resolved::dropped`) with each slide added named by the id the changed
/// quiz gives it, not "new N", so an assistant finds it there.
pub fn apply_resolved(quiz: &Quiz, resolved: &Resolved) -> (Quiz, Vec<ValidationError>) {
    let (changed, ids) = applied(quiz, &resolved.changes);
    let mut dropped = resolved.dropped.clone();
    for (at, reply_id) in &resolved.dropped_on_added {
        let given = ids.of(reply_id);
        if let Some(error) = dropped.get_mut(*at).filter(|_| changed.slides.iter().any(|slide| slide.id == given)) {
            error.slide_id = Some(given);
        }
    }
    (changed, dropped)
}

/// `quiz` with `changes` made, and the ids the slides added got.
fn applied(quiz: &Quiz, changes: &[QuizChange]) -> (Quiz, Ids) {
    let mut quiz = quiz.clone();
    let mut ids = Ids::fresh();
    for change in changes {
        apply_one(&mut quiz, change, &mut ids);
    }
    (quiz, ids)
}

/// `change` made in `quiz`.
fn apply_one(quiz: &mut Quiz, change: &QuizChange, ids: &mut Ids) {
    let place = |slides: &[Slide], after: &Option<String>, ids: &Ids| match after {
        None => Some(0),
        Some(id) => {
            let id = ids.of(id);
            slides.iter().position(|slide| slide.id == id).map(|i| i + 1)
        }
    };
    match change {
        QuizChange::InsertSlides { after, slides } => {
            let at = place(&quiz.slides, after, ids).unwrap_or(quiz.slides.len());
            for (offset, slide) in slides.iter().enumerate() {
                let mut slide = slide.clone();
                slide.id = ids.add(quiz, &slide.id);
                quiz.slides.insert(at + offset, slide);
            }
        }
        // The slide as it is to be: `resolve` gave it its category's look.
        QuizChange::ReplaceSlide { slide } => {
            if let Some(had) = quiz.slides.iter_mut().find(|had| had.id == slide.id) {
                *had = Slide::clone(slide);
            }
        }
        // One slide, as the editor removes it, also of a quiz whose ids repeat.
        QuizChange::RemoveSlide { id } => {
            if let Some(at) = quiz.slides.iter().position(|slide| slide.id == *id) {
                quiz.slides.remove(at);
            }
        }
        QuizChange::MoveSlide { id, after } => {
            if let Some(from) = quiz.slides.iter().position(|slide| slide.id == *id) {
                let moved = quiz.slides.remove(from);
                let at = place(&quiz.slides, after, ids).unwrap_or(quiz.slides.len());
                quiz.slides.insert(at, moved);
            }
        }
        QuizChange::SetTitle { title } => quiz.title = title.clone(),
        QuizChange::SetTheme { theme } => quiz.theme = Some(theme.clone()),
        QuizChange::SetSettings { settings } => quiz.settings = *settings,
        QuizChange::SetSounds { sounds } => quiz.sounds = sounds.clone(),
        QuizChange::SetWelcome { welcome } => quiz.welcome = welcome.clone(),
        QuizChange::SetPronunciations { pronunciations } => quiz.pronunciations = pronunciations.clone(),
        QuizChange::SetCategories { categories } => {
            // As the editor makes it (`ai-changes.ts` `categoryEdits`): those kept stay where they were, changed; new ones go last.
            let listed: HashMap<&str, &Category> = categories.iter().map(|category| (category.id.as_str(), category)).collect();
            let had: HashSet<String> = quiz.categories.iter().map(|category| category.id.clone()).collect();
            let mut now: Vec<Category> = quiz.categories.iter().filter_map(|category| listed.get(category.id.as_str()).map(|c| (*c).clone())).collect();
            now.extend(categories.iter().filter(|category| !had.contains(&category.id)).cloned());
            quiz.categories = now;
            // A slide whose category is gone forgets it and keeps its look, as `history.ts` `removeCategory` does.
            let kept: HashSet<&str> = quiz.categories.iter().map(|category| category.id.as_str()).collect();
            for slide in &mut quiz.slides {
                if slide.category.as_deref().is_some_and(|id| !kept.contains(id)) {
                    slide.category = None;
                }
            }
        }
    }
}

/// A slide added or given a category with the look of its category (the
/// editor's `formatImported`): a background of its own stays.
fn format_imported(slide: Slide, categories: &[Category]) -> Slide {
    match categories.iter().find(|category| Some(&category.id) == slide.category.as_ref()) {
        Some(category) => {
            let background = slide.background.clone();
            let mut formatted = format_like(slide, category);
            formatted.background = background.or(formatted.background);
            formatted
        }
        None => slide,
    }
}

/// `slide` with the look of `category` (the editor's `formatLike`, spec
/// QZ-10): the category's fill and text looks, a question's clock, and its
/// background when it has one. The slide's picture, video and sound stay.
fn format_like(mut slide: Slide, category: &Category) -> Slide {
    use quiz_core::SlideContent;
    let look = &category.style;
    // The looks of the texts the slide shows, as the editor's `styledParts`; the others are cleared.
    let (headline, text, answers) = match slide.content {
        SlideContent::Question(_) => (true, false, true),
        SlideContent::Billboard { .. } => (true, true, false),
        SlideContent::Explanation { .. } => (false, true, false),
        SlideContent::EndOfRound { .. } | SlideContent::Final { .. } => (true, false, false),
    };
    let part = |shown: bool, style: &quiz_core::TextStyle| if shown { style.clone() } else { quiz_core::TextStyle::default() };
    let timer = if slide.content.slide_type().plays().clock_and_reveal { look.timer } else { slide.style.timer };
    slide.style = SlideStyle { fill: look.fill.clone(), headline: part(headline, &look.headline), text: part(text, &look.text), answers: part(answers, &look.answers), timer };
    slide.background = category.background.clone().or(slide.background);
    slide.category = Some(category.id.clone());
    slide
}

/// A new slide from what the model wrote, with the look of its category
/// under the style the model wrote; none when the quiz model cannot read it.
fn new_slide(written: &Map<String, Value>, attachments: &[Option<AttachedFile>], categories: &[Category], shuffle: &mut Shuffler) -> Option<(Slide, Vec<Problem>)> {
    let mut fields = written.clone();
    fields.insert("id".into(), json!(""));
    let mut unread = plain_fields(&mut fields, attachments, shuffle, None);
    unread.extend(unread_in_slide(&Value::Object(fields.clone())));
    let slide: Slide = serde_json::from_value(Value::Object(fields.clone())).ok()?;
    let (slide, cut) = playable(with_category_look(slide, None, true, &fields, categories)?);
    unread.extend(cut);
    Some((slide, unread))
}

/// What of `written`, a slide as the model's change makes it, the quiz
/// model reads without, as reading the slide in a quiz file says
/// (`Quiz::read_value`): a style value past its range, a layout object
/// that does not read, and the like. Its category is checked elsewhere.
fn unread_in_slide(written: &Value) -> Vec<Problem> {
    let quiz = json!({ "schemaVersion": quiz_core::SCHEMA_VERSION, "title": "", "slides": [written] });
    Quiz::read_value(quiz)
        .map(|read| read.dropped.into_iter().map(|error| error.problem).filter(|problem| *problem != Problem::UnknownCategory).collect())
        .unwrap_or_default()
}

/// `slide` with the fields `set` changes (a merge patch: null removes a
/// field), and the look of a category it takes on under the style `set`
/// changes; none when the quiz model cannot read the result. A layout
/// written as no list (one object, a text) is left out, so the slide
/// keeps the layout it has.
fn edited_slide(slide: &Slide, set: &Map<String, Value>, attachments: &[Option<AttachedFile>], categories: &[Category], shuffle: &mut Shuffler) -> Option<(Slide, Vec<Problem>)> {
    let mut patch = set.clone();
    patch.remove("id");
    let mut unread = Vec::new();
    if patch.get("layout").is_some_and(|layout| !layout.is_array() && !layout.is_null()) {
        patch.remove("layout");
        unread.push(Problem::LayoutItemUnread);
    }
    let mut value = serde_json::to_value(slide).ok()?;
    unread.extend(plain_fields(&mut patch, attachments, shuffle, Some(&value)));
    merge(&mut value, &Value::Object(patch.clone()));
    unread.extend(unread_in_slide(&value));
    let mut edited: Slide = serde_json::from_value(value).ok()?;
    edited.id = slide.id.clone();
    let (edited, cut) = playable(with_category_look(edited, slide.category.as_deref(), false, &patch, categories)?);
    unread.extend(cut);
    Some((edited, unread))
}

/// `slide`, which had the category `had`, with the look of a category it
/// takes on as the editor gives it, and then the fields `written` sets
/// (a merge patch, so again is the same) over that look, so what the
/// model wrote with the category stays. A slide `added` keeps a background of its own
/// (`format_imported`, as an imported row); an edited one takes the
/// category's when it has one (`format_like`, as the editor's category
/// field does). A slide that keeps its category keeps its look.
fn with_category_look(slide: Slide, had: Option<&str>, added: bool, written: &Map<String, Value>, categories: &[Category]) -> Option<Slide> {
    let Some(category) = categories.iter().find(|category| Some(&category.id) == slide.category.as_ref()).filter(|_| slide.category.as_deref() != had) else {
        return Some(slide);
    };
    let id = slide.id.clone();
    let formatted = if added { format_imported(slide, categories) } else { format_like(slide, category) };
    let mut value = serde_json::to_value(&formatted).ok()?;
    merge(&mut value, &Value::Object(written.clone()));
    let mut styled: Slide = serde_json::from_value(value).ok()?;
    styled.id = id;
    Some(styled)
}

/// `change` without a media reference outside the quiz's media folder
/// (`drop_unsafe_media` of each part), wherever it has one.
fn without_unsafe_media(change: &mut QuizChange) {
    match change {
        QuizChange::InsertSlides { slides, .. } => slides.iter_mut().for_each(Slide::drop_unsafe_media),
        QuizChange::ReplaceSlide { slide } => slide.drop_unsafe_media(),
        QuizChange::SetCategories { categories } => categories.iter_mut().for_each(Category::drop_unsafe_media),
        QuizChange::SetSounds { sounds } => sounds.drop_unsafe_media(),
        QuizChange::SetWelcome { welcome } => welcome.drop_unsafe_media(),
        QuizChange::RemoveSlide { .. } | QuizChange::MoveSlide { .. } | QuizChange::SetTitle { .. } | QuizChange::SetTheme { .. } | QuizChange::SetSettings { .. } | QuizChange::SetPronunciations { .. } => {}
    }
}

/// The files of `change`, one of the quiz's own fields, outside the
/// quiz's media folder, which `without_unsafe_media` takes out, each as
/// the problem it is (an empty name is no file, so not said). A slide's
/// are said by `playable`.
fn unsafe_media(change: &QuizChange) -> Vec<Problem> {
    let cut = |file: &str| !file.trim().is_empty() && !quiz_core::is_safe_reference(file);
    let issue = |file: &str| quiz_core::media::check_reference(file, &[]).err().unwrap_or(quiz_core::MediaIssue::BadName);
    match change {
        QuizChange::SetCategories { categories } => categories
            .iter()
            .filter_map(|category| category.media().filter(|file| cut(file)).map(|file| Problem::CategoryMedia { name: category.name.trim().to_string(), file: file.to_string(), issue: issue(file) }))
            .collect(),
        QuizChange::SetSounds { sounds } => sounds.files().filter(|(_, file)| cut(file)).map(|(slot, file)| Problem::SoundMedia { slot, file: file.to_string(), issue: issue(file) }).collect(),
        QuizChange::SetWelcome { welcome } => welcome.files().filter(|(_, file)| cut(file)).map(|(place, file)| Problem::WelcomeMedia { place, file: file.to_string(), issue: issue(file) }).collect(),
        _ => Vec::new(),
    }
}

/// `slide` with only the files it can play: each in the quiz's media
/// folder (`Slide::drop_unsafe_media`), a picture or a video but not both,
/// and neither on an end of round or the final; and a free layout only
/// where its type takes one, with at most `MAX_LAYOUT_ITEMS` objects. With
/// it, what was cut that reading the slide (`unread_in_slide`) does not
/// already say: each file outside the media folder (an empty name is no
/// file, so not said), a video written beside a picture, and the layout's
/// objects past the most. A picture, a video or a layout on an end of
/// round or the final is said by reading the slide.
fn playable(mut slide: Slide) -> (Slide, Vec<Problem>) {
    let mut cut = Vec::new();
    for (file, kinds) in slide.media() {
        if !file.trim().is_empty() && !quiz_core::is_safe_reference(file) {
            let issue = quiz_core::media::check_reference(file, kinds).err().unwrap_or(quiz_core::MediaIssue::BadName);
            let problem = Problem::Media { file: file.to_string(), issue };
            if !cut.contains(&problem) {
                cut.push(problem);
            }
        }
    }
    slide.drop_unsafe_media();
    if slide.picture.is_some() && slide.video.take().is_some() && slide.content.slide_type().plays().picture_and_video {
        cut.push(Problem::PictureAndVideo);
    }
    if !slide.content.slide_type().plays().picture_and_video {
        slide.picture = None;
        slide.video = None;
    }
    // A ranking is laid out by its type alone; a free layout has at most its number of objects.
    if slide.content.slide_type().parts().is_empty() {
        slide.layout = None;
    }
    if let Some(items) = slide.layout.as_mut().filter(|items| items.len() > quiz_core::MAX_LAYOUT_ITEMS) {
        items.truncate(quiz_core::MAX_LAYOUT_ITEMS);
        cut.push(Problem::TooManyLayoutItems { max: quiz_core::MAX_LAYOUT_ITEMS });
    }
    (slide, cut)
}

/// RFC 7386 JSON merge patch: `patch`'s fields replace `target`'s, objects
/// are merged, and null removes a field.
fn merge(target: &mut Value, patch: &Value) {
    let Value::Object(patch) = patch else {
        *target = patch.clone();
        return;
    };
    if !target.is_object() {
        *target = Value::Object(Map::new());
    }
    let target = target.as_object_mut().expect("made an object above");
    for (key, value) in patch {
        if value.is_null() {
            target.remove(key);
        } else {
            merge(target.entry(key.clone()).or_insert(Value::Null), value);
        }
    }
}

/// The fields of a slide the model wrote as `quiz.json` writes them: the
/// type names it uses for the others, `question` for the text, `right` and
/// `wrong` as answers in shuffled order with the right one correct,
/// numbers for correct answers, `fastest` for the fastest finger, a file
/// written as `attachment:N` as the attachment's reference, a picture in
/// place of a video and back. `before` is the slide being edited. With
/// them, the files left out because they are none (`files`).
fn plain_fields(fields: &mut Map<String, Value>, attachments: &[Option<AttachedFile>], shuffle: &mut Shuffler, before: Option<&Value>) -> Vec<Problem> {
    if let Some(kind) = fields.get("type").and_then(Value::as_str).map(|kind| kind.trim().to_ascii_lowercase().replace(['_', '-', ' '], "")) {
        let (kind, mode) = match kind.as_str() {
            "fastestfinger" | "fastest" | "buzz" => ("question", Some("fastestFinger")),
            "billboard" | "info" | "section" | "round" | "title" | "announcement" => ("billboard", None),
            "endofround" | "end" | "scores" => ("endOfRound", None),
            "final" | "results" | "ranking" => ("final", None),
            "explanation" => ("explanation", None),
            _ => ("question", None),
        };
        fields.insert("type".into(), json!(kind));
        if let Some(mode) = mode {
            fields.insert("mode".into(), json!(mode));
        }
    }
    let kind = fields.get("type").or_else(|| before.and_then(|b| b.get("type"))).and_then(Value::as_str).unwrap_or("question").to_string();
    if kind == "question" {
        if let Some(text) = fields.remove("question") {
            fields.entry("text").or_insert(text);
        }
    }
    if let Some(seconds) = fields.remove("time").or_else(|| fields.remove("timeLimit")) {
        fields.entry("timeLimitS").or_insert(seconds);
    }
    if let Some(Value::String(mode)) = fields.get("mode") {
        let mode = if mode.to_ascii_lowercase().starts_with("fast") || mode.eq_ignore_ascii_case("buzz") { "fastestFinger" } else { "everyone" };
        fields.insert("mode".into(), json!(mode));
    }
    let reason = fields.remove("reason").and_then(|reason| reason.as_str().map(str::trim).map(str::to_string)).filter(|reason| !reason.is_empty());
    if fields.contains_key("right") {
        let right = fields.remove("right").map(|right| right_text(&right)).unwrap_or_default();
        let wrong: Vec<String> = match fields.remove("wrong") {
            Some(Value::Array(items)) => items.iter().map(text_of).collect(),
            Some(one) => vec![text_of(&one)],
            None => Vec::new(),
        };
        let (answers, has_right) = usable_answers(&right, wrong);
        let order = shuffle.order(answers.len());
        fields.insert("answers".into(), json!(order.iter().map(|&i| &answers[i]).collect::<Vec<_>>()));
        // No right answer to mark: none is correct, and the quiz's check
        // says so, rather than a wrong one marked correct.
        let right_at = order.iter().position(|&i| i == 0).filter(|_| has_right);
        fields.insert("correct".into(), json!(right_at.map(|at| json!({ "answer": at })).into_iter().collect::<Vec<_>>()));
    }
    // A correct answer given alone is a list of one.
    if let Some(one) = fields.get("correct").filter(|c| !c.is_array() && !c.is_null()).cloned() {
        fields.insert("correct".into(), json!([one]));
    }
    // New answers without new correct ones: the correct ones that are still
    // answers stay, found by their text wherever they are now. One whose
    // text is gone stays in its place only among as many answers (reworded).
    if let (Some(Value::Array(answers)), None, Some(Value::Array(had))) = (fields.get("answers"), fields.get("correct"), before.and_then(|b| b.get("correct"))) {
        let old: Vec<String> = before.and_then(|b| b.get("answers")).and_then(Value::as_array).map(|a| a.iter().map(text_of).collect()).unwrap_or_default();
        let new: Vec<String> = answers.iter().map(text_of).collect();
        let same = |a: &str, b: &str| a.trim().to_lowercase() == b.trim().to_lowercase();
        let kept: Vec<Value> = had
            .iter()
            .filter_map(|c| {
                let at = usize::try_from(c.get("answer").and_then(Value::as_u64)?).ok()?;
                let found = old.get(at).and_then(|text| new.iter().position(|answer| same(answer, text)));
                let now = found.or_else(|| (new.len() == old.len() && at < new.len()).then_some(at))?;
                let mut kept = c.clone();
                kept["answer"] = json!(now);
                Some(kept)
            })
            .collect();
        fields.insert("correct".into(), Value::Array(kept));
    }
    if let Some(Value::Array(correct)) = fields.get("correct") {
        // The answers as they will be: those the change sets, or else the slide's own.
        let answers: Vec<String> = fields.get("answers").or_else(|| before.and_then(|b| b.get("answers"))).and_then(Value::as_array).map(|a| a.iter().map(text_of).collect()).unwrap_or_default();
        let read: Vec<Value> = correct.iter().filter_map(|c| correct_answer(c, &answers)).collect();
        if read.is_empty() && !correct.is_empty() {
            // None of them is an answer: the correct answers stay as they are.
            fields.remove("correct");
        } else {
            fields.insert("correct".into(), Value::Array(read));
        }
    }
    let was_question = before.and_then(|b| b.get("type")).and_then(Value::as_str) == Some("question");
    if kind == "question" && !was_question {
        // A new question, or a slide made one, answered as its answers allow when the model gave no mode.
        if !fields.contains_key("mode") {
            let count = fields.get("answers").and_then(Value::as_array).map_or(0, Vec::len);
            let everyone = AnswerMode::Everyone.answer_limits();
            fields.insert("mode".into(), json!(if (everyone.fewest..=everyone.most).contains(&count) { "everyone" } else { "fastestFinger" }));
        }
    }
    if let Some(reason) = reason {
        let notes = fields.get("notes").or_else(|| before.and_then(|b| b.get("notes"))).and_then(Value::as_str).unwrap_or_default().trim().to_string();
        fields.insert("notes".into(), json!(if notes.is_empty() { reason } else { format!("{notes}\n{reason}") }));
    }
    files(fields, attachments)
}

/// The files of a slide's fields: `attachment:N` as the attachment's
/// reference, a clip written as its file alone as `{"file": ...}`, and a
/// slide given a picture loses its video and back. A file written that is
/// none (an attachment the quizmaster did not give, say) is left out, and
/// said in what this returns.
fn files(fields: &mut Map<String, Value>, attachments: &[Option<AttachedFile>]) -> Vec<Problem> {
    let mut unread = Vec::new();
    // A file left out as written: an attachment that is not there is missing; anything else is no file name.
    let left_out = |written: &Value, unread: &mut Vec<Problem>| {
        let text = written.as_str().map_or_else(|| written.to_string(), |text| text.trim().to_string());
        if written.is_null() || text.is_empty() {
            return;
        }
        let issue = if text.starts_with("attachment") { quiz_core::MediaIssue::Missing } else { quiz_core::MediaIssue::BadName };
        unread.push(Problem::Media { file: text, issue });
    };
    let file = |value: &Value| -> Option<String> {
        let text = value.as_str()?.trim();
        let number = text.strip_prefix("attachment").map(|rest| rest.trim_start_matches([':', ' ', '#']));
        match number.and_then(|n| n.parse::<usize>().ok()) {
            Some(n) => n.checked_sub(1).and_then(|i| attachments.get(i)).cloned().flatten().map(|attached| attached.reference),
            None => (!text.is_empty()).then(|| text.to_string()),
        }
    };
    if let Some(n) = fields.remove("attachment") {
        let number = match &n {
            Value::Number(n) => n.as_u64().and_then(|n| usize::try_from(n).ok()),
            Value::String(s) => s.trim().parse().ok(),
            _ => None,
        };
        match number.and_then(|n| n.checked_sub(1)).and_then(|i| attachments.get(i)).cloned().flatten() {
            Some(attached) => {
                match attached.kind {
                    quiz_core::MediaKind::Video => fields.insert("video".into(), json!({ "file": attached.reference })),
                    quiz_core::MediaKind::Audio => fields.insert("sound".into(), json!({ "file": attached.reference })),
                    quiz_core::MediaKind::Image => fields.insert("picture".into(), json!(attached.reference)),
                };
            }
            None if !text_of(&n).trim().is_empty() => left_out(&json!(format!("attachment:{}", text_of(&n).trim())), &mut unread),
            None => {}
        }
    }
    if let Some(picture) = fields.get("picture").filter(|v| !v.is_null()) {
        match file(picture) {
            Some(reference) => {
                fields.insert("picture".into(), json!(reference));
                fields.entry("video").or_insert(Value::Null);
            }
            None => {
                left_out(picture, &mut unread);
                fields.remove("picture");
            }
        }
    }
    for clip in ["video", "sound", "background"] {
        let Some(value) = fields.get(clip).filter(|v| !v.is_null()).cloned() else { continue };
        let written = if value.is_object() { value.get("file").cloned().unwrap_or(Value::Null) } else { value.clone() };
        match file(&written) {
            Some(reference) => {
                let mut object = value.as_object().cloned().unwrap_or_default();
                object.insert("file".into(), json!(reference));
                fields.insert(clip.into(), Value::Object(object));
                if clip == "video" {
                    fields.entry("picture").or_insert(Value::Null);
                }
            }
            None => {
                left_out(&written, &mut unread);
                fields.remove(clip);
            }
        }
    }
    // The pictures of a free layout: one whose file is none is left out.
    if let Some(Value::Array(items)) = fields.get_mut("layout") {
        items.retain_mut(|item| match item.get("file").cloned() {
            Some(written) if item.get("kind").and_then(Value::as_str) == Some("picture") => match file(&written) {
                Some(reference) => {
                    item["file"] = json!(reference);
                    true
                }
                None => {
                    left_out(&written, &mut unread);
                    false
                }
            },
            _ => true,
        });
    }
    unread
}

/// A correct answer as `quiz.json` writes it, from an index, an object, or
/// the answer's text (a text that is an answer's is that answer, even when
/// it is a number); none for one that is not among `answers`.
fn correct_answer(written: &Value, answers: &[String]) -> Option<Value> {
    let index = |value: &Value| match value {
        Value::Number(n) => n.as_u64().and_then(|n| usize::try_from(n).ok()),
        // An answer's own text first: "2" among the answers 1 to 4 is the answer 2, not the third.
        Value::String(s) => answers.iter().position(|a| a.trim().eq_ignore_ascii_case(s.trim())).or_else(|| s.trim().parse().ok()),
        _ => None,
    };
    let (answer, share) = match written {
        Value::Object(object) => (object.get("answer").and_then(index)?, object.get("share").cloned()),
        other => (index(other)?, None),
    };
    (answers.is_empty() || answer < answers.len()).then(|| match share {
        Some(share) => json!({ "answer": answer, "share": share }),
        None => json!({ "answer": answer }),
    })
}

/// The right answer as a model may write it: a text, the first of a list,
/// or an object's `text` or `answer`.
fn right_text(value: &Value) -> String {
    match value {
        Value::Array(items) => items.first().map(right_text).unwrap_or_default(),
        Value::Object(object) => object.get("text").or_else(|| object.get("answer")).map(right_text).unwrap_or_default(),
        other => text_of(other),
    }
}

/// The right answer first, then the wrong ones a quiz can use: none empty,
/// none twice (whatever the case and spaces), no wrong one that is itself a
/// question; and whether the right one is there, first.
fn usable_answers(right: &str, wrong: Vec<String>) -> (Vec<String>, bool) {
    let clean = |text: &str| {
        let text = text.trim();
        // Brackets mark a correct answer in a sheet; a model copies them.
        text.strip_prefix('[').and_then(|t| t.strip_suffix(']')).unwrap_or(text).split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let mut seen: Vec<String> = Vec::new();
    let mut answers = Vec::new();
    let right = clean(right);
    let has_right = !right.is_empty();
    if has_right {
        seen.push(right.to_lowercase());
        answers.push(right);
    }
    for answer in wrong {
        let answer = clean(&answer);
        let key = answer.to_lowercase();
        if answer.is_empty() || answer.ends_with('?') || seen.contains(&key) {
            continue;
        }
        seen.push(key);
        answers.push(answer);
    }
    answers.truncate(MAX_ANSWERS);
    (answers, has_right)
}

/// A text or a number as the text it says; anything else as none.
pub(crate) fn text_of(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

/// The quiz's own fields `set` changes in `quiz`, as `QuizChange`s: each
/// value read by the quiz model, the theme only one of `themes`, a
/// category without an id given one and one with an id given before left
/// out. A list (`categories`, `pronunciations`) is the whole list as it is
/// to be, and a value written for one that is no list is left out, so the
/// list stays; single entries of the pronunciation list change with
/// `addPronunciations` (an entry replacing the one of its word, else
/// added at the end; a second one for a word it gave is left out) and `removePronunciations` (words). With them, what
/// the quiz model read without (`ReadQuiz::dropped`).
fn quiz_changes(quiz: &Quiz, set: &Map<String, Value>, themes: &[String]) -> (Vec<QuizChange>, Vec<ValidationError>) {
    let mut own = serde_json::to_value(quiz).expect("a quiz serializes");
    own["slides"] = json!([]);
    let mut patch = set.clone();
    for kept in ["slides", "schemaVersion"] {
        patch.remove(kept);
    }
    let added = patch.remove("addPronunciations");
    let removed = patch.remove("removePronunciations");
    let mut dropped = Vec::new();
    if let Some(Value::Array(categories)) = patch.get_mut("categories") {
        let mut taken: HashSet<String> = quiz.categories.iter().map(|c| c.id.clone()).collect();
        let mut listed: HashSet<String> = HashSet::new();
        categories.retain_mut(|category| {
            let Some(fields) = category.as_object_mut() else { return false };
            if fields.get("id").and_then(Value::as_str).is_none_or(str::is_empty) {
                let id = (1..).map(|k| format!("ai-category-{k}")).find(|id| !taken.contains(id)).expect("an id is free");
                taken.insert(id.clone());
                fields.insert("id".into(), json!(id));
            }
            // Slides name their category by id: two with one id would be one.
            listed.insert(fields["id"].as_str().unwrap_or_default().to_string())
        });
    }
    let mut changes = Vec::new();
    // Each field is read on its own, so one the quiz model cannot read loses no other.
    for (key, value) in patch {
        // A value left out as written: the quiz keeps the one it has.
        let left_out = || ValidationError::of_quiz(Problem::ValueLeftOut { path: key.clone() });
        // A list written as something else (one entry, a text) is left out: the list stays as it is.
        if ["categories", "pronunciations"].contains(&key.as_str()) && !value.is_array() && !value.is_null() {
            dropped.push(ValidationError::of_quiz(Problem::ListUnread { path: key.clone() }));
            continue;
        }
        let written = value.clone();
        let mut one = own.clone();
        merge(&mut one, &json!({ key.clone(): value }));
        let Ok(quiz_core::ReadQuiz { quiz: read, dropped: unread }) = Quiz::read_value(one) else {
            dropped.push(left_out());
            continue;
        };
        // Only what this field lost: the quiz around it reads as it is. A theme
        // that does not read is said below, as a theme the app does not have.
        let known = ["title", "theme", "settings", "sounds", "welcome", "categories", "pronunciations"].contains(&key.as_str());
        dropped.extend(unread.into_iter().filter(|error| error.slide_id.is_none() && known && error.problem != Problem::ThemeUnread));
        changes.push(match key.as_str() {
            "title" => QuizChange::SetTitle { title: read.title },
            "theme" => match read.theme.filter(|theme| themes.contains(theme)) {
                Some(theme) => QuizChange::SetTheme { theme },
                // A theme the app does not have, or none (a change cannot take a theme away),
                // is left out and said, also when another field changes; none for a quiz
                // without a theme changes nothing.
                None => {
                    if !(written.is_null() && quiz.theme.is_none()) {
                        dropped.push(left_out());
                    }
                    continue;
                }
            },
            "settings" => QuizChange::SetSettings { settings: read.settings },
            "sounds" => QuizChange::SetSounds { sounds: read.sounds },
            "welcome" => QuizChange::SetWelcome { welcome: read.welcome },
            "categories" => QuizChange::SetCategories { categories: read.categories },
            "pronunciations" => QuizChange::SetPronunciations { pronunciations: pronunciation_list(&written, &mut dropped) },
            _ => {
                dropped.push(ValidationError::of_quiz(Problem::ValueUnread { path: key }));
                continue;
            }
        });
    }
    if added.is_some() || removed.is_some() {
        // From the list as this change leaves it so far, else as the quiz has it.
        let mut list = changes
            .iter()
            .find_map(|change| match change {
                QuizChange::SetPronunciations { pronunciations } => Some(pronunciations.clone()),
                _ => None,
            })
            .unwrap_or_else(|| quiz.pronunciations.clone());
        // One word as the UI finds it (`Pronunciation::key`).
        let same = |a: &str, b: &str| Pronunciation::key(a) == Pronunciation::key(b);
        let long = |text: &str| text.chars().count() > quiz_core::text_limits::MAX_PRONUNCIATION_CHARS;
        let entries = |value: Option<Value>| match value {
            Some(Value::Array(items)) => items,
            Some(Value::Null) | None => Vec::new(),
            Some(one) => vec![one],
        };
        for (index, word) in entries(removed).iter().enumerate() {
            let unread = || ValidationError::of_quiz(Problem::ValueUnread { path: format!("removePronunciations.{index}") });
            match word.as_str().or_else(|| word.get("word").and_then(Value::as_str)) {
                Some(word) => {
                    let had = list.len();
                    list.retain(|entry| !same(&entry.word, word));
                    // A word the list does not have ("CONNERY" for "Connery") removes nothing: said, not passed over.
                    if list.len() == had {
                        dropped.push(unread());
                    }
                }
                None => dropped.push(unread()),
            }
        }
        // The words these entries gave: a second entry for one of them is left out, as in a whole list.
        let mut given: HashSet<String> = HashSet::new();
        for (index, written) in entries(added).iter().enumerate() {
            let unread = || ValidationError::of_quiz(Problem::ValueUnread { path: format!("addPronunciations.{index}") });
            // An entry that does not read, or longer than an entry may be, is left out and said.
            let Some(mut entry) = Pronunciation::from_value(written).filter(|entry| !long(entry.word.trim()) && !long(&entry.say_as)) else {
                dropped.push(unread());
                continue;
            };
            entry.word = entry.word.trim().to_owned();
            let key = Pronunciation::key(&entry.word);
            if given.contains(&key) {
                dropped.push(unread());
                continue;
            }
            match list.iter().position(|old| same(&old.word, &entry.word)) {
                Some(at) => list[at] = entry,
                // A full list takes no more: the rest are said as left out.
                None if list.len() >= quiz_core::text_limits::MAX_PRONUNCIATIONS => {
                    dropped.push(unread());
                    continue;
                }
                None => list.push(entry),
            }
            given.insert(key);
        }
        changes.retain(|change| !matches!(change, QuizChange::SetPronunciations { .. }));
        changes.push(QuizChange::SetPronunciations { pronunciations: list });
    }
    (changes, dropped)
}

/// The pronunciation list `written` as a whole, as the quiz can save it:
/// each entry that reads (one that does not, `Quiz::read_value` says),
/// its word trimmed, up to `MAX_PRONUNCIATIONS`, none longer than
/// `MAX_PRONUNCIATION_CHARS`, and one for each word (`Pronunciation::key`,
/// the first kept). What is left out goes to `dropped` by its place.
fn pronunciation_list(written: &Value, dropped: &mut Vec<ValidationError>) -> Vec<Pronunciation> {
    use quiz_core::text_limits::{MAX_PRONUNCIATIONS, MAX_PRONUNCIATION_CHARS};
    let long = |text: &str| text.chars().count() > MAX_PRONUNCIATION_CHARS;
    let mut list: Vec<Pronunciation> = Vec::new();
    let mut words: HashSet<String> = HashSet::new();
    for (index, item) in written.as_array().map_or(&[][..], Vec::as_slice).iter().enumerate() {
        let Some(mut entry) = Pronunciation::from_value(item) else { continue };
        entry.word = entry.word.trim().to_owned();
        if long(&entry.word) || long(&entry.say_as) || list.len() >= MAX_PRONUNCIATIONS || !words.insert(Pronunciation::key(&entry.word)) {
            dropped.push(ValidationError::of_quiz(Problem::ValueUnread { path: format!("pronunciations.{index}") }));
            continue;
        }
        list.push(entry);
    }
    list
}

/// A small seeded shuffle (xorshift), so the right answer is not always first.
struct Shuffler(u64);

impl Shuffler {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// The indexes 0..n in a shuffled order.
    fn order(&mut self, n: usize) -> Vec<usize> {
        let mut order: Vec<usize> = (0..n).collect();
        for i in (1..n).rev() {
            let j = (self.next() % (i as u64 + 1)) as usize;
            order.swap(i, j);
        }
        order
    }
}

/// The quiz's language as the instructions name it.
pub fn language_name(language: QuizLanguage) -> &'static str {
    match language {
        QuizLanguage::Cs => "Czech",
        QuizLanguage::En => "English",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quiz_core::{MediaKind, SlideContent};

    fn slide(value: Value) -> Slide {
        serde_json::from_value(value).unwrap()
    }

    /// Round 1: a billboard, a question with a picture and notes, an end of round.
    fn quiz() -> Quiz {
        Quiz::new(
            "Hlavní města",
            vec![
                slide(json!({ "id": "r1", "type": "billboard", "title": "Kolo 1", "text": "" })),
                slide(json!({ "id": "q1", "type": "question", "mode": "everyone", "text": "Hlavní město Moravy?", "answers": ["Brno", "Olomouc"],
                              "correct": [{ "answer": 0 }], "picture": "media/brno.jpg", "notes": "Zemské hlavní město." })),
                slide(json!({ "id": "end", "type": "endOfRound", "title": "Konec kola" })),
            ],
        )
    }

    fn edits(changes: Value) -> ModelEdits {
        read_edits(&json!({ "changes": changes, "summary": "ok" }).to_string()).unwrap()
    }

    fn resolved(changes: Value) -> Resolved {
        resolve(&quiz(), &edits(changes), &[], None, &["builtin.classic".into(), "builtin.night".into()], 7)
    }

    fn ids(quiz: &Quiz) -> Vec<&str> {
        quiz.slides.iter().map(|slide| slide.id.as_str()).collect()
    }

    fn question(slide: &Slide) -> &quiz_core::Question {
        match &slide.content {
            SlideContent::Question(question) => question,
            other => panic!("not a question: {other:?}"),
        }
    }

    #[test]
    fn changes_are_read_whatever_words_and_forms_the_model_uses() {
        let read = read_edits(r#"Here: {"changes":[{"action":"Remove","slide":"2"},{"action":"insert","after":1,"slides":{"type":"billboard","title":"A"}},{"action":"update","slide":1,"set":[{"title":"B"}]},{"action":"dance"}],"summary":" Hotovo. "}"#).unwrap();
        assert_eq!(read.summary, "Hotovo.");
        assert_eq!(read.changes.iter().map(|c| c.action).collect::<Vec<_>>(), [Some(Action::Delete), Some(Action::Add), Some(Action::Edit), None]);
        assert_eq!((read.changes[0].slide, read.changes[1].after, read.changes[1].slides.len()), (Some(2), Some(1), 1));
        assert_eq!(read.changes[2].set.get("title"), Some(&json!("B")));
        // A bare list of changes is read too; prose without them is not.
        assert_eq!(read_edits(r#"[{"action":"delete","slide":1}]"#).unwrap().changes.len(), 1);
        assert_eq!(read_edits("Nevím {co} dělat."), None);
        let many: Vec<Value> = (0..MAX_CHANGES + 5).map(|_| json!({ "action": "delete", "slide": 1 })).collect();
        let cut = edits(json!(many));
        assert_eq!((cut.changes.len(), cut.unread), (MAX_CHANGES, 5));
    }

    #[test]
    fn slides_added_at_a_place_whose_slide_is_deleted_between_the_adds_keep_the_written_order() {
        let quiz = quiz();
        let text = |slide: &Slide| match &slide.content {
            SlideContent::Explanation { text, .. } => text.clone(),
            _ => slide.id.clone(),
        };
        let add = |text: &str| json!({ "action": "add", "after": 2, "slides": [{ "type": "explanation", "text": text }] });
        let between = json!([add("first"), { "action": "delete", "slide": 2 }, add("second")]);
        let resolved = resolve(&quiz, &edits(between), &[], None, &[], 1);
        assert_eq!(apply(&quiz, &resolved.changes).slides.iter().map(text).collect::<Vec<_>>(), ["r1", "first", "second", "end"]);
        // Slides added after the slide before it, before the delete, stay first.
        let before = json!([{ "action": "add", "after": 1, "slides": [{ "type": "explanation", "text": "zero" }] }, add("first"), { "action": "delete", "slide": 2 }, add("second")]);
        let resolved = resolve(&quiz, &edits(before), &[], None, &[], 1);
        assert_eq!(apply(&quiz, &resolved.changes).slides.iter().map(text).collect::<Vec<_>>(), ["r1", "zero", "first", "second", "end"]);
    }

    #[test]
    fn changes_cut_off_or_unread_and_slides_past_the_most_are_left_out() {
        let quiz = quiz();
        // Past MAX_CHANGES, and one that is not a change at all: each is left out and counted.
        let mut many: Vec<Value> = (0..MAX_CHANGES + 2).map(|n| json!({ "action": "edit", "slide": 1, "set": { "title": format!("T{n}") } })).collect();
        many.push(json!("no change"));
        let resolved = resolve(&quiz, &edits(json!(many)), &[], None, &[], 1);
        assert_eq!(resolved.left_out, 3);
        // One reply adds at most MAX_ADDED_SLIDES slides, in however many changes.
        let slides: Vec<Value> = (0..MAX_ADDED_SLIDES - 1).map(|n| json!({ "type": "explanation", "text": format!("S{n}") })).collect();
        let two = json!([{ "action": "add", "after": 3, "slides": slides }, { "action": "add", "after": 3, "slides": [{ "type": "explanation", "text": "x" }, { "type": "explanation", "text": "y" }] }]);
        let resolved = resolve(&quiz, &edits(two), &[], None, &[], 1);
        assert_eq!(apply(&quiz, &resolved.changes).slides.len(), 3 + MAX_ADDED_SLIDES);
        assert_eq!(resolved.left_out, 1, "the change that lost a slide says so");
    }

    #[test]
    fn a_media_file_outside_the_quiz_is_left_out_of_the_quizs_own_fields_too() {
        let quiz = quiz();
        let set = json!({ "sounds": { "slots": { "correct": { "file": "../x.mp3" }, "wrong": { "file": "media/no.mp3" } } }, "welcome": { "logo": "..\\x.png" } });
        let resolved = resolve(&quiz, &edits(json!([{ "action": "quiz", "set": set }])), &[], None, &[], 1);
        let changed = apply(&quiz, &resolved.changes);
        assert_eq!(changed.media_files().into_iter().collect::<Vec<_>>(), ["media/brno.jpg", "media/no.mp3"]);
    }

    #[test]
    fn a_new_question_written_with_right_and_wrong_has_the_right_answer_correct() {
        let added = resolved(json!([{ "action": "add", "after": 2, "slides": [
            { "type": "question", "question": "Hlavní město Slovenska?", "reason": "Bratislava je hlavní město.", "right": "Bratislava", "wrong": ["Košice", "košice ", "Nitra", "Co?", "Bratislava"], "time": 20 }
        ] }]));
        assert_eq!(added.left_out, 0);
        let QuizChange::InsertSlides { after, slides } = &added.changes[0] else { panic!("{added:?}") };
        assert_eq!(after.as_deref(), Some("q1"));
        let new = question(&slides[0]);
        assert_eq!(new.mode, AnswerMode::Everyone);
        assert_eq!(new.answers.len(), 3, "repeats and questions are no answers: {:?}", new.answers);
        assert_eq!(new.answers[new.correct[0].answer], "Bratislava");
        assert_eq!(new.time_limit_s, 20);
        assert_eq!(slides[0].notes, "Bratislava je hlavní město.");
        // More answers than everyone can press: the fastest finger answers.
        let many = resolved(json!([{ "action": "add", "slides": [{ "type": "question", "text": "?", "answers": ["a", "b", "c", "d", "e"], "correct": ["c"] }] }]));
        let QuizChange::InsertSlides { slides, .. } = &many.changes[0] else { panic!() };
        assert_eq!((question(&slides[0]).mode, question(&slides[0]).correct[0].answer), (AnswerMode::FastestFinger, 2));
    }

    #[test]
    fn a_right_answer_written_otherwise_is_read_or_marks_no_wrong_one_correct() {
        let add = |right: Value| {
            let done = resolve(&Quiz::new("Q", Vec::new()), &edits(json!([{ "action": "add", "after": 0, "slides": [
                { "type": "question", "text": "Capital of France", "right": right, "wrong": ["Lyon", "Nice", "Lille"] }
            ] }])), &[], None, &[], 1);
            let changed = apply(&Quiz::new("Q", Vec::new()), &done.changes);
            changed.slides.first().map(|slide| {
                let question = question(slide);
                question.correct.iter().map(|c| question.answers[c.answer].clone()).collect::<Vec<_>>()
            })
        };
        for right in [json!(["Paris"]), json!({ "text": "Paris" }), json!({ "answer": "Paris" }), json!("Paris")] {
            assert_eq!(add(right.clone()), Some(vec!["Paris".to_string()]), "{right}");
        }
        assert_eq!(add(json!("Paris?")), Some(vec!["Paris?".to_string()]), "the right answer is kept as written");
        for right in [json!(""), json!([]), json!(null), json!({})] {
            let correct = add(right.clone());
            assert!(correct.as_ref().is_none_or(Vec::is_empty), "{right}: a wrong answer marked correct: {correct:?}");
        }
    }

    #[test]
    fn a_change_of_a_slide_whose_id_another_has_is_left_out() {
        let q = |id: &str, text: &str| slide(json!({ "id": id, "type": "question", "mode": "everyone", "text": text, "answers": ["A", "B"], "correct": [{ "answer": 0 }] }));
        let repeated = Quiz::new("Q", vec![q("q1", "Round 1 Q1"), q("q2", "Round 1 Q2"), q("q1", "Round 2 Q1")]);
        for change in [
            json!({ "action": "edit", "slide": 3, "set": { "text": "Round 2 Q1 fixed" } }),
            json!({ "action": "delete", "slide": 3 }),
            json!({ "action": "move", "slide": 1, "after": 2 }),
            json!({ "action": "add", "after": 3, "slides": [{ "type": "billboard", "title": "X" }] }),
        ] {
            let done = resolve(&repeated, &edits(json!([change.clone()])), &[], None, &[], 1);
            assert_eq!((done.changes.len(), done.left_out), (0, 1), "{change}");
        }
        // Slide 2's id is its own: its change is made.
        let own = resolve(&repeated, &edits(json!([{ "action": "delete", "slide": 2 }])), &[], None, &[], 1);
        assert_eq!(apply(&repeated, &own.changes).slides.len(), 2);
        // Removing a slide by its id removes one slide.
        assert_eq!(apply(&repeated, &[QuizChange::RemoveSlide { id: "q1".into() }]).slides.len(), 2);
    }

    #[test]
    fn an_edit_changes_only_the_fields_it_sets_and_null_removes_one() {
        let edited = resolved(json!([{ "action": "edit", "slide": 2, "set": { "text": "Hlavní město Moravy dnes?", "notes": null, "points": 50 } }]));
        let QuizChange::ReplaceSlide { slide } = &edited.changes[0] else { panic!("{edited:?}") };
        assert_eq!(slide.id, "q1");
        let changed = question(slide);
        assert_eq!((changed.text.as_str(), changed.points, changed.answers.len()), ("Hlavní město Moravy dnes?", 50, 2));
        assert_eq!((slide.notes.as_str(), slide.picture.as_deref()), ("", Some("media/brno.jpg")));
        // A slide changes type with the new type's fields.
        let billboard = resolved(json!([{ "action": "edit", "slide": 1, "set": { "type": "explanation", "text": "Vysvětlení" } }]));
        let QuizChange::ReplaceSlide { slide } = &billboard.changes[0] else { panic!("{billboard:?}") };
        assert!(matches!(&slide.content, SlideContent::Explanation { text } if text == "Vysvětlení"));
        // An edit that changes nothing, of a slide that is not there, or that the model cannot read, is left out.
        let none = resolved(json!([
            { "action": "edit", "slide": 1, "set": { "title": "Kolo 1" } },
            { "action": "edit", "slide": 9, "set": { "title": "X" } },
            { "action": "edit", "slide": 2, "set": { "points": "hodně" } },
        ]));
        assert_eq!((none.changes.len(), none.left_out), (0, 3));
    }

    #[test]
    fn slides_are_deleted_once_and_moved_by_their_numbers_before_the_changes() {
        let done = resolved(json!([
            { "action": "move", "slide": 3, "after": 0 },
            { "action": "delete", "slide": 1 },
            { "action": "delete", "slide": 1 },
            { "action": "move", "slide": 2, "after": 2 },
        ]));
        assert_eq!(
            done.changes,
            [QuizChange::MoveSlide { id: "end".into(), after: None }, QuizChange::RemoveSlide { id: "r1".into() }]
        );
        assert_eq!(done.left_out, 2);
        assert_eq!(ids(&apply(&quiz(), &done.changes)), ["end", "q1"]);
    }

    #[test]
    fn added_slides_go_after_the_selected_slide_when_the_model_says_nowhere_and_get_new_ids() {
        let edits = edits(json!([{ "action": "add", "slides": [{ "type": "billboard", "title": "Kolo 2" }, { "type": "final", "title": "Výsledky" }] }]));
        let done = resolve(&quiz(), &edits, &[], Some(0), &[], 1);
        let QuizChange::InsertSlides { after, .. } = &done.changes[0] else { panic!() };
        assert_eq!(after.as_deref(), Some("r1"));
        let changed = apply(&quiz(), &done.changes);
        assert_eq!(changed.slides.len(), 5);
        assert_eq!(ids(&changed)[0], "r1");
        let new: HashSet<&str> = ids(&changed).into_iter().collect();
        assert_eq!(new.len(), 5, "every id is its own: {:?}", ids(&changed));
        // Without a selected slide they go at the end; after 0, at the start.
        let at_end = resolve(&quiz(), &edits, &[], None, &[], 1);
        assert!(matches!(&at_end.changes[0], QuizChange::InsertSlides { after: Some(id), .. } if id == "end"));
        let at_start = resolve(&quiz(), &self::edits(json!([{ "action": "add", "after": 0, "slides": [{ "type": "billboard", "title": "A" }] }])), &[], Some(1), &[], 1);
        assert!(matches!(&at_start.changes[0], QuizChange::InsertSlides { after: None, .. }));
        // A slide the quiz model cannot read is not added.
        let bad = resolved(json!([{ "action": "add", "slides": [{ "type": "question", "text": "?", "answers": "x", "points": [] }] }]));
        assert_eq!((bad.changes.len(), bad.left_out), (0, 1));
    }

    #[test]
    fn attachments_become_the_drafts_files_and_a_picture_replaces_a_video() {
        let files = [
            Some(AttachedFile { reference: "media/klip.mp4".into(), kind: MediaKind::Video }),
            None,
            Some(AttachedFile { reference: "media/zvuk.mp3".into(), kind: MediaKind::Audio }),
        ];
        let edits = edits(json!([
            { "action": "edit", "slide": 2, "set": { "attachment": 1 } },
            { "action": "add", "slides": [
                { "type": "billboard", "title": "A", "picture": "attachment:2" },
                { "type": "billboard", "title": "B", "sound": "attachment:3", "picture": "media/brno.jpg" }
            ] }
        ]));
        let done = resolve(&quiz(), &edits, &files, None, &[], 1);
        let QuizChange::ReplaceSlide { slide } = &done.changes[0] else { panic!("{done:?}") };
        assert_eq!((slide.picture.as_deref(), slide.video.as_ref().map(|v| v.file.as_str())), (None, Some("media/klip.mp4")));
        let QuizChange::InsertSlides { slides, .. } = &done.changes[1] else { panic!("{done:?}") };
        // An attachment that is in no slide's draft is no file.
        assert_eq!(slides[0].picture, None);
        assert_eq!((slides[1].sound.as_ref().map(|s| s.file.as_str()), slides[1].picture.as_deref()), (Some("media/zvuk.mp3"), Some("media/brno.jpg")));
    }

    #[test]
    fn a_free_layout_takes_attachments_and_stays_off_a_ranking() {
        let files = [Some(AttachedFile { reference: "media/mapa.png".into(), kind: MediaKind::Image })];
        let layout = json!([
            { "x": 100, "y": 200, "w": 800, "h": 500, "kind": "part", "part": "media" },
            { "x": 1000, "y": 200, "w": 600, "h": 400, "kind": "picture", "file": "attachment:1" },
            { "x": 0, "y": 0, "w": 300, "h": 300, "kind": "picture", "file": "attachment:9" },
            { "x": 1000, "y": 700, "w": 800, "h": 200, "kind": "text", "text": "Nápověda" },
        ]);
        let edits = edits(json!([
            { "action": "edit", "slide": 2, "set": { "layout": layout } },
            { "action": "edit", "slide": 3, "set": { "layout": layout } },
        ]));
        let done = resolve(&quiz(), &edits, &files, None, &[], 1);
        let QuizChange::ReplaceSlide { slide } = &done.changes[0] else { panic!("{done:?}") };
        let items = slide.layout.as_ref().expect("a question takes a free layout");
        // The attachment is the draft's file; a picture of no file is left out.
        assert_eq!(items.len(), 3);
        assert!(matches!(&items[1].content, quiz_core::ItemContent::Picture { file } if file == "media/mapa.png"));
        assert!(matches!(&items[2].content, quiz_core::ItemContent::Text { text, .. } if text == "Nápověda"));
        let ended = done.changes.iter().find_map(|change| match change {
            QuizChange::ReplaceSlide { slide } if slide.id == "end" => Some(slide),
            _ => None,
        });
        assert!(ended.is_none_or(|slide| slide.layout.is_none()), "an end of round is laid out by its type: {done:?}");
        // The guide tells the model how to write one.
        assert!(format_guide().contains("\"layout\""));
    }

    #[test]
    fn the_quizs_own_fields_change_each_on_its_own() {
        let done = resolved(json!([
            { "action": "quiz", "set": { "title": "Města", "theme": "builtin.night", "settings": { "startOnNext": true }, "categories": [{ "name": "Zeměpis" }] } },
            { "action": "quiz", "set": { "theme": "builtin.unknown", "settings": { "allAnsweredDelayS": "x" } } },
        ]));
        assert_eq!(done.left_out, 1, "{done:?}");
        let changed = apply(&quiz(), &done.changes);
        assert_eq!((changed.title.as_str(), changed.theme.as_deref()), ("Města", Some("builtin.night")));
        assert!(changed.settings.start_on_next);
        assert_eq!(changed.settings.all_answered_delay_s, quiz().settings.all_answered_delay_s, "the rest of the settings stay");
        assert_eq!((changed.categories[0].id.as_str(), changed.categories[0].name.as_str()), ("ai-category-1", "Zeměpis"));
        assert_eq!(ids(&changed), ids(&quiz()));
    }

    #[test]
    fn the_model_sees_the_quiz_numbered_and_in_short_when_it_is_long() {
        let view = quiz_view(&quiz(), Some(1), &[("classic".into(), "Klasický".into())], 10_000);
        assert!(view.contains("\"title\":\"Hlavní města\"") && !view.contains("schemaVersion"), "{view}");
        assert!(view.contains("\n1. {") && view.contains("\n2. {") && view.contains("\n3. {"));
        assert!(!view.contains("\"id\""), "the model numbers slides, ids are the app's: {view}");
        assert!(view.contains("slide 2 selected") && view.contains("\"classic\" (Klasický)"));
        let short = quiz_view(&quiz(), None, &[], 330);
        assert!(short.contains("\"shortened\":true") && !short.contains("Zemské"), "{short}");
        assert!(quiz_view(&Quiz::new("", Vec::new()), None, &[], 1_000).contains("no slides yet"));
    }

    #[test]
    fn the_guide_names_the_fields_of_the_quiz_and_the_slides() {
        let guide = format_guide();
        for field in ["startOnNext", "timeLimitS", "fastestFinger", "endOfRound", "attachment:N", "categories[]", "style"] {
            assert!(guide.contains(field), "{field} is missing");
        }
        assert_eq!(edits_schema()["properties"]["changes"]["items"]["properties"]["action"]["enum"], json!(["add", "edit", "delete", "move", "quiz"]));
    }

    #[test]
    fn a_second_edit_of_a_slide_or_the_settings_builds_on_the_first() {
        let done = resolved(json!([
            { "action": "edit", "slide": 2, "set": { "text": "Nový text?" } },
            { "action": "edit", "slide": 2, "set": { "points": 50 } },
            { "action": "quiz", "set": { "settings": { "startOnNext": true } } },
            { "action": "quiz", "set": { "settings": { "nextAfterReveal": true } } },
        ]));
        assert_eq!((done.changes.len(), done.left_out), (2, 0), "one change for the slide, one for the settings: {done:?}");
        let changed = apply(&quiz(), &done.changes);
        let edited = question(&changed.slides[1]);
        assert_eq!((edited.text.as_str(), edited.points), ("Nový text?", 50));
        assert!(changed.settings.start_on_next && changed.settings.next_after_reveal);
    }

    #[test]
    fn slides_added_at_one_place_keep_the_order_written_and_a_deleted_place_is_the_slide_before() {
        let one_by_one = resolved(json!([
            { "action": "add", "after": 2, "slides": [{ "type": "billboard", "title": "První" }] },
            { "action": "add", "after": 2, "slides": [{ "type": "billboard", "title": "Druhý" }] },
        ]));
        let titles = |q: &Quiz| -> Vec<String> { q.slides.iter().map(|s| match &s.content { SlideContent::Billboard { title, .. } => title.clone(), _ => s.id.clone() }).collect() };
        assert_eq!(titles(&apply(&quiz(), &one_by_one.changes)), ["Kolo 1", "q1", "První", "Druhý", "end"]);
        // Slide 2 replaced: deleted, and a new one added after it, in either order.
        for changes in [
            json!([{ "action": "delete", "slide": 2 }, { "action": "add", "after": 2, "slides": [{ "type": "billboard", "title": "Nový" }] }]),
            json!([{ "action": "add", "after": 2, "slides": [{ "type": "billboard", "title": "Nový" }] }, { "action": "delete", "slide": 2 }]),
        ] {
            assert_eq!(titles(&apply(&quiz(), &resolved(changes).changes)), ["Kolo 1", "Nový", "end"]);
        }
    }

    #[test]
    fn correct_answers_named_in_an_edit_are_the_slides_own() {
        let by_text = resolved(json!([{ "action": "edit", "slide": 2, "set": { "correct": ["Olomouc"] } }]));
        let QuizChange::ReplaceSlide { slide } = &by_text.changes[0] else { panic!("{by_text:?}") };
        assert_eq!(question(slide).correct[0].answer, 1);
        // An answer the question does not have changes nothing.
        let unknown = resolved(json!([{ "action": "edit", "slide": 2, "set": { "correct": [{ "answer": 7 }] } }]));
        assert_eq!((unknown.changes.len(), unknown.left_out), (0, 1));
    }

    #[test]
    fn a_correct_answer_named_by_a_numeric_text_is_that_answer() {
        let add = |answers: Value, correct: Value| {
            let done = resolved(json!([{ "action": "add", "slides": [{ "type": "question", "mode": "everyone", "text": "?", "answers": answers, "correct": correct }] }]));
            let QuizChange::InsertSlides { slides, .. } = &done.changes[0] else { panic!("{done:?}") };
            let question = question(&slides[0]);
            question.correct.iter().map(|c| question.answers[c.answer].clone()).collect::<Vec<_>>()
        };
        assert_eq!(add(json!(["1", "2", "3", "4"]), json!(["2"])), ["2"]);
        assert_eq!(add(json!(["1918", "1945", "1989", "1993"]), json!(["1989"])), ["1989"]);
        // A number, or a text no answer has, is still an index.
        assert_eq!(add(json!(["1", "2", "3", "4"]), json!([2])), ["3"]);
        assert_eq!(add(json!(["Brno", "Praha"]), json!(["1"])), ["Praha"]);
    }

    #[test]
    fn a_slide_made_a_question_without_a_mode_is_answered_as_its_answers_allow() {
        let done = resolved(json!([{ "action": "edit", "slide": 1, "set": { "type": "question", "text": "Kde?", "answers": ["Brno", "Praha"], "correct": [1] } }]));
        let QuizChange::ReplaceSlide { slide } = &done.changes[0] else { panic!("{done:?}") };
        assert_eq!((question(slide).mode, question(slide).correct[0].answer), (AnswerMode::Everyone, 1));
    }

    #[test]
    fn a_slide_keeps_only_files_it_can_play_and_categories_the_quiz_has() {
        let done = resolved(json!([
            { "action": "add", "slides": [
                { "type": "billboard", "title": "A", "picture": "media/a.jpg", "video": { "file": "media/b.mp4" }, "category": "nope" },
                { "type": "billboard", "title": "B", "picture": "https://x.y/a.jpg", "sound": { "file": "../../secret.mp3" } },
            ] },
            { "action": "edit", "slide": 2, "set": { "type": "endOfRound", "title": "Konec" } },
        ]));
        let QuizChange::InsertSlides { slides, .. } = &done.changes[0] else { panic!("{done:?}") };
        assert_eq!((slides[0].picture.as_deref(), slides[0].video.is_some(), slides[0].category.as_deref()), (Some("media/a.jpg"), false, None));
        assert_eq!((slides[1].picture.as_deref(), slides[1].sound.is_some()), (None, false));
        let QuizChange::ReplaceSlide { slide } = &done.changes[1] else { panic!("{done:?}") };
        assert_eq!(slide.picture, None, "an end of round shows no picture");
        // A category the same reply makes is kept.
        let made = resolved(json!([
            { "action": "add", "slides": [{ "type": "billboard", "title": "A", "category": "ai-category-1" }] },
            { "action": "quiz", "set": { "categories": [{ "name": "Filmy" }, { "id": "ai-category-1", "name": "Znovu" }] } },
        ]));
        let changed = apply(&quiz(), &made.changes);
        assert_eq!(changed.categories.len(), 1, "one id is one category");
        assert_eq!(changed.slides[3].category.as_deref(), Some("ai-category-1"));
        // Removing it makes its slides forget it, as the editor does.
        let removed = apply(&changed, &resolve(&changed, &edits(json!([{ "action": "quiz", "set": { "categories": [] } }])), &[], None, &[], 1).changes);
        assert_eq!(removed.slides[3].category, None);
    }

    #[test]
    fn an_ai_sets_the_pronunciation_list_as_a_whole_leaving_out_entries_that_do_not_read() {
        let list = json!([{ "word": "Connery", "sayAs": "Koneri" }, { "word": "", "sayAs": "nic" }, { "word": "Goethe", "sayAs": "Gété" }]);
        let done = resolve(&quiz(), &edits(json!([{ "action": "quiz", "set": { "pronunciations": list } }])), &[], None, &[], 1);
        let changed = apply(&quiz(), &done.changes);
        let words: Vec<_> = changed.pronunciations.iter().map(|entry| (entry.word.as_str(), entry.say_as.as_str())).collect();
        assert_eq!(words, [("Connery", "Koneri"), ("Goethe", "Gété")]);
        let cleared = apply(&changed, &resolve(&changed, &edits(json!([{ "action": "quiz", "set": { "pronunciations": [] } }])), &[], None, &[], 1).changes);
        assert!(cleared.pronunciations.is_empty());
        assert!(format_guide().contains("\"pronunciations\""));
        // Reading aloud and the text styles are told as the editor offers them.
        let guide = format_guide();
        assert!(guide.contains("0-4 sound female, 5-9 male"), "{guide}");
        assert!(guide.contains("H1 200 % (size 200 on a slide's text, 145 on a question, 87 on a title, bold)"), "{guide}");
        assert!(guide.contains("\"readAs\" changes how that one question is said"));
    }

    #[test]
    fn the_guides_text_sizes_and_levels_are_the_cores() {
        use quiz_core::{stored_text_size, TEXT_LEVELS, TEXT_PX};
        let guide = format_guide();
        let px = |name: &str| TEXT_PX.iter().find(|(text, _)| *text == name).unwrap().1;
        for (_, base) in TEXT_PX {
            assert!(guide.contains(&format!(" {base} px")), "{base} px: {guide}");
        }
        for (name, shown, _) in TEXT_LEVELS.iter().filter(|(name, ..)| *name != "normal") {
            let on = |text: &str| stored_text_size(*shown, px(text)).map_or("-".to_string(), |size| size.to_string());
            let told = format!("{} {shown} % (size {} on a slide's text, {} on a question, {} on a title", name.to_uppercase(), on("text"), on("question"), on("title"));
            assert!(guide.contains(&told), "{told}");
        }
        // The quiz format the MCP server gives says the same numbers.
        let format = crate::FORMAT_GUIDE.replace('\n', " ");
        for (name, base) in TEXT_PX.iter().filter(|(name, _)| *name != "smallTitle" && *name != "mediaQuestion") {
            assert!(format.contains(&format!(" {base},")) || format.contains(&format!(" {base} (")) || format.contains(&format!(" {base} ")), "{name} {base}");
        }
        for (level, (_, shown, _)) in TEXT_LEVELS.iter().take(4).enumerate() {
            assert!(format.contains(&format!("heading {} is {shown} %", level + 1)) || format.contains(&format!("heading {} {shown} %", level + 1)), "heading {}", level + 1);
        }
        assert!(format.contains(&format!("`{}` on a title", stored_text_size(200, px("title")).unwrap())));
        assert!(format.contains("stored = shown × 48 / base"));
    }

    #[test]
    fn single_entries_of_the_pronunciation_list_are_added_replaced_and_removed_by_word() {
        let mut start = quiz();
        start.pronunciations = vec![Pronunciation { word: "Connery".into(), say_as: "Koneri".into() }, Pronunciation { word: "Goethe".into(), say_as: "Gete".into() }];
        let changes = json!([
            { "action": "quiz", "set": { "addPronunciations": [{ "word": "goethe", "sayAs": "Gérte" }, { "word": "Dvořák", "sayAs": "Dvoržák" }, { "word": " " }], "removePronunciations": ["connery"] } },
        ]);
        let done = resolve(&start, &edits(changes), &[], None, &[], 1);
        let changed = apply(&start, &done.changes);
        let words: Vec<_> = changed.pronunciations.iter().map(|entry| (entry.word.as_str(), entry.say_as.as_str())).collect();
        assert_eq!(words, [("goethe", "Gérte"), ("Dvořák", "Dvoržák")]);
        assert_eq!(done.dropped, [ValidationError::of_quiz(Problem::ValueUnread { path: "addPronunciations.2".into() })]);
        // After a whole list in the same change: the entries change that list.
        let both = json!([{ "action": "quiz", "set": { "pronunciations": [{ "word": "Bach", "sayAs": "Bach" }], "addPronunciations": { "word": "Liszt", "sayAs": "List" } } }]);
        let changed = apply(&start, &resolve(&start, &edits(both), &[], None, &[], 1).changes);
        assert_eq!(changed.pronunciations.iter().map(|entry| entry.word.as_str()).collect::<Vec<_>>(), ["Bach", "Liszt"]);
        assert!(format_guide().contains("\"addPronunciations\""));
    }

    #[test]
    fn a_single_entry_finds_its_word_as_the_ui_does_and_keeps_to_the_limits() {
        use quiz_core::text_limits::{MAX_PRONUNCIATIONS, MAX_PRONUNCIATION_CHARS};
        let entry = |word: &str, say_as: &str| Pronunciation { word: word.into(), say_as: say_as.into() };
        let mut start = quiz();
        start.pronunciations = vec![entry("Dvořák", "Dvoržák"), entry("Sean Connery", "Šón Koneri"), entry("NATO", "Nato")];
        let changes = json!([{ "action": "quiz", "set": { "addPronunciations": [
            { "word": "Dvor\u{030c}a\u{0301}k", "sayAs": "Dvoržáček" },
            { "word": "Sean  Connery", "sayAs": "Šon" },
            { "word": "nato", "sayAs": "nato" },
            { "word": "x".repeat(MAX_PRONUNCIATION_CHARS + 1), "sayAs": "" },
            { "word": "Bach", "sayAs": "b".repeat(MAX_PRONUNCIATION_CHARS + 1) },
        ] } }]);
        let done = resolve(&start, &edits(changes), &[], None, &[], 1);
        let changed = apply(&start, &done.changes);
        let words: Vec<_> = changed.pronunciations.iter().map(|e| (e.word.as_str(), e.say_as.as_str())).collect();
        assert_eq!(words.len(), 4, "{words:?}");
        assert_eq!(words[0].1, "Dvoržáček", "a decomposed word is the same word");
        assert_eq!(words[1].1, "Šon", "a run of spaces is one");
        assert_eq!(words[2], ("NATO", "Nato"), "capitals are another word than small letters");
        assert_eq!(words[3], ("nato", "nato"));
        let unread = |n: usize| ValidationError::of_quiz(Problem::ValueUnread { path: format!("addPronunciations.{n}") });
        assert_eq!(done.dropped, [unread(3), unread(4)]);
        // A full list takes a replaced entry but no new one.
        let mut full = quiz();
        full.pronunciations = (0..MAX_PRONUNCIATIONS).map(|n| entry(&format!("word{n}"), "x")).collect();
        let more = json!([{ "action": "quiz", "set": { "addPronunciations": [{ "word": "Word0", "sayAs": "y" }, { "word": "new", "sayAs": "z" }] } }]);
        let done = resolve(&full, &edits(more), &[], None, &[], 1);
        let changed = apply(&full, &done.changes);
        assert_eq!(changed.pronunciations.len(), MAX_PRONUNCIATIONS);
        assert_eq!(changed.pronunciations[0].say_as, "y");
        assert_eq!(done.dropped, [unread(1)]);
    }

    #[test]
    fn a_whole_pronunciation_list_keeps_to_the_limits_and_one_entry_a_word() {
        use quiz_core::text_limits::{MAX_PRONUNCIATIONS, MAX_PRONUNCIATION_CHARS};
        let mut list: Vec<Value> = vec![
            json!({ "word": " Connery ", "sayAs": "Koneri" }),
            json!({ "word": "connery", "sayAs": "Konery" }),
            json!({ "word": "CONNERY", "sayAs": "Ká" }),
            json!({ "word": "x".repeat(MAX_PRONUNCIATION_CHARS + 1), "sayAs": "" }),
            json!({ "word": "Bach", "sayAs": "b".repeat(MAX_PRONUNCIATION_CHARS + 1) }),
        ];
        list.extend((0..MAX_PRONUNCIATIONS).map(|n| json!({ "word": format!("word{n}"), "sayAs": "x" })));
        let done = resolved(json!([{ "action": "quiz", "set": { "pronunciations": list } }]));
        let changed = apply(&quiz(), &done.changes);
        assert_eq!(changed.pronunciations.len(), MAX_PRONUNCIATIONS);
        assert_eq!((changed.pronunciations[0].word.as_str(), changed.pronunciations[0].say_as.as_str()), ("Connery", "Koneri"), "the first of one word kept, trimmed");
        assert_eq!(changed.pronunciations[1].word, "CONNERY", "capitals are another word");
        let unread = |n: usize| ValidationError::of_quiz(Problem::ValueUnread { path: format!("pronunciations.{n}") });
        // The second Connery, the two too long, and the last two past the limit.
        let expected: Vec<ValidationError> = [1, 3, 4, MAX_PRONUNCIATIONS + 3, MAX_PRONUNCIATIONS + 4].into_iter().map(unread).collect();
        assert_eq!(done.dropped, expected);
        let problems = changed.validate().err().unwrap_or_default();
        assert!(!problems.iter().any(|error| matches!(error.problem, Problem::TooManyPronunciations { .. } | Problem::TextTooLong { .. })), "the list can be saved: {problems:?}");
    }

    #[test]
    fn removing_a_word_the_list_does_not_have_is_said() {
        let mut start = quiz();
        start.pronunciations = vec![Pronunciation { word: "Connery".into(), say_as: "Koneri".into() }];
        let done = resolve(&start, &edits(json!([{ "action": "quiz", "set": { "removePronunciations": ["CONNERY"] } }])), &[], None, &[], 1);
        assert_eq!(apply(&start, &done.changes).pronunciations.len(), 1, "capitals are not the word Connery");
        assert_eq!(done.dropped, [ValidationError::of_quiz(Problem::ValueUnread { path: "removePronunciations.0".into() })]);
    }

    #[test]
    fn what_a_change_writes_that_does_not_read_is_said() {
        let done = resolved(json!([
            { "action": "edit", "slide": 2, "set": { "style": { "headline": { "size": 250, "bold": true } } } },
            { "action": "add", "after": 3, "slides": [{ "type": "billboard", "title": "X", "layout": [{ "kind": "text", "text": "a", "style": { "size": 999 }, "x": 0, "y": 0, "w": 100, "h": 100 }] }] },
            { "action": "quiz", "set": { "settings": { "jokers": 50 }, "colour": "red" } },
        ]));
        assert_eq!(done.left_out, 0);
        assert_eq!(
            done.dropped,
            [
                ValidationError::on_slide("q1", Problem::StyleUnread { path: "style.headline.size".into() }),
                ValidationError::on_slide("new 1", Problem::StyleUnread { path: "layout.0.style.size".into() }),
                ValidationError::of_quiz(Problem::ValueUnread { path: "colour".into() }),
                ValidationError::of_quiz(Problem::ValueUnread { path: "settings.jokers".into() }),
            ]
        );
    }

    #[test]
    fn a_long_quiz_is_shown_within_its_budget_nearest_the_selected_slide() {
        let slides = (0..200).map(|i| slide(json!({ "id": format!("q{i}"), "type": "question", "mode": "everyone", "text": format!("Otázka číslo {i} o něčem dost dlouhém, aby se nevešla?"), "answers": ["a", "b"], "correct": [{ "answer": 0 }] }))).collect();
        let long = Quiz::new("Dlouhý", slides);
        for budget in [6_000, 20_000] {
            let view = quiz_view(&long, Some(150), &[], budget);
            assert!(view.len() <= budget + 200, "{} characters for {budget}", view.len());
            assert!(view.contains("\n151. {") && view.contains("Otázka číslo 150 "), "the selected slide is shown in full");
            assert!(view.contains("not shown"), "what does not fit is said");
        }
    }

    #[test]
    fn a_list_in_prose_is_not_the_changes() {
        let read = read_edits(r#"I looked at slides [1, 2]. {"changes":[{"action":"delete","slide":1}],"summary":"x"}"#).unwrap();
        assert_eq!(read.changes.len(), 1);
    }

    /// Every field a quiz file can hold (the quiz model's JSON Schema, all
    /// its definitions) is named in the guide, so the model can change
    /// whatever the editor can: a field added to the format and not to the
    /// guide fails here.
    #[test]
    fn the_guide_names_every_field_of_the_quiz_format() {
        fn names(schema: &Value, into: &mut HashSet<String>) {
            match schema {
                Value::Object(fields) => {
                    if let Some(Value::Object(properties)) = fields.get("properties") {
                        into.extend(properties.keys().cloned());
                    }
                    fields.values().for_each(|value| names(value, into));
                }
                Value::Array(items) => items.iter().for_each(|value| names(value, into)),
                _ => {}
            }
        }
        let mut fields = HashSet::new();
        names(&crate::quiz_schema(), &mut fields);
        // The quiz's own bookkeeping, which the model never sets.
        for own in ["schemaVersion", "slides", "id"] {
            fields.remove(own);
        }
        let guide = format_guide();
        let mut missing: Vec<&String> = fields.iter().filter(|field| !guide.contains(&format!("{field}:")) && !guide.contains(&format!("\"{field}\""))).collect();
        missing.sort();
        assert!(missing.is_empty(), "the guide does not name {missing:?}");
    }

    #[test]
    fn a_slide_given_a_category_takes_on_its_look_as_in_the_editor() {
        let mut with_category = quiz();
        with_category.categories = serde_json::from_value(json!([{ "id": "c-1", "name": "Filmy", "background": { "file": "media/film.jpg" },
            "style": { "fill": { "from": "#000000", "to": "#222222", "kind": "vertical" }, "headline": { "color": "#FFCC00", "font": "Segoe UI", "bold": true }, "timer": "bar" } }])).unwrap();
        let done = resolve(&with_category, &edits(json!([
            { "action": "edit", "slide": 2, "set": { "category": "c-1" } },
            { "action": "add", "after": 0, "slides": [{ "type": "billboard", "title": "Film", "category": "c-1" }] },
        ])), &[], None, &[], 1);
        let changed = apply(&with_category, &done.changes);
        for slide in [&changed.slides[0], &changed.slides[2]] {
            assert_eq!(serde_json::to_value(&slide.style.headline.font).unwrap(), json!("Segoe UI"), "{slide:?}");
            assert_eq!(slide.background.as_ref().map(|b| b.file.as_str()), Some("media/film.jpg"));
        }
        assert!(changed.slides[2].style.timer.is_some(), "a question takes on the clock");
    }

    /// Four billboards a, b, c, d.
    fn abcd() -> Quiz {
        Quiz::new("", ["a", "b", "c", "d"].iter().map(|id| slide(json!({ "id": id, "type": "billboard", "title": id.to_uppercase() }))).collect())
    }

    /// The titles of `quiz`'s slides once `changes` are made.
    fn order_after(quiz: &Quiz, changes: Value) -> Vec<String> {
        let done = resolve(quiz, &edits(changes), &[], None, &[], 1);
        apply(quiz, &done.changes)
            .slides
            .iter()
            .map(|slide| match &slide.content {
                SlideContent::Billboard { title, .. } => title.clone(),
                _ => slide.id.clone(),
            })
            .collect()
    }

    #[test]
    fn moves_deletes_and_adds_are_made_one_after_another() {
        let add = |after: usize, title: &str| json!({ "action": "add", "after": after, "slides": [{ "type": "billboard", "title": title }] });
        // A slide moved after one that is then deleted stays where it went.
        assert_eq!(order_after(&abcd(), json!([{ "action": "move", "slide": 1, "after": 2 }, { "action": "delete", "slide": 2 }])), ["A", "C", "D"]);
        // After a deleted slide is after the slide before it as the quiz then was.
        assert_eq!(order_after(&abcd(), json!([{ "action": "move", "slide": 1, "after": 4 }, { "action": "delete", "slide": 2 }, add(2, "X")])), ["X", "C", "D", "A"]);
        // An add before a delete goes where it was asked, before what was added there later.
        assert_eq!(order_after(&abcd(), json!([add(1, "P"), add(2, "X"), { "action": "delete", "slide": 2 }])), ["A", "P", "X", "C", "D"]);
        assert_eq!(order_after(&abcd(), json!([add(1, "P"), { "action": "delete", "slide": 2 }, add(2, "X")])), ["A", "P", "X", "C", "D"]);
        // A second add at one place follows the first wherever it is by then.
        assert_eq!(order_after(&abcd(), json!([add(3, "X"), { "action": "move", "slide": 4, "after": 3 }, add(3, "Y")])), ["A", "B", "C", "D", "X", "Y"]);
        // A move that changes nothing is left out.
        let still = resolve(&abcd(), &edits(json!([{ "action": "move", "slide": 2, "after": 1 }])), &[], None, &[], 1);
        assert_eq!((still.changes.len(), still.left_out), (0, 1));
    }

    #[test]
    fn new_answers_keep_only_the_correct_ones_still_there() {
        let done = resolved(json!([{ "action": "edit", "slide": 2, "set": { "answers": ["Brno"], "correct": 0 } }]));
        let QuizChange::ReplaceSlide { slide: one } = &done.changes[0] else { panic!("{done:?}") };
        assert_eq!(question(one).correct.len(), 1, "a correct answer given alone is read");
        let mut third = quiz();
        third.slides[1] = slide(json!({ "id": "q1", "type": "question", "mode": "everyone", "text": "?", "answers": ["a", "b", "c", "d"], "correct": [{ "answer": 3 }] }));
        let fewer = resolve(&third, &edits(json!([{ "action": "edit", "slide": 2, "set": { "answers": ["a", "b"] } }])), &[], None, &[], 1);
        let QuizChange::ReplaceSlide { slide } = &fewer.changes[0] else { panic!("{fewer:?}") };
        assert!(question(slide).correct.is_empty(), "{:?}", question(slide).correct);
    }

    #[test]
    fn new_answers_without_correct_ones_keep_the_correct_answer_by_its_text() {
        let mut three = quiz();
        three.slides[1] = slide(json!({ "id": "q1", "type": "question", "mode": "everyone", "text": "?", "answers": ["Brno", "Praha", "Ostrava"], "correct": [{ "answer": 1, "share": 50 }] }));
        let correct = |answers: Value| {
            let done = resolve(&three, &edits(json!([{ "action": "edit", "slide": 2, "set": { "answers": answers } }])), &[], None, &[], 1);
            let QuizChange::ReplaceSlide { slide } = &done.changes[0] else { panic!("{done:?}") };
            let question = question(slide);
            question.correct.iter().map(|c| (question.answers[c.answer].clone(), c.share)).collect::<Vec<_>>()
        };
        // A wrong answer before it taken out, or the answers in another order: Praha stays correct.
        assert_eq!(correct(json!(["Praha", "Ostrava"])), [("Praha".to_string(), 50)]);
        assert_eq!(correct(json!(["Ostrava", " praha ", "Brno"])), [(" praha ".to_string(), 50)]);
        // Reworded in its place among as many answers: it stays correct there.
        assert_eq!(correct(json!(["Brno", "Praha (CZ)", "Ostrava"])), [("Praha (CZ)".to_string(), 50)]);
        // Gone, among fewer answers: none is correct.
        assert_eq!(correct(json!(["Brno", "Ostrava"])), []);
    }

    #[test]
    fn categories_keep_their_order_new_ones_last_and_an_edit_keeps_its_own_background() {
        let mut two = quiz();
        two.categories = serde_json::from_value(json!([{ "id": "c1", "name": "Jedna" }, { "id": "c2", "name": "Dvě", "background": { "file": "media/cat.jpg" } }])).unwrap();
        let reordered = resolve(&two, &edits(json!([{ "action": "quiz", "set": { "categories": [{ "name": "Nová" }, { "id": "c2", "name": "Dvě", "background": { "file": "media/cat.jpg" } }, { "id": "c1", "name": "Jedna" }] } }])), &[], None, &[], 1);
        let ids: Vec<String> = apply(&two, &reordered.changes).categories.iter().map(|c| c.id.clone()).collect();
        assert_eq!(ids, ["c1", "c2", "ai-category-1"]);
        let own = resolve(&two, &edits(json!([{ "action": "edit", "slide": 1, "set": { "category": "c2", "background": { "file": "media/own.jpg" } } }])), &[], None, &[], 1);
        assert_eq!(apply(&two, &own.changes).slides[0].background.as_ref().map(|b| b.file.as_str()), Some("media/own.jpg"));
        // An explanation takes on only the look of its text.
        let mut looks = quiz();
        looks.categories = serde_json::from_value(json!([{ "id": "c1", "name": "x", "style": { "headline": { "bold": true }, "text": { "italic": true } } }])).unwrap();
        let explained = resolve(&looks, &edits(json!([{ "action": "add", "slides": [{ "type": "explanation", "text": "Proto.", "category": "c1" }] }])), &[], None, &[], 1);
        let added = apply(&looks, &explained.changes).slides[3].style.clone();
        assert!(added.headline.is_empty() && !added.text.is_empty(), "{added:?}");
    }

    /// The cases `ai-changes.test.ts` makes in Studio's way: resolve and
    /// apply must make each of them as the fixture says.
    #[test]
    fn makes_the_shared_cases_as_the_editor_does() {
        let fixture: Value = serde_json::from_str(include_str!("../tests/fixtures/quiz-changes.json")).unwrap();
        for case in fixture["cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let quiz = Quiz::from_json(&case["quiz"].to_string()).unwrap();
            assert_eq!(serde_json::to_value(&quiz).unwrap(), case["quiz"], "{name}: the quiz is written as the quiz model writes it");
            let resolved = resolve(&quiz, &read_edits(&case["edits"].to_string()).unwrap(), &[], None, &[], 1);
            assert_eq!((serde_json::to_value(&resolved.changes).unwrap(), resolved.left_out), (case["changes"].clone(), 0), "{name}");
            let mut changed = apply(&quiz, &resolved.changes);
            let mut added = 0;
            for slide in changed.slides.iter_mut().filter(|slide| !quiz.slides.iter().any(|had| had.id == slide.id)) {
                added += 1;
                slide.id = format!("new-{added}");
            }
            assert_eq!(serde_json::to_value(&changed).unwrap(), case["expected"], "{name}");
        }
    }

    #[test]
    fn a_list_of_the_quiz_written_as_no_list_keeps_the_list_and_is_said() {
        let mut start = quiz();
        start.pronunciations = (0..30).map(|n| Pronunciation { word: format!("word{n}"), say_as: "x".into() }).collect();
        start.categories = vec![serde_json::from_value(json!({ "id": "c1", "name": "Zeměpis" })).unwrap()];
        let unread = |path: &str| ValidationError::of_quiz(Problem::ListUnread { path: path.into() });
        for written in [json!({ "word": "Connery", "sayAs": "Koneri" }), json!("Connery: Koneri")] {
            let done = resolve(&start, &edits(json!([{ "action": "quiz", "set": { "title": "Nový", "pronunciations": written } }])), &[], None, &[], 1);
            let changed = apply(&start, &done.changes);
            assert_eq!(changed.pronunciations, start.pronunciations, "the list stays: {written}");
            assert_eq!(changed.title, "Nový", "the other field is changed");
            assert_eq!(done.dropped, [unread("pronunciations")], "{written}");
            // Alone, it changes nothing: left out and said.
            let alone = resolve(&start, &edits(json!([{ "action": "quiz", "set": { "pronunciations": written } }])), &[], None, &[], 1);
            assert_eq!((alone.changes.len(), alone.left_out), (0, 1), "{alone:?}");
            assert_eq!(alone.dropped, [unread("pronunciations")]);
        }
        // The categories, the other list, the same.
        let done = resolve(&start, &edits(json!([{ "action": "quiz", "set": { "title": "Nový", "categories": { "name": "Filmy" } } }])), &[], None, &[], 1);
        let changed = apply(&start, &done.changes);
        assert_eq!(changed.categories, start.categories);
        assert_eq!(done.dropped, [unread("categories")]);
    }

    #[test]
    fn an_edit_whose_layout_is_no_list_keeps_the_slides_layout_and_says_so() {
        let mut start = quiz();
        start.slides[0] = slide(json!({ "id": "r1", "type": "billboard", "title": "Kolo 1", "text": "", "layout": [
            { "x": 0, "y": 0, "w": 800, "h": 300, "kind": "part", "part": "title" },
            { "x": 0, "y": 400, "w": 800, "h": 300, "kind": "text", "text": "Vítejte" },
        ] }));
        for written in [json!({ "kind": "text", "text": "Nový", "x": 0, "y": 0, "w": 100, "h": 100 }), json!("text")] {
            let done = resolve(&start, &edits(json!([{ "action": "edit", "slide": 1, "set": { "title": "Kolo 2", "layout": written } }])), &[], None, &[], 1);
            let changed = apply(&start, &done.changes);
            assert_eq!(changed.slides[0].layout, start.slides[0].layout, "the layout stays: {written}");
            assert!(matches!(&changed.slides[0].content, SlideContent::Billboard { title, .. } if title == "Kolo 2"));
            assert_eq!(done.dropped, [ValidationError::on_slide("r1", Problem::LayoutItemUnread)], "{written}");
        }
        // Null still lays the slide out by its type again.
        let done = resolve(&start, &edits(json!([{ "action": "edit", "slide": 1, "set": { "layout": null } }])), &[], None, &[], 1);
        assert_eq!(apply(&start, &done.changes).slides[0].layout, None);
        assert!(done.dropped.is_empty(), "{done:?}");
    }

    #[test]
    fn layout_objects_past_the_most_and_files_a_slide_cannot_have_are_said() {
        use quiz_core::{MediaIssue, MAX_LAYOUT_ITEMS};
        let boxes: Vec<Value> = (0..MAX_LAYOUT_ITEMS + 5).map(|n| json!({ "kind": "text", "text": format!("T{n}"), "x": 0, "y": 0, "w": 100, "h": 100 })).collect();
        let layout = json!([
            { "x": 0, "y": 0, "w": 300, "h": 300, "kind": "picture", "file": "../../secret.png" },
            { "x": 0, "y": 0, "w": 300, "h": 300, "kind": "picture", "file": "attachment:9" },
            { "x": 0, "y": 0, "w": 300, "h": 300, "kind": "picture", "file": "media/mapa.png" },
        ]);
        let done = resolved(json!([
            { "action": "add", "after": 3, "slides": [{ "type": "billboard", "title": "X", "layout": boxes }] },
            { "action": "edit", "slide": 2, "set": { "layout": layout, "sound": { "file": "https://x.y/a.mp3" } } },
        ]));
        let QuizChange::InsertSlides { slides, .. } = &done.changes[0] else { panic!("{done:?}") };
        assert_eq!(slides[0].layout.as_ref().map(Vec::len), Some(MAX_LAYOUT_ITEMS));
        let QuizChange::ReplaceSlide { slide } = &done.changes[1] else { panic!("{done:?}") };
        assert_eq!(slide.layout.as_ref().map(Vec::len), Some(1), "only the picture in the media folder stays");
        assert_eq!(slide.sound, None);
        let mut said = done.dropped.clone();
        said.sort_by_key(ToString::to_string);
        let missing = |file: &str, issue: MediaIssue| ValidationError::on_slide("q1", Problem::Media { file: file.into(), issue });
        let mut expected = vec![
            ValidationError::on_slide("new 1", Problem::TooManyLayoutItems { max: MAX_LAYOUT_ITEMS }),
            missing("../../secret.png", MediaIssue::NotInMediaFolder),
            missing("attachment:9", MediaIssue::Missing),
            missing("https://x.y/a.mp3", MediaIssue::NotInMediaFolder),
        ];
        expected.sort_by_key(ToString::to_string);
        assert_eq!(said, expected);
    }

    #[test]
    fn a_second_entry_for_one_word_in_one_change_is_left_out_and_said() {
        let changes = json!([{ "action": "quiz", "set": { "addPronunciations": [{ "word": "Connery", "sayAs": "Koneri" }, { "word": "connery", "sayAs": "WRONG" }] } }]);
        let done = resolved(changes);
        let changed = apply(&quiz(), &done.changes);
        let words: Vec<_> = changed.pronunciations.iter().map(|entry| (entry.word.as_str(), entry.say_as.as_str())).collect();
        assert_eq!(words, [("Connery", "Koneri")]);
        assert_eq!(done.dropped, [ValidationError::of_quiz(Problem::ValueUnread { path: "addPronunciations.1".into() })]);
    }

    #[test]
    fn a_theme_the_app_does_not_have_is_said_also_beside_another_field() {
        let done = resolved(json!([{ "action": "quiz", "set": { "title": "Nový", "theme": "builtin.nosuch" } }]));
        let changed = apply(&quiz(), &done.changes);
        assert_eq!((changed.title.as_str(), changed.theme.as_deref()), ("Nový", None));
        let left_out = [ValidationError::of_quiz(Problem::ValueLeftOut { path: "theme".into() })];
        assert_eq!(done.dropped, left_out);
        // A quiz with a theme keeps it, and is told so: for a theme the app does not have,
        // one that does not read, and none, which a change cannot set.
        let mut themed = quiz();
        themed.theme = Some("builtin.night".into());
        for written in [json!("builtin.nosuch"), json!(5), Value::Null] {
            let done = resolve(&themed, &edits(json!([{ "action": "quiz", "set": { "title": "Nový", "theme": written } }])), &[], None, &["builtin.classic".into(), "builtin.night".into()], 1);
            let changed = apply(&themed, &done.changes);
            assert_eq!((changed.title.as_str(), changed.theme.as_deref()), ("Nový", Some("builtin.night")), "{written}");
            assert_eq!(done.dropped, left_out, "{written}");
        }
        // None for a quiz without a theme is what it has: nothing to say.
        let done = resolved(json!([{ "action": "quiz", "set": { "title": "Nový", "theme": null } }]));
        assert!(done.dropped.is_empty(), "{done:?}");
    }

    #[test]
    fn a_value_of_the_quiz_written_so_it_does_not_read_is_left_out_and_kept() {
        let done = resolved(json!([{ "action": "quiz", "set": { "title": 5, "settings": { "startOnNext": true } } }]));
        let changed = apply(&quiz(), &done.changes);
        assert_eq!(changed.title, quiz().title);
        assert!(changed.settings.start_on_next, "the other field is changed");
        assert_eq!(done.dropped, [ValidationError::of_quiz(Problem::ValueLeftOut { path: "title".into() })]);
    }

    #[test]
    fn a_file_outside_the_quiz_left_out_of_the_quizs_own_fields_is_said() {
        use quiz_core::{MediaIssue, SoundSlot, WelcomeFile};
        let set = json!({
            "sounds": { "slots": { "correct": { "file": "../x.mp3" }, "wrong": { "file": "media/no.mp3" } } },
            "welcome": { "logo": "C:/logo.png", "intro": "media/intro.mp4" },
            "categories": [{ "name": "Filmy", "background": { "file": "media/../film.jpg" } }, { "name": "Sport", "background": { "file": "media/sport.jpg" } }],
        });
        let done = resolved(json!([{ "action": "quiz", "set": set }]));
        let changed = apply(&quiz(), &done.changes);
        assert_eq!(changed.media_files().into_iter().collect::<Vec<_>>(), ["media/brno.jpg", "media/intro.mp4", "media/no.mp3", "media/sport.jpg"]);
        let mut said = done.dropped.clone();
        said.sort_by_key(ToString::to_string);
        let mut expected = vec![
            ValidationError::of_quiz(Problem::SoundMedia { slot: SoundSlot::Correct, file: "../x.mp3".into(), issue: MediaIssue::NotInMediaFolder }),
            ValidationError::of_quiz(Problem::WelcomeMedia { place: WelcomeFile::Logo, file: "C:/logo.png".into(), issue: MediaIssue::NotInMediaFolder }),
            ValidationError::of_quiz(Problem::CategoryMedia { name: "Filmy".into(), file: "media/../film.jpg".into(), issue: MediaIssue::BadName }),
        ];
        expected.sort_by_key(ToString::to_string);
        assert_eq!(said, expected);
        assert!(said.iter().any(|error| error.welcome), "the logo is on the welcome screen");
    }

    #[test]
    fn a_video_written_beside_a_picture_is_left_out_and_said() {
        let done = resolved(json!([
            { "action": "add", "after": 3, "slides": [{ "type": "billboard", "title": "X", "picture": "media/a.jpg", "video": "media/a.mp4" }] },
            { "action": "edit", "slide": 1, "set": { "picture": "media/b.jpg", "video": { "file": "media/b.mp4" } } },
        ]));
        let QuizChange::InsertSlides { slides, .. } = &done.changes[0] else { panic!("{done:?}") };
        assert_eq!((slides[0].picture.as_deref(), slides[0].video.is_none()), (Some("media/a.jpg"), true));
        let QuizChange::ReplaceSlide { slide: edited } = &done.changes[1] else { panic!("{done:?}") };
        assert_eq!((edited.picture.as_deref(), edited.video.is_none()), (Some("media/b.jpg"), true));
        assert_eq!(done.dropped, [ValidationError::on_slide("new 1", Problem::PictureAndVideo), ValidationError::on_slide("r1", Problem::PictureAndVideo)]);
        // A picture alone takes the place of a video: nothing is said.
        let mut with_video = quiz();
        with_video.slides[0] = slide(json!({ "id": "r1", "type": "billboard", "title": "Kolo 1", "text": "", "video": { "file": "media/v.mp4" } }));
        let done = resolve(&with_video, &edits(json!([{ "action": "edit", "slide": 1, "set": { "picture": "media/b.jpg" } }])), &[], None, &[], 1);
        assert_eq!(done.changes.len(), 1, "{done:?}");
        assert!(done.dropped.is_empty(), "{done:?}");
    }

    #[test]
    fn a_slide_whose_id_looks_like_an_added_slides_name_keeps_what_it_left_out() {
        let mut start = quiz();
        start.slides[0].id = "new 1".into();
        let done = resolve(&start, &edits(json!([
            { "action": "add", "after": 3, "slides": [{ "type": "billboard", "title": "X", "style": { "headline": { "size": 999 } } }] },
            { "action": "edit", "slide": 1, "set": { "title": "Y", "style": { "text": { "size": 999 } } } },
        ])), &[], None, &[], 1);
        let style = |path: &str| Problem::StyleUnread { path: path.into() };
        let mut labels: Vec<_> = done.dropped.iter().map(|error| (error.slide_id.clone().unwrap(), error.problem.clone())).collect();
        labels.sort_by_key(|(id, _)| id.clone());
        assert_eq!(labels, [("new 1".to_string(), style("style.headline")), ("new 1".to_string(), style("style.text"))], "both are labelled new 1 in the reply");
        let (changed, dropped) = apply_resolved(&start, &done);
        let on = |problem: &Problem| dropped.iter().find(|error| error.problem == *problem).and_then(|error| error.slide_id.clone()).unwrap();
        assert_eq!(on(&style("style.text")), "new 1", "the slide edited keeps its own id");
        let added = on(&style("style.headline"));
        assert_ne!(added, "new 1");
        let named = changed.slides.iter().find(|slide| slide.id == added).expect("the changed quiz has the slide added");
        assert!(matches!(&named.content, SlideContent::Billboard { title, .. } if title == "X"), "{named:?}");
    }

    #[test]
    fn what_an_added_slide_left_out_is_named_by_the_id_the_changed_quiz_gives_it() {
        let quiz = quiz();
        let done = resolved(json!([
            { "action": "add", "after": 3, "slides": [{ "type": "explanation", "text": "A" }, { "type": "billboard", "title": "X", "style": { "headline": { "size": 999 } } }] },
        ]));
        assert_eq!(done.dropped, [ValidationError::on_slide("new 2", Problem::StyleUnread { path: "style.headline".into() })]);
        let (changed, dropped) = apply_resolved(&quiz, &done);
        assert_eq!(changed, apply(&quiz, &done.changes));
        let id = dropped[0].slide_id.clone().expect("on a slide");
        let named = changed.slides.iter().find(|slide| slide.id == id).expect("the changed quiz has the slide named");
        assert!(matches!(&named.content, SlideContent::Billboard { title, .. } if title == "X"), "{named:?}");
        assert_eq!(dropped[0].problem, done.dropped[0].problem);
    }
}
