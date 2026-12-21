//! An MCP server (Model Context Protocol, modelcontextprotocol.io) over
//! standard input and output, for AI apps on this computer such as Claude
//! Desktop, Antigravity or Codex: its tools let the assistant read the quiz format, look at the
//! quizmaster's pictures, and write, check and pack quizzes on this
//! computer (`workbench`), only in the folders the quizmaster lets it work
//! in (`Roots`), and give it the quizmaster's own instructions for every
//! quiz (`settings`). The app serves it when started with `--mcp`.
//!
//! Messages are JSON-RPC 2.0, one per line. The server answers requests in
//! order; it sends nothing of its own, so it needs no other thread.

use crate::roots::Roots;
use crate::settings::AiSettings;
use crate::workbench::{self, Check, WorkError};
use quiz_core::{Quiz, ReadQuiz};
use base64::Engine;
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};

/// Protocol versions the server speaks, newest first. It answers a client
/// with the version it asks for when it is one of these, else the newest.
pub const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
/// The server's name, as assistants show it.
pub const SERVER_NAME: &str = "buzzdome";
/// The argument that starts the app as the server.
pub const MCP_ARG: &str = "--mcp";
/// Longest message read, in bytes: a whole quiz with long texts stays far below it.
const MAX_MESSAGE_BYTES: u64 = 32 << 20;

/// What the assistant is told when it connects. What it needs most comes
/// first: Codex tells clients to keep the first 512 characters
/// self-contained ("Model Context Protocol", learn.chatgpt.com/docs/extend/mcp).
fn instructions(roots: &Roots) -> String {
    format!(
        "Buzzdome is a desktop quiz show played with wireless buzzers. \
Before you make a quiz, call quiz_format: it gives the quizmaster's own instructions for every quiz, then the quiz format. \
When the quizmaster gives you only a topic, make the whole quiz by those instructions without asking. \
You may work only in these folders: {}. Unless the quizmaster says otherwise, make each quiz in a new folder in the first of them. \
To make a quiz: find the quizmaster's media with list_media_files (look_at_picture shows you a picture), \
copy the media the quiz uses into its folder with add_media, \
write the quiz with write_quiz and fix the problems it reports (change_quiz changes a quiz written before, slide by slide, as the editor does), then save_quiz_file makes the .quiz file \
the quizmaster opens in Buzzdome (File > Open). Use absolute paths. \
add_media copies only files inside those folders: save a file you make or download into one of them first. \
A quiz can set everything the format describes, such as its theme (list_themes shows them; save_theme makes a new named design), slides' look and fonts \
(list_fonts lists the installed ones), welcome screen, sounds, reading aloud and jokers; leave out what the quizmaster's instructions do not ask for.",
        roots.describe()
    )
}

/// What the server works with.
pub struct Context {
    /// The app's version, which the assistant is told.
    pub version: String,
    /// The folders the tools work in.
    pub roots: Roots,
    /// The AI settings file (`settings::SETTINGS_FILE`), read for the
    /// quizmaster's instructions each time the assistant reads the format.
    pub settings: PathBuf,
    /// The app's own themes, which every design starts from.
    pub builtin_themes: Vec<quiz_core::ThemeSource>,
    /// The app's themes folder (`quiz_file::theme_package::THEMES_FOLDER`),
    /// where the designs made on this computer are; none without app data.
    pub themes_folder: Option<PathBuf>,
    /// Reads the fonts installed on this computer, when the assistant asks.
    pub fonts: fn() -> Vec<String>,
}

impl Context {
    /// The themes this app has now, the default first (the app's
    /// `list_themes`), read again each time: the quizmaster or an assistant
    /// may have made or deleted one since.
    pub fn themes(&self) -> Vec<quiz_core::Theme> {
        let installed = match &self.themes_folder {
            Some(folder) => quiz_file::theme_package::installed_themes(&self.builtin_themes, folder).map(|installed| installed.themes),
            None => quiz_core::resolve_themes(&self.builtin_themes, &[]).map(|resolved| resolved.themes),
        };
        installed.unwrap_or_default()
    }
}

/// JSON-RPC error codes.
const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

/// Serves the protocol on `input` and `output` until the input ends.
pub fn serve(mut input: impl BufRead, mut output: impl Write, context: &Context) -> io::Result<()> {
    loop {
        let mut line = Vec::new();
        if Read::take(&mut input, MAX_MESSAGE_BYTES + 1).read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        let reply = if line.len() as u64 > MAX_MESSAGE_BYTES {
            skip_line(&mut input)?;
            Some(failure(Value::Null, INVALID_REQUEST, "the message is too long"))
        } else {
            match String::from_utf8(line) {
                Ok(text) if text.trim().is_empty() => None,
                Ok(text) => answer(text.trim(), context),
                Err(_) => Some(failure(Value::Null, PARSE_ERROR, "the message is not UTF-8")),
            }
        };
        if let Some(reply) = reply {
            write_message(&mut output, &reply)?;
        }
    }
}

/// Reads past the rest of the line without keeping it.
fn skip_line(input: &mut impl BufRead) -> io::Result<()> {
    loop {
        let buffer = input.fill_buf()?;
        if buffer.is_empty() {
            return Ok(());
        }
        let (used, ended) = match buffer.iter().position(|&b| b == b'\n') {
            Some(end) => (end + 1, true),
            None => (buffer.len(), false),
        };
        input.consume(used);
        if ended {
            return Ok(());
        }
    }
}

fn write_message(output: &mut impl Write, message: &Value) -> io::Result<()> {
    serde_json::to_writer(&mut *output, message)?;
    output.write_all(b"\n")?;
    output.flush()
}

/// The reply to one message; none to a notification.
pub fn answer(message: &str, context: &Context) -> Option<Value> {
    let Ok(message) = serde_json::from_str::<Value>(message) else {
        return Some(failure(Value::Null, PARSE_ERROR, "the message is not JSON"));
    };
    let Some(method) = message.get("method").and_then(Value::as_str) else {
        // A response to a request of ours (we send none), or no message at all.
        return message.get("id").is_none().then(|| failure(Value::Null, INVALID_REQUEST, "not a JSON-RPC request"));
    };
    // A notification (`notifications/initialized`, `notifications/cancelled`) needs no reply.
    let id = message.get("id")?.clone();
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => Ok(initialize(&params, context)),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": TOOLS.iter().map(Tool::describe).collect::<Vec<_>>() })),
        "tools/call" => call(&params, context),
        _ => Err((METHOD_NOT_FOUND, format!("no method {method}"))),
    };
    Some(match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err((code, text)) => failure(id, code, &text),
    })
}

fn failure(id: Value, code: i64, text: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": text } })
}

fn initialize(params: &Value, context: &Context) -> Value {
    let asked = params.get("protocolVersion").and_then(Value::as_str);
    let protocol = asked.filter(|asked| PROTOCOL_VERSIONS.contains(asked)).unwrap_or(PROTOCOL_VERSIONS[0]);
    json!({
        "protocolVersion": protocol,
        "capabilities": { "tools": {} },
        "serverInfo": { "name": SERVER_NAME, "title": "Buzzdome", "version": context.version },
        "instructions": instructions(&context.roots),
    })
}

fn call(params: &Value, context: &Context) -> Result<Value, (i64, String)> {
    let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
    let Some(tool) = TOOLS.iter().find(|tool| tool.name == name) else {
        return Err((INVALID_PARAMS, format!("no tool {name}")));
    };
    let arguments = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
    // A tool's failure is the assistant's to read and act on, not a protocol error.
    Ok(match (tool.run)(&Arguments { values: arguments, context }) {
        Ok(content) => json!({ "content": content, "isError": false }),
        Err(text) => json!({ "content": [text_block(&text)], "isError": true }),
    })
}

/// A tool's arguments, read with the error the assistant needs to fix them.
/// Every path is one inside the roots (`Roots::resolve`).
struct Arguments<'a> {
    values: Value,
    context: &'a Context,
}

impl Arguments<'_> {
    fn get(&self, name: &str) -> Option<&Value> {
        self.values.get(name)
    }

    fn path(&self, name: &str) -> Result<PathBuf, String> {
        let path = self.get(name).and_then(Value::as_str).ok_or_else(|| format!("{name} is missing: give an absolute path"))?;
        self.context.roots.resolve(Path::new(path))
    }

    fn paths(&self, name: &str) -> Result<Vec<PathBuf>, String> {
        let paths = self.get(name).and_then(Value::as_array).ok_or_else(|| format!("{name} is missing: give a list of absolute paths"))?;
        let resolve = |value: &Value| match value.as_str() {
            Some(path) => self.context.roots.resolve(Path::new(path)),
            None => Err(format!("{name} lists something that is not a path")),
        };
        paths.iter().map(resolve).collect()
    }
}

fn text_block(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

fn json_block(value: &impl Serialize) -> Vec<Value> {
    vec![text_block(&serde_json::to_string_pretty(value).expect("tool results serialize: plain data"))]
}

fn worded(error: WorkError) -> String {
    error.to_string()
}

/// `check`, saying also when the quiz names a theme this app does not have:
/// the quiz then shows the default theme.
fn noted(mut check: Check, context: &Context) -> Check {
    let themes = context.themes();
    let installed = |id: &str| themes.iter().any(|theme| theme.id == id);
    if let Some(theme) = check.theme.as_deref().filter(|id| !themes.is_empty() && !installed(id)) {
        check.left_out.push(format!("theme {theme} is not one this app has, so the quiz shows the default theme (list_themes lists them)"));
    }
    check
}

/// The themes as the assistant chooses from them: their id, name, colours
/// and look, and whether it is a design made on this computer, which
/// `save_theme` can change. Fonts are left out: a theme's fonts are files in
/// its package, which a slide's `font` (a font installed on the computer)
/// cannot name.
fn theme_choices(themes: &[quiz_core::Theme]) -> Vec<Value> {
    themes
        .iter()
        .enumerate()
        .map(|(index, theme)| {
            json!({
                "id": theme.id,
                "name": theme.name,
                "default": index == 0,
                "custom": !theme.id.starts_with(quiz_core::BUILTIN_PREFIX),
                "colors": theme.colors,
                "corners": theme.corners,
                "headings": theme.headings,
            })
        })
        .collect()
}

/// A check, with what to do next.
fn checked(check: &Check, ready: &str) -> Vec<Value> {
    let next = if check.is_ready() { ready } else { "Fix the problems and write the quiz again." };
    let mut content = json_block(check);
    content.push(text_block(next));
    content
}

struct Tool {
    name: &'static str,
    title: &'static str,
    description: &'static str,
    /// The tool only reads.
    read_only: bool,
    input: fn() -> Value,
    run: fn(&Arguments<'_>) -> Result<Vec<Value>, String>,
}

impl Tool {
    fn describe(&self) -> Value {
        json!({
            "name": self.name,
            "title": self.title,
            "description": self.description,
            "inputSchema": (self.input)(),
            "annotations": { "title": self.title, "readOnlyHint": self.read_only, "openWorldHint": false },
        })
    }
}

fn object(properties: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": properties, "required": required })
}

fn path_property(description: &str) -> Value {
    json!({ "type": "string", "description": description })
}

/// How the quizmaster's instructions are given to the assistant.
const QUIZMASTER_INSTRUCTIONS: &str =
    "The quizmaster's instructions for every quiz, which they write in Buzzdome. Follow them; what the quizmaster asks for in the chat wins over them:";

/// The quizmaster's `instructions` as `quiz_format` gives them: with how
/// they name slides and what every quiz needs.
fn given(instructions: &str) -> String {
    format!("{QUIZMASTER_INSTRUCTIONS}\n\n{instructions}\n\n{}\n{QUIZ_RULES}", crate::settings::SLIDE_WORDS)
}

/// What every quiz written over MCP needs, whatever the quizmaster's instructions say.
const QUIZ_RULES: &str = "Set settings.language to the quiz's language (cs or en), so that the voice reads it in that language. \
     Use pictures, sounds and videos only from the folders and never make up file names; without any, make a quiz of text only. \
     Save the quiz as a .quiz file named after its topic, then tell the quizmaster where it is and what its rounds are.";

const TOOLS: [Tool; 13] = [
    Tool {
        name: "quiz_format",
        title: "Read the quiz format",
        description: "The quizmaster's own instructions for every quiz, then the Buzzdome quiz file format: a guide to every field and the JSON Schema of quiz.json. Read it before writing a quiz.",
        read_only: true,
        input: || object(json!({}), &[]),
        run: |arguments| {
            let settings = AiSettings::read(&arguments.context.settings);
            Ok(vec![text_block(&given(settings.instructions())), text_block(crate::FORMAT_GUIDE), text_block(&serde_json::to_string_pretty(&crate::quiz_schema()).expect("JSON serializes"))])
        },
    },
    Tool {
        name: "list_themes",
        title: "List themes",
        description: "The themes (designs) this Buzzdome has for a quiz's theme field: id, name in Czech and English, colours, \
                      corners and heading case, and custom for the designs made with save_theme or brought by quiz files, which save_theme can change. \
                      The default comes first; a quiz without a theme shows it.",
        read_only: true,
        input: || object(json!({}), &[]),
        run: |args| Ok(json_block(&theme_choices(&args.context.themes()))),
    },
    Tool {
        name: "save_theme",
        title: "Save a design",
        description: "Makes a new named design (theme) for the quizmaster's quizzes, or changes one made before (give its id), and saves \
                      it in Buzzdome, where the quiz editor's Design gallery offers it. A design starts from one of the app's own themes (parent) \
                      and sets only what it changes: colours, corners, how headings are written, buzzer light colours, a background \
                      for each screen (default is every screen without its own) and fonts. A background is a picture or video from the \
                      folders, such as the quizmaster's photo, or an SVG picture you draw; from photos, look at them (look_at_picture) and \
                      take the colours from them. Text stays readable on any background: the app draws its own panels behind it, so keep \
                      the middle of a background calm. Changing a design keeps what the request leaves out; \"default\" takes the \
                      parent's value again. Then set the quiz's theme to the id it returns (write_quiz or change_quiz). \
                      Designs cannot be deleted here: the quizmaster deletes them in Buzzdome.",
        read_only: false,
        input: crate::theme_design::input_schema,
        run: |args| {
            let folder = args.context.themes_folder.as_deref().ok_or("this Buzzdome keeps no app data, so it cannot save a design")?;
            let tag = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |t| t.subsec_nanos() ^ std::process::id().rotate_left(16));
            let saved = crate::theme_design::save_theme(&args.values, &args.context.roots, &args.context.builtin_themes, folder, tag)?;
            let mut content = json_block(&saved);
            content.push(text_block(&format!(
                "Saved the design {}. Set a quiz's theme to \"{}\" to use it; Buzzdome shows it in the quiz editor's Design gallery once its window is active again.",
                saved.name.en, saved.id
            )));
            Ok(content)
        },
    },
    Tool {
        name: "list_fonts",
        title: "List fonts",
        description: "The fonts installed on this computer, which a slide's or category's style can name as \"font\". \
                      A font that is not installed where the quiz is shown falls back to the theme's.",
        read_only: true,
        input: || object(json!({}), &[]),
        run: |args| Ok(json_block(&(args.context.fonts)())),
    },
    Tool {
        name: "list_media_files",
        title: "List media files",
        description: "Lists the pictures, sounds and videos Buzzdome plays in a folder and the folders in it, with their sizes.",
        read_only: true,
        input: || object(json!({ "folder": path_property("Absolute path of the folder to look in.") }), &["folder"]),
        run: |args| workbench::list_media(&args.path("folder")?).map(|listing| json_block(&listing)).map_err(worded),
    },
    Tool {
        name: "look_at_picture",
        title: "Look at a picture",
        description: "Shows you a PNG, JPEG, GIF or WebP picture of up to 3 MB, to write questions about it or choose pictures for slides.",
        read_only: true,
        input: || object(json!({ "path": path_property("Absolute path of the picture.") }), &["path"]),
        run: |args| {
            let picture = workbench::picture(&args.path("path")?).map_err(worded)?;
            let data = base64::engine::general_purpose::STANDARD.encode(&picture.bytes);
            Ok(vec![json!({ "type": "image", "data": data, "mimeType": picture.mime_type })])
        },
    },
    Tool {
        name: "add_media",
        title: "Add media to a quiz",
        description: "Copies pictures, sounds and videos into a quiz folder (made if missing; a folder with other files is refused) \
                      and returns the name each has in the quiz, media/<file name>, to use in quiz.json. A name that does not work on \
                      every system is changed, and a different file of a name already used gets a number.",
        read_only: false,
        input: || {
            object(
                json!({
                    "folder": path_property("Absolute path of the quiz folder."),
                    "files": { "type": "array", "items": { "type": "string" }, "description": "Absolute paths of the files to copy." },
                }),
                &["folder", "files"],
            )
        },
        run: |args| workbench::add_media(&args.path("folder")?, &args.paths("files")?).map(|added| json_block(&added)).map_err(worded),
    },
    Tool {
        name: "write_quiz",
        title: "Write a quiz",
        description: "Writes a whole quiz as the quiz.json of a quiz folder (made if missing; a folder with other files than a quiz \
                      is refused), replacing the one there, and checks it: \
                      it lists what keeps the quiz from being played, such as a media file not added yet, and what did not fit the \
                      format and was left out.",
        read_only: false,
        input: write_quiz_input,
        run: |args| {
            let quiz = args.get("quiz").ok_or("quiz is missing: give the whole quiz as JSON")?;
            // A quiz sent as a JSON text reads as well as one sent as an object.
            let json = quiz.as_str().map_or_else(|| quiz.to_string(), str::to_owned);
            let check = workbench::write_quiz(&args.path("folder")?, &json).map_err(worded)?;
            Ok(checked(&noted(check, args.context), "The quiz is ready: save_quiz_file makes the .quiz file."))
        },
    },
    Tool {
        name: "change_quiz",
        title: "Change a quiz",
        description: "Changes the quiz.json of a quiz folder as the quizmaster asks, the way Buzzdome's editor does, without writing \
                      the whole quiz again: adds, edits, deletes and moves slides of every type, and changes the quiz's title, theme, \
                      settings, sounds, welcome screen, categories and pronunciation list. A list (categories, pronunciations) given in \
                      \"set\" is the whole list as it is to be, so read_quiz first (a value that is no list, as a slide's \"layout\" that is \
                      no list, is left out and named in leftOut: the list stays as it is); single entries of the pronunciation list change \
                      with \"addPronunciations\" ([{\"word\":..,\"sayAs\":..}]: each replaces the entry of its word, else is added) \
                      and \"removePronunciations\" ([word, ...]). A word is the same in small or capital letters, but one of one \
                      letter or all in capitals only as written (\"NATO\" is not \"nato\"); an entry past 200, longer than 80 characters, \
                      a second one for a word, or a word to remove that the list does not have is left out and named in leftOut. Slides are numbered from 1 in the order quiz.json lists them \
                      (read_quiz), before any of these changes. Each change is one of: \
                      {\"action\":\"add\",\"after\":N,\"slides\":[slide, ...]} (new slides after slide N, 0 for the start); \
                      {\"action\":\"edit\",\"slide\":N,\"set\":{fields}} (a merge patch of slide N: fields set to null are removed, \
                      the others stay); {\"action\":\"delete\",\"slide\":N}; {\"action\":\"move\",\"slide\":N,\"after\":M}; \
                      {\"action\":\"quiz\",\"set\":{\"title\"|\"theme\"|\"settings\"|\"sounds\"|\"welcome\"|\"categories\"|\"pronunciations\"|\"addPronunciations\"|\"removePronunciations\": ...}}. \
                      Slides and fields are written as quiz_format describes them. It returns how many changes were made, how many \
                      could not be read and were left out, and the check of the changed quiz; its leftOut names values quiz.json had \
                      that the app cannot read, which the rewritten quiz.json no longer has, and values the changes wrote that it could \
                      not read (out of range, say), which were left out or brought into range; a slide added is named by its id in quiz.json. \
                      When no change is left to write, quiz.json stays as it is and the reply has only leftOut, naming why.",
        read_only: false,
        input: || {
            let changes = crate::quiz_edits::edits_schema()["properties"]["changes"].clone();
            object(json!({ "folder": path_property("Absolute path of the quiz folder."), "changes": changes }), &["folder", "changes"])
        },
        run: |args| {
            let folder = args.path("folder")?;
            let changes = args.get("changes").ok_or("changes is missing: give a list of changes")?;
            // Changes sent as a JSON text read as well as a list.
            let changes = match changes.as_str() {
                Some(text) => serde_json::from_str(text).map_err(|e| format!("changes is not JSON: {e}"))?,
                None => changes.clone(),
            };
            let edits = crate::quiz_edits::read_edits(&json!({ "changes": changes }).to_string()).ok_or("changes is not a list of changes")?;
            // What the file has that the app cannot read is not written back: the assistant is told.
            let ReadQuiz { quiz, dropped } = Quiz::read_json(&workbench::read_quiz(&folder).map_err(worded)?).map_err(|e| e.to_string())?;
            let themes: Vec<String> = args.context.themes().into_iter().map(|theme| theme.id).collect();
            let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |t| t.as_nanos() as u64);
            let resolved = crate::quiz_edits::resolve(&quiz, &edits, &[], None, &themes, seed);
            let written = edits.changes.len() + edits.unread;
            let made = written - resolved.left_out;
            let told = format!("Made {made} of {written} changes; {} could not be read and were left out.", resolved.left_out);
            if resolved.changes.is_empty() {
                // Nothing to write: quiz.json stays as it is, and what was left out is named.
                let mut content = vec![text_block(&told)];
                if !resolved.dropped.is_empty() {
                    content.extend(json_block(&json!({ "leftOut": workbench::dropped_words(&resolved.dropped) })));
                }
                return Ok(content);
            }
            // A slide added is named by the id quiz.json gives it.
            let (changed, written_dropped) = crate::quiz_edits::apply_resolved(&quiz, &resolved);
            let json = serde_json::to_string_pretty(&changed).expect("a quiz serializes");
            let mut check = workbench::write_quiz(&folder, &json).map_err(worded)?;
            // What the file had that did not read, then what the changes wrote that did not.
            check.left_out.splice(0..0, workbench::dropped_words(&dropped).into_iter().chain(workbench::dropped_words(&written_dropped)));
            let mut content = vec![text_block(&told)];
            content.extend(checked(&noted(check, args.context), "The quiz is ready: save_quiz_file makes the .quiz file."));
            Ok(content)
        },
    },
    Tool {
        name: "read_quiz",
        title: "Read a quiz",
        description: "Returns the quiz.json of a quiz folder, to change a quiz written before (unpack_quiz_file makes a folder of a .quiz file).",
        read_only: true,
        input: || object(json!({ "folder": path_property("Absolute path of the quiz folder.") }), &["folder"]),
        run: |args| workbench::read_quiz(&args.path("folder")?).map(|json| vec![text_block(&json)]).map_err(worded),
    },
    Tool {
        name: "check_quiz",
        title: "Check a quiz",
        description: "Checks a quiz folder or a .quiz file as Buzzdome does: lists what keeps it from being played.",
        read_only: true,
        input: || object(json!({ "path": path_property("Absolute path of the quiz folder or .quiz file.") }), &["path"]),
        run: |args| workbench::check(&args.path("path")?).map(|check| checked(&noted(check, args.context), "The quiz is ready to play.")).map_err(worded),
    },
    Tool {
        name: "save_quiz_file",
        title: "Save the quiz file",
        description: "Makes the .quiz file of a quiz folder, with the media its slides use. A file of that name is replaced only with \
                      replace: true, which you give only when the quizmaster asked to replace that file. A quiz with problems is not \
                      saved; they are listed. The quizmaster opens the file in Buzzdome with File > Open.",
        read_only: false,
        input: || {
            object(
                json!({
                    "folder": path_property("Absolute path of the quiz folder."),
                    "file": path_property("Absolute path of the .quiz file to write."),
                    "replace": { "type": "boolean", "description": "Replace a file of that name; only when the quizmaster asked to.", "default": false },
                }),
                &["folder", "file"],
            )
        },
        run: |args| {
            let file = args.path("file")?;
            let replace = args.get("replace").and_then(Value::as_bool).unwrap_or(false);
            let check = workbench::pack(&args.path("folder")?, &file, replace, args.context.themes_folder.as_deref()).map_err(worded)?;
            let mut content = json_block(&noted(check, args.context));
            content.push(text_block(&format!("Saved {}.", file.display())));
            Ok(content)
        },
    },
    Tool {
        name: "unpack_quiz_file",
        title: "Unpack a quiz file",
        description: "Unpacks a .quiz file into a new quiz folder to change it; the folder must not exist yet. The quiz's own \
                      design, if it brings one, is added to the designs made on this computer unless one as new is there. It lists what keeps \
                      the quiz from being played, and what the file has that does not fit the format: the folder's quiz.json \
                      is written without it, so saving the quiz over the file loses it.",
        read_only: false,
        input: || {
            object(
                json!({
                    "file": path_property("Absolute path of the .quiz file."),
                    "folder": path_property("Absolute path of the new quiz folder."),
                }),
                &["file", "folder"],
            )
        },
        run: |args| {
            let check = workbench::unpack(&args.path("file")?, &args.path("folder")?, args.context.themes_folder.as_deref()).map_err(worded)?;
            Ok(json_block(&noted(check, args.context)))
        },
    },
];

/// `write_quiz` takes the quiz as the format's schema describes it.
fn write_quiz_input() -> Value {
    let mut quiz = crate::quiz_schema();
    let defs = quiz.as_object_mut().and_then(|schema| schema.remove("$defs")).unwrap_or_else(|| json!({}));
    if let Some(schema) = quiz.as_object_mut() {
        schema.remove("$schema");
    }
    let mut defs: Map<String, Value> = serde_json::from_value(defs).unwrap_or_default();
    defs.insert("Quiz".into(), quiz);
    json!({
        "type": "object",
        "properties": {
            "folder": path_property("Absolute path of the quiz folder."),
            "quiz": { "$ref": "#/$defs/Quiz", "description": "The whole quiz, as quiz.json holds it." },
        },
        "required": ["folder", "quiz"],
        "$defs": defs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::tests::{quiz_with_picture, scratch, PNG};

    /// A server that works in `roots`, with the settings in `settings`.
    fn context(roots: &[&Path], settings: PathBuf) -> Context {
        let roots = Roots::new(roots.iter().map(|root| crate::roots::allow(root, &[]).unwrap()).collect());
        Context { version: "1.2.3".into(), roots, settings, builtin_themes: Vec::new(), themes_folder: None, fonts: || vec!["Arial".into(), "Segoe UI".into()] }
    }

    /// The replies to `messages`, sent one per line, as a client reads them,
    /// from a server that works in `roots`, without settings.
    fn session(roots: &[&Path], messages: &[Value]) -> Vec<Value> {
        let input: String = messages.iter().map(|m| format!("{m}\n")).collect();
        let mut output = Vec::new();
        serve(input.as_bytes(), &mut output, &context(roots, roots[0].join("no-settings.json"))).unwrap();
        String::from_utf8(output).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect()
    }

    fn request(id: u32, method: &str, params: Value) -> Value {
        json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
    }

    fn call_tool(id: u32, name: &str, arguments: Value) -> Value {
        request(id, "tools/call", json!({ "name": name, "arguments": arguments }))
    }

    fn text(reply: &Value) -> String {
        reply["result"]["content"].as_array().unwrap().iter().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn a_client_connects_in_its_protocol_version_and_lists_the_tools() {
        let dir = scratch("mcp-hello");
        let replies = session(&[&dir], &[
            request(1, "initialize", json!({ "protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } })),
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            request(2, "tools/list", json!({})),
            request(3, "ping", json!({})),
            request(4, "initialize", json!({ "protocolVersion": "2099-01-01" })),
        ]);
        assert_eq!(replies.len(), 4, "a notification gets no reply");
        assert_eq!(replies[0]["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(replies[0]["result"]["serverInfo"], json!({ "name": "buzzdome", "title": "Buzzdome", "version": "1.2.3" }));
        let instructions = replies[0]["result"]["instructions"].as_str().unwrap();
        assert!(instructions.contains(&Roots::new(vec![std::fs::canonicalize(&dir).unwrap()]).describe()), "{instructions}");
        let tools: Vec<&str> = replies[1]["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(
            tools,
            ["quiz_format", "list_themes", "save_theme", "list_fonts", "list_media_files", "look_at_picture", "add_media", "write_quiz", "change_quiz", "read_quiz", "check_quiz", "save_quiz_file", "unpack_quiz_file"]
        );
        let write = &replies[1]["result"]["tools"][7]["inputSchema"];
        assert_eq!(write["$defs"]["Quiz"]["required"], json!(["schemaVersion", "title"]));
        assert!(write["$defs"]["Slide"].is_object());
        assert_eq!(replies[2], json!({ "jsonrpc": "2.0", "id": 3, "result": {} }));
        assert_eq!(replies[3]["result"]["protocolVersion"], PROTOCOL_VERSIONS[0]);
    }

    #[test]
    fn the_format_starts_with_the_quizmasters_instructions_as_they_are_now() {
        let dir = scratch("mcp-instructions");
        let quizzes = dir.join("quizzes");
        std::fs::create_dir_all(&quizzes).unwrap();
        let settings = dir.join(crate::settings::SETTINGS_FILE);
        let context = context(&[&quizzes], settings.clone());
        let format = || {
            let reply = answer(&call_tool(1, "quiz_format", json!({})).to_string(), &context).unwrap();
            reply["result"]["content"].as_array().unwrap().iter().map(|block| block["text"].as_str().unwrap().to_string()).collect::<Vec<_>>()
        };
        let blocks = format();
        assert_eq!(blocks.len(), 3);
        assert_eq!(blocks[0], given(crate::settings::default_instructions(crate::settings::Language::En)));
        assert!(blocks[0].contains("settings.language") && blocks[0].contains(".quiz file") && blocks[0].contains("is a billboard"), "{}", blocks[0]);
        assert_eq!(blocks[1], crate::FORMAT_GUIDE);
        std::fs::write(&settings, r#"{ "language": "cs" }"#).unwrap();
        assert_eq!(format()[0], given(crate::settings::default_instructions(crate::settings::Language::Cs)), "the default ones in the quizmaster's language");
        std::fs::write(&settings, r#"{ "instructions": "Two rounds for children." }"#).unwrap();
        assert_eq!(format()[0], given("Two rounds for children."), "read again, with no restart");
        let initialize = answer(&request(2, "initialize", json!({})).to_string(), &context).unwrap();
        let start: String = initialize["result"]["instructions"].as_str().unwrap().chars().take(512).collect();
        assert!(start.contains("call quiz_format") && start.contains("only a topic") && start.contains(&context.roots.describe()), "{start}");
    }

    #[test]
    fn an_assistant_makes_a_quiz_file_with_a_picture() {
        let dir = scratch("mcp-flow");
        let photo = dir.join("brno.png");
        std::fs::write(&photo, PNG).unwrap();
        let folder = dir.join("quiz");
        let file = dir.join("Capitals.quiz");
        let quiz: Value = serde_json::from_str(&quiz_with_picture("media/brno.png")).unwrap();
        let replies = session(&[&dir], &[
            call_tool(1, "write_quiz", json!({ "folder": folder, "quiz": quiz })),
            call_tool(2, "save_quiz_file", json!({ "folder": folder, "file": file })),
            call_tool(3, "add_media", json!({ "folder": folder, "files": [photo] })),
            call_tool(4, "check_quiz", json!({ "path": folder })),
            call_tool(5, "save_quiz_file", json!({ "folder": folder, "file": file })),
            call_tool(6, "look_at_picture", json!({ "path": photo })),
            call_tool(7, "list_media_files", json!({ "folder": dir })),
            call_tool(8, "save_quiz_file", json!({ "folder": folder, "file": file })),
            call_tool(9, "save_quiz_file", json!({ "folder": folder, "file": file, "replace": true })),
            call_tool(10, "read_quiz", json!({ "folder": folder })),
        ]);
        assert_eq!(replies[0]["result"]["isError"], false);
        assert!(text(&replies[0]).contains("media/brno.png: the file is missing"), "{}", text(&replies[0]));
        assert_eq!(replies[1]["result"]["isError"], true);
        assert!(text(&replies[2]).contains(r#""reference": "media/brno.png""#));
        assert!(text(&replies[3]).contains(r#""problems": []"#));
        assert_eq!(replies[4]["result"]["isError"], false, "{}", text(&replies[4]));
        assert!(crate::workbench::check(&file).unwrap().is_ready());
        let data = base64::engine::general_purpose::STANDARD.encode(PNG);
        assert_eq!(replies[5]["result"]["content"][0], json!({ "type": "image", "data": data, "mimeType": "image/png" }));
        assert!(text(&replies[6]).contains("brno.png"));
        assert!(text(&replies[7]).contains("exists already"), "{}", text(&replies[7]));
        assert_eq!(replies[8]["result"]["isError"], false, "{}", text(&replies[8]));
        assert!(text(&replies[9]).contains("Capital of Moravia?"));
    }

    #[test]
    fn the_assistant_hears_which_fonts_are_installed() {
        let dir = scratch("mcp-fonts");
        let replies = session(&[&dir], &[call_tool(1, "list_fonts", json!({}))]);
        assert!(text(&replies[0]).contains("Segoe UI"), "{}", text(&replies[0]));
    }

    #[test]
    fn an_assistant_changes_a_quiz_slide_by_slide_as_the_editor_does() {
        let dir = scratch("mcp-change");
        let folder = dir.join("quiz");
        let quiz: Value = serde_json::from_str(&quiz_with_picture("")).unwrap();
        let changes = json!([
            { "action": "edit", "slide": 2, "set": { "text": "Capital of Bohemia?", "answers": ["Prague", "Brno"] } },
            { "action": "add", "after": 3, "slides": [{ "type": "final", "title": "Results" }] },
            { "action": "move", "slide": 3, "after": 1 },
            { "action": "delete", "slide": 1 },
            { "action": "quiz", "set": { "title": "Cities" } },
            { "action": "edit", "slide": 7, "set": { "title": "none" } },
        ]);
        let replies = session(&[&dir], &[call_tool(1, "write_quiz", json!({ "folder": folder, "quiz": quiz })), call_tool(2, "change_quiz", json!({ "folder": folder, "changes": changes }))]);
        assert_eq!(replies[1]["result"]["isError"], false, "{}", text(&replies[1]));
        assert!(text(&replies[1]).starts_with("Made 5 of 6 changes; 1 could not be read"), "{}", text(&replies[1]));
        let changed = Quiz::read_json(&crate::workbench::read_quiz(&folder).unwrap()).unwrap().quiz;
        let kinds: Vec<String> = changed.slides.iter().map(|slide| serde_json::to_value(slide).unwrap()["type"].as_str().unwrap().to_string()).collect();
        assert_eq!(kinds, ["endOfRound", "question", "final"]);
        assert_eq!(changed.title, "Cities");
        assert!(serde_json::to_string(&changed.slides[1]).unwrap().contains("Capital of Bohemia?"));
        // Changes sent as a JSON text are read too; what is not changes, or no quiz, is the assistant's to fix.
        let more = json!([{ "action": "delete", "slide": 3 }]).to_string();
        let replies = session(&[&dir], &[
            call_tool(1, "change_quiz", json!({ "folder": folder, "changes": more })),
            call_tool(2, "change_quiz", json!({ "folder": folder, "changes": "not json" })),
            call_tool(3, "change_quiz", json!({ "folder": dir.join("missing"), "changes": [] })),
        ]);
        assert_eq!(replies[0]["result"]["isError"], false, "{}", text(&replies[0]));
        assert_eq!(Quiz::read_json(&crate::workbench::read_quiz(&folder).unwrap()).unwrap().quiz.slides.len(), 2);
        assert_eq!((replies[1]["result"]["isError"].clone(), replies[2]["result"]["isError"].clone()), (json!(true), json!(true)));
    }

    #[test]
    fn an_assistant_sets_everything_the_editor_does_for_reading_aloud_layout_and_text_styles() {
        let dir = scratch("mcp-change-all");
        let folder = dir.join("quiz");
        let quiz: Value = serde_json::from_str(&quiz_with_picture("")).unwrap();
        let reading = json!({ "readAloud": "questionAndAnswers", "readCorrectAnswer": true, "readInfoSlides": true, "language": "en", "voice": 6, "voiceSpeed": 90, "clockAfterReading": true });
        let h1 = quiz_core::stored_text_size(200, 66).unwrap();
        let changes = json!([
            { "action": "quiz", "set": { "settings": reading, "pronunciations": [{ "word": "Connery", "sayAs": "Konery" }, { "word": "Goethe", "sayAs": "Gerta" }] } },
            { "action": "edit", "slide": 2, "set": { "readAs": "Capital of Moravia, the land?", "style": { "headline": { "size": h1, "bold": true, "font": "Georgia" } } } },
            { "action": "edit", "slide": 1, "set": { "layout": [
                { "kind": "part", "part": "title", "x": 100, "y": 80, "w": 1720, "h": 200 },
                { "kind": "text", "text": "Good luck", "style": { "size": 160, "bold": true }, "x": 100, "y": 600, "w": 900, "h": 160 }
            ] } },
        ]);
        let replies = session(&[&dir], &[call_tool(1, "write_quiz", json!({ "folder": folder, "quiz": quiz })), call_tool(2, "change_quiz", json!({ "folder": folder, "changes": changes }))]);
        assert!(text(&replies[1]).starts_with("Made 3 of 3 changes"), "{}", text(&replies[1]));
        let written = || -> Value { serde_json::from_str(&crate::workbench::read_quiz(&folder).unwrap()).unwrap() };
        let quiz = written();
        for (key, value) in reading.as_object().unwrap() {
            assert_eq!(&quiz["settings"][key], value, "settings.{key}");
        }
        assert_eq!(quiz["slides"][1]["readAs"], "Capital of Moravia, the land?");
        assert_eq!(quiz["slides"][1]["style"]["headline"], json!({ "size": h1, "bold": true, "font": "Georgia" }));
        assert_eq!(quiz["slides"][0]["layout"][1]["style"], json!({ "size": 160, "bold": true }));
        assert_eq!(quiz["slides"][0]["layout"][0]["part"], "title");
        assert_eq!(quiz["schemaVersion"], 6, "a free layout writes schema 6");
        // The pronunciation list is read back by read_quiz, then changed whole: an entry edited, one removed, one added; then emptied.
        let replies = session(&[&dir], &[
            call_tool(1, "read_quiz", json!({ "folder": folder })),
            call_tool(2, "change_quiz", json!({ "folder": folder, "changes": [{ "action": "quiz", "set": { "pronunciations": [{ "word": "Connery", "sayAs": "Konnery" }, { "word": "Dvořák", "sayAs": "Dvorzhak" }] } }] })),
        ]);
        assert!(text(&replies[0]).contains("\"sayAs\": \"Gerta\""), "{}", text(&replies[0]));
        assert_eq!(written()["pronunciations"], json!([{ "word": "Connery", "sayAs": "Konnery" }, { "word": "Dvořák", "sayAs": "Dvorzhak" }]));
        session(&[&dir], &[call_tool(1, "change_quiz", json!({ "folder": folder, "changes": [{ "action": "quiz", "set": { "pronunciations": [] } }] }))]);
        assert!(written().get("pronunciations").is_none());
        // The format tells an assistant how: reading aloud, readAs, the list, layout and headings as sizes.
        let replies = session(&[&dir], &[call_tool(1, "quiz_format", json!({}))]);
        let format = text(&replies[0]);
        for told in ["pronunciations", "readAs", "clockAfterReading", "Free layout", "heading 1 is 200 %"] {
            assert!(format.contains(told), "quiz_format says {told}");
        }
    }

    #[test]
    fn writing_or_changing_a_value_that_does_not_read_says_so_in_left_out() {
        let dir = scratch("mcp-left-out");
        let folder = dir.join("quiz");
        let mut quiz: Value = serde_json::from_str(&quiz_with_picture("")).unwrap();
        quiz["slides"][0]["layout"] = json!([{ "kind": "text", "text": "Hi", "style": { "size": 999 }, "x": 0, "y": 0, "w": 400, "h": 100 }]);
        let size = json!([{ "action": "edit", "slide": 2, "set": { "style": { "headline": { "size": 250 } } } }, { "action": "quiz", "set": { "settings": { "voice": 99 } } }]);
        let replies = session(&[&dir], &[call_tool(1, "write_quiz", json!({ "folder": folder, "quiz": quiz })), call_tool(2, "change_quiz", json!({ "folder": folder, "changes": size }))]);
        let left_out = |reply: &Value| -> Value {
            let check = reply["result"]["content"].as_array().unwrap().iter().find_map(|c| c["text"].as_str().and_then(|t| serde_json::from_str::<Value>(t).ok())).unwrap();
            check["leftOut"].clone()
        };
        assert_eq!(left_out(&replies[0]), json!(["slide r1: the style value layout.0.style.size cannot be read"]), "{}", text(&replies[0]));
        assert_eq!(
            left_out(&replies[1]),
            json!([
                "slide q1: the style value style.headline cannot be read",
                "the value settings.voice cannot be read as written, so the default or the nearest value allowed applies"
            ]),
            "{}",
            text(&replies[1])
        );
    }

    #[test]
    fn left_out_names_an_added_slide_by_its_id_in_quiz_json_and_a_list_that_is_no_list_keeps_the_list() {
        let dir = scratch("mcp-left-out-named");
        let folder = dir.join("quiz");
        let mut quiz: Value = serde_json::from_str(&quiz_with_picture("")).unwrap();
        quiz["pronunciations"] = json!([{ "word": "Connery", "sayAs": "Koneri" }, { "word": "Goethe", "sayAs": "Gete" }]);
        let changes = json!([
            { "action": "add", "after": 3, "slides": [{ "type": "billboard", "title": "Bonus", "style": { "headline": { "size": 999 } } }] },
            { "action": "quiz", "set": { "title": "Towns", "pronunciations": { "word": "Dvořák", "sayAs": "Dvorzhak" } } },
        ]);
        let replies = session(&[&dir], &[call_tool(1, "write_quiz", json!({ "folder": folder, "quiz": quiz })), call_tool(2, "change_quiz", json!({ "folder": folder, "changes": changes }))]);
        let written: Value = serde_json::from_str(&crate::workbench::read_quiz(&folder).unwrap()).unwrap();
        assert_eq!(written["title"], "Towns");
        assert_eq!(written["pronunciations"], quiz["pronunciations"], "the list stays");
        let added = written["slides"][3]["id"].as_str().unwrap().to_string();
        assert_eq!(written["slides"][3]["title"], "Bonus");
        let check = replies[1]["result"]["content"].as_array().unwrap().iter().find_map(|c| c["text"].as_str().and_then(|t| serde_json::from_str::<Value>(t).ok())).unwrap();
        assert_eq!(
            check["leftOut"],
            json!([
                format!("slide {added}: the style value style.headline cannot be read"),
                "the value pronunciations is no list, so it was left out and the list stays as it is; addPronunciations and removePronunciations change single entries"
            ]),
            "{}",
            text(&replies[1])
        );
    }

    #[test]
    fn a_change_that_is_only_left_out_names_why_and_leaves_the_quiz_as_it_was() {
        let dir = scratch("mcp-left-out-alone");
        let folder = dir.join("quiz");
        let mut quiz: Value = serde_json::from_str(&quiz_with_picture("")).unwrap();
        quiz["pronunciations"] = json!([{ "word": "Connery", "sayAs": "Koneri" }]);
        let changes = json!([{ "action": "quiz", "set": { "pronunciations": { "word": "Dvořák", "sayAs": "Dvorzhak" } } }]);
        session(&[&dir], &[call_tool(1, "write_quiz", json!({ "folder": folder, "quiz": quiz }))]);
        let before = crate::workbench::read_quiz(&folder).unwrap();
        let replies = session(&[&dir], &[call_tool(1, "change_quiz", json!({ "folder": folder, "changes": changes }))]);
        assert_eq!(crate::workbench::read_quiz(&folder).unwrap(), before, "nothing is written");
        assert!(text(&replies[0]).contains("Made 0 of 1 changes; 1 could not be read"), "{}", text(&replies[0]));
        let told = replies[0]["result"]["content"].as_array().unwrap().iter().find_map(|c| c["text"].as_str().and_then(|t| serde_json::from_str::<Value>(t).ok()));
        assert_eq!(
            told.map(|told| told["leftOut"].clone()),
            Some(json!(["the value pronunciations is no list, so it was left out and the list stays as it is; addPronunciations and removePronunciations change single entries"])),
            "{}",
            text(&replies[0])
        );
    }

    #[test]
    fn a_change_says_which_values_the_rewritten_quiz_lost_because_they_cannot_be_read() {
        let dir = scratch("mcp-change-dropped");
        let folder = dir.join("quiz");
        std::fs::create_dir_all(&folder).unwrap();
        let quiz = json!({
            "schemaVersion": quiz_core::SCHEMA_VERSION, "title": "Capitals",
            "slides": [
                { "id": "r1", "type": "billboard", "title": "Round 1", "style": { "headline": { "color": "gold" } } },
                { "id": "q1", "type": "question", "mode": "everyone", "text": "Capital of Moravia?", "answers": ["Brno", "Olomouc"], "correct": [{ "answer": 0 }] }
            ]
        });
        std::fs::write(folder.join("quiz.json"), quiz.to_string()).unwrap();
        let title = json!([{ "action": "quiz", "set": { "title": "Cities" } }]);
        let replies = session(&[&dir], &[call_tool(1, "check_quiz", json!({ "path": folder })), call_tool(2, "change_quiz", json!({ "folder": folder, "changes": title }))]);
        let left_out = |reply: &Value| -> Value {
            let check = reply["result"]["content"].as_array().unwrap().iter().find_map(|c| c["text"].as_str().and_then(|t| serde_json::from_str::<Value>(t).ok())).unwrap();
            check["leftOut"].clone()
        };
        let lost = json!(["slide r1: the style value style.headline cannot be read"]);
        assert_eq!(left_out(&replies[0]), lost);
        assert_eq!(left_out(&replies[1]), lost, "{}", text(&replies[1]));
        // Once rewritten, nothing more is lost, and a change says so.
        let replies = session(&[&dir], &[call_tool(1, "change_quiz", json!({ "folder": folder, "changes": [{ "action": "quiz", "set": { "title": "Towns" } }] }))]);
        assert_eq!(left_out(&replies[0]), json!([]));
    }

    /// Two of the app's own themes, as the app has them.
    fn builtin_themes() -> Vec<quiz_core::ThemeSource> {
        let read = |json: &str| quiz_core::ThemeSource { manifest: quiz_core::ThemeManifest::from_json(json).unwrap().0, root: String::new() };
        vec![
            read(include_str!("../../../app/src-tauri/themes/builtin.classic/theme.json")),
            read(include_str!("../../../app/src-tauri/themes/builtin.night/theme.json")),
        ]
    }

    #[test]
    fn an_assistant_makes_a_design_from_a_photo_and_changes_it_but_never_deletes_one() {
        let dir = scratch("mcp-design");
        let photo = dir.join("forest.png");
        std::fs::write(&photo, PNG).unwrap();
        let themes = dir.join("app-data").join(quiz_file::theme_package::THEMES_FOLDER);
        let mut context = context(&[&dir], dir.join("no-settings.json"));
        context.builtin_themes = builtin_themes();
        context.themes_folder = Some(themes.clone());
        let reply = |id: u32, arguments: Value| answer(&call_tool(id, "save_theme", arguments).to_string(), &context).unwrap();
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1920 1080"><rect width="1920" height="1080" fill="#123"/></svg>"##;
        let made = reply(1, json!({
            "name": { "cs": "Podzimní les", "en": "Autumn forest" },
            "parent": "builtin.night",
            "colors": { "accent": "#e07a1f", "answerA": "#7a4b1f" },
            "corners": "square",
            "backgrounds": { "default": photo, "final": { "svg": svg } },
        }));
        assert_eq!(made["result"]["isError"], false, "{}", text(&made));
        let saved: Value = serde_json::from_str(text(&made).split("\nSaved").next().unwrap()).unwrap();
        let id = saved["id"].as_str().unwrap().to_string();
        assert!(id.starts_with("custom.autumn-forest-"), "{id}");
        assert_eq!(saved["version"], "1.0.0");

        // It is one of the themes now, with what it leaves out from its parent.
        let listed = context.themes();
        let design = listed.iter().find(|theme| theme.id == id).unwrap();
        let night = listed.iter().find(|theme| theme.id == "builtin.night").unwrap();
        assert_eq!((design.colors.accent.as_str(), design.corners), ("#e07a1f", quiz_core::Corners::Square));
        assert_eq!(design.colors.text, night.colors.text);
        let (default, drawn) = (design.backgrounds.question.path.clone(), design.backgrounds.r#final.path.clone());
        assert!(default.starts_with("backgrounds/default-") && default.ends_with(".png"), "{default}");
        assert!(drawn.starts_with("backgrounds/final-") && drawn.ends_with(".svg"), "{drawn}");
        assert_eq!(std::fs::read(themes.join(&id).join(&default)).unwrap(), PNG);

        // A second design of that name is refused; the first is changed by its id, keeping the rest.
        let again = reply(2, json!({ "name": "Autumn forest" }));
        assert!(text(&again).contains(&id), "{}", text(&again));
        let changed = reply(3, json!({ "id": id, "colors": { "answerA": "default" }, "headings": "uppercase", "backgrounds": { "final": "default" } }));
        assert_eq!(changed["result"]["isError"], false, "{}", text(&changed));
        let design = context.themes().into_iter().find(|theme| theme.id == id).unwrap();
        assert_eq!(design.colors.accent, "#e07a1f");
        assert_eq!(design.colors.answer_a, night.colors.answer_a);
        assert_eq!(design.headings, quiz_core::HeadingCase::Uppercase);
        assert_eq!(design.backgrounds.r#final.path, default, "final falls back to the design's own default");
        assert!(!themes.join(&id).join(&drawn).exists(), "a file no longer named goes");
        // A new picture gets a new name, so no window shows the old one from its cache.
        let replaced = reply(31, json!({ "id": id, "backgrounds": { "default": photo } }));
        assert_eq!(replaced["result"]["isError"], false, "{}", text(&replaced));
        let design = context.themes().into_iter().find(|theme| theme.id == id).unwrap();
        assert_ne!(design.backgrounds.question.path, default);
        assert!(!themes.join(&id).join(&default).exists());

        // "default" takes the parent's again, also over a value only a newer app knows.
        let manifest = themes.join(&id).join("theme.json");
        let mut newer: Value = serde_json::from_str(&std::fs::read_to_string(&manifest).unwrap()).unwrap();
        newer["corners"] = json!("pill");
        std::fs::write(&manifest, newer.to_string()).unwrap();
        assert_eq!(reply(37, json!({ "id": id, "corners": "default" }))["result"]["isError"], false);
        let written: Value = serde_json::from_str(&std::fs::read_to_string(&manifest).unwrap()).unwrap();
        assert_eq!(written.get("corners"), None, "{written}");

        // A name is the design's own: not another design's, nor one of the app's, whatever the case.
        let other = reply(32, json!({ "name": "Sea" }));
        assert_eq!(other["result"]["isError"], false, "{}", text(&other));
        let other_id = serde_json::from_str::<Value>(text(&other).split("\nSaved").next().unwrap()).unwrap()["id"].as_str().unwrap().to_string();
        for (bad, says) in [
            (json!({ "id": other_id, "name": "AUTUMN  forest" }), "name of a design"),
            (json!({ "name": { "cs": "Noc", "en": "night" } }), "app's own themes"),
        ] {
            let refused = reply(33, bad.clone());
            assert_eq!(refused["result"]["isError"], true, "{bad}");
            assert!(text(&refused).contains(says), "{bad}: {}", text(&refused));
        }
        assert_eq!(reply(34, json!({ "id": other_id, "name": "sea", "id2": null }))["result"]["isError"], true, "unknown fields are refused");
        assert_eq!(reply(35, json!({ "id": other_id, "name": "sea" }))["result"]["isError"], false, "a design may keep its own name in other case");
        assert_eq!(reply(36, json!({ "id": null, "name": "Lake" }))["result"]["isError"], false, "an id of null makes a new design");

        // Wrong requests are told, and change nothing.
        for (bad, says) in [
            (json!({ "id": "builtin.night", "colors": { "text": "#000000" } }), "app's own themes"),
            (json!({ "name": "X", "colors": { "txt": "#000000" } }), "colors has no txt"),
            (json!({ "name": "X", "colors": { "text": "black" } }), "not #rrggbb"),
            (json!({ "name": "X", "parent": "custom.other-1" }), "not one of the app's own themes"),
            (json!({ "name": "X", "backgrounds": { "default": { "svg": "<html></html>" } } }), "not an SVG picture"),
            (json!({ "name": "X", "backgrounds": { "default": dir.join("no-settings.json") } }), "not a picture or video"),
            (json!({ "name": "X", "fonts": { "heading": photo } }), "not a WOFF2"),
            (json!({ "name": "X", "backgrounds": { "default": "/etc/passwd.png" } }), ""),
            (json!({ "colors": {} }), "name is missing"),
        ] {
            let refused = reply(4, bad.clone());
            assert_eq!(refused["result"]["isError"], true, "{bad}");
            assert!(text(&refused).contains(says), "{bad}: {}", text(&refused));
        }
        std::fs::write(dir.join("fake.png"), b"not a picture").unwrap();
        assert!(text(&reply(5, json!({ "name": "X", "backgrounds": { "default": dir.join("fake.png") } }))).contains("is not the png file"));
        assert_eq!(context.themes().len(), 5);

        // Nothing changes while the app runs a show.
        let hold = quiz_file::theme_package::hold_for_show(&themes).unwrap();
        let refused = reply(7, json!({ "id": id, "colors": { "accent": "#000000" } }));
        assert!(text(&refused).contains("a show is running"), "{}", text(&refused));
        drop(hold);

        // There is no tool to delete a design.
        let tools = answer(&request(6, "tools/list", json!({})).to_string(), &context).unwrap();
        let names: Vec<&str> = tools["result"]["tools"].as_array().unwrap().iter().map(|tool| tool["name"].as_str().unwrap()).collect();
        assert!(!names.iter().any(|name| name.contains("delete") || name.contains("remove")), "{names:?}");
    }

    #[test]
    fn a_quiz_file_carries_its_design_to_another_computer() {
        let dir = scratch("mcp-design-quiz");
        let mine = dir.join("mine");
        let mut context = context(&[&dir], dir.join("no-settings.json"));
        context.builtin_themes = builtin_themes();
        context.themes_folder = Some(mine.clone());
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1920 1080"></svg>"#;
        let made = answer(&call_tool(1, "save_theme", json!({ "name": "Sea", "backgrounds": { "default": { "svg": svg } } })).to_string(), &context).unwrap();
        let id = context.themes().last().unwrap().id.clone();
        assert!(id.starts_with("custom.sea-"), "{}", text(&made));
        let folder = dir.join("quiz");
        let mut quiz: Value = serde_json::from_str(&quiz_with_picture("media/brno.png")).unwrap();
        quiz["theme"] = json!(id);
        std::fs::write(dir.join("brno.png"), PNG).unwrap();
        let file = dir.join("Sea.quiz");
        let reply = |id: u32, name: &str, arguments: Value, context: &Context| answer(&call_tool(id, name, arguments).to_string(), context).unwrap();
        reply(2, "write_quiz", json!({ "folder": folder, "quiz": quiz }), &context);
        reply(3, "add_media", json!({ "folder": folder, "files": [dir.join("brno.png")] }), &context);
        let saved = reply(4, "save_quiz_file", json!({ "folder": folder, "file": file }), &context);
        assert_eq!(saved["result"]["isError"], false, "{}", text(&saved));

        // Elsewhere the design is not there until the quiz file brings it.
        let mut theirs = context;
        theirs.themes_folder = Some(dir.join("theirs"));
        assert!(text(&reply(5, "check_quiz", json!({ "path": file }), &theirs)).contains("is not one this app has"));
        let unpacked = reply(6, "unpack_quiz_file", json!({ "file": file, "folder": dir.join("copy") }), &theirs);
        assert!(!text(&unpacked).contains("is not one this app has"), "{}", text(&unpacked));
        assert!(theirs.themes().iter().any(|theme| theme.id == id));

        // Saved again where the design is not installed, the quiz file still brings it.
        let mut nowhere = theirs;
        nowhere.themes_folder = None;
        let again = dir.join("Again.quiz");
        assert_eq!(reply(7, "save_quiz_file", json!({ "folder": dir.join("copy"), "file": again }), &nowhere)["result"]["isError"], false);
        nowhere.themes_folder = Some(dir.join("third"));
        reply(8, "unpack_quiz_file", json!({ "file": again, "folder": dir.join("copy-again") }), &nowhere);
        assert!(nowhere.themes().iter().any(|theme| theme.id == id));
    }

    #[test]
    fn the_assistant_sees_the_apps_themes_and_hears_of_a_theme_it_does_not_have() {
        let dir = scratch("mcp-themes");
        let mut context = context(&[&dir], dir.join("no-settings.json"));
        context.builtin_themes = builtin_themes();
        let mut quiz: Value = serde_json::from_str(&quiz_with_picture("media/x.png")).unwrap();
        let folder = dir.join("quiz");
        let reply = |message: Value| answer(&message.to_string(), &context).unwrap();
        let themes = reply(call_tool(1, "list_themes", json!({})));
        let listed: Value = serde_json::from_str(&text(&themes)).unwrap();
        assert_eq!(listed[0]["id"], "builtin.classic");
        assert_eq!(listed[0]["name"]["cs"], "Klasický");
        assert_eq!(listed[0]["default"], true);
        assert_eq!(listed[0]["custom"], false);
        assert!(listed[0]["colors"]["accent"].is_string() && listed[0].get("backgrounds").is_none(), "{listed}");
        let note = "theme builtin.gone is not one this app has";
        quiz["theme"] = json!("builtin.classic");
        assert!(!text(&reply(call_tool(2, "write_quiz", json!({ "folder": folder, "quiz": quiz })))).contains("is not one this app has"));
        quiz["theme"] = json!("builtin.gone");
        assert!(text(&reply(call_tool(3, "write_quiz", json!({ "folder": folder, "quiz": quiz })))).contains(note));
        assert!(text(&reply(call_tool(4, "check_quiz", json!({ "path": folder })))).contains(note));
    }

    #[test]
    fn nothing_outside_the_roots_is_read_or_written() {
        let dir = scratch("mcp-roots");
        let (quizzes, private) = (dir.join("quizzes"), dir.join("private"));
        std::fs::create_dir_all(&quizzes).unwrap();
        std::fs::create_dir_all(&private).unwrap();
        std::fs::write(private.join("photo.png"), PNG).unwrap();
        std::fs::write(private.join(quiz_file::QUIZ_JSON), quiz_with_picture("media/x.png")).unwrap();
        let quiz: Value = serde_json::from_str(&quiz_with_picture("media/x.png")).unwrap();
        let replies = session(&[&quizzes], &[
            call_tool(1, "write_quiz", json!({ "folder": private, "quiz": quiz })),
            call_tool(2, "look_at_picture", json!({ "path": private.join("photo.png") })),
            call_tool(3, "list_media_files", json!({ "folder": dir })),
            call_tool(4, "add_media", json!({ "folder": quizzes.join("q"), "files": [private.join("photo.png")] })),
            call_tool(5, "read_quiz", json!({ "folder": private })),
            call_tool(6, "save_quiz_file", json!({ "folder": quizzes.join("q"), "file": private.join("q.quiz") })),
            call_tool(7, "write_quiz", json!({ "folder": quizzes.join("../private"), "quiz": quiz })),
        ]);
        for reply in &replies {
            assert_eq!(reply["result"]["isError"], true, "{reply}");
        }
        assert!(text(&replies[0]).contains("outside the folders"), "{}", text(&replies[0]));
        assert!(text(&replies[6]).contains(".."));
        assert!(!quizzes.join("q").exists() && !private.join("q.quiz").exists());
        assert_eq!(std::fs::read_to_string(private.join(quiz_file::QUIZ_JSON)).unwrap(), quiz_with_picture("media/x.png"));
    }

    #[cfg(unix)]
    #[test]
    fn a_quiz_json_linked_out_of_the_roots_is_not_read() {
        let dir = scratch("mcp-link");
        let quizzes = dir.join("quizzes");
        std::fs::create_dir_all(quizzes.join("q")).unwrap();
        std::fs::write(dir.join("secret.json"), "{}").unwrap();
        std::os::unix::fs::symlink(dir.join("secret.json"), quizzes.join("q").join(quiz_file::QUIZ_JSON)).unwrap();
        let replies = session(&[&quizzes], &[call_tool(1, "read_quiz", json!({ "folder": quizzes.join("q") }))]);
        assert_eq!(replies[0]["result"]["isError"], true);
        assert!(text(&replies[0]).contains("leads out of its quiz folder"), "{}", text(&replies[0]));
    }

    #[test]
    fn a_relative_path_or_a_missing_argument_is_the_assistants_to_fix() {
        let dir = scratch("mcp-arguments");
        let folder = dir.join("q");
        let replies = session(&[&dir], &[
            call_tool(1, "check_quiz", json!({ "path": "quiz" })),
            call_tool(2, "add_media", json!({ "folder": folder })),
            call_tool(3, "write_quiz", json!({ "folder": folder })),
        ]);
        assert_eq!(text(&replies[0]), "quiz is not an absolute path");
        assert_eq!(text(&replies[1]), "files is missing: give a list of absolute paths");
        assert_eq!(text(&replies[2]), "quiz is missing: give the whole quiz as JSON");
        assert!(replies.iter().all(|reply| reply["result"]["isError"] == true));
    }

    #[test]
    fn what_is_not_a_request_gets_a_protocol_error() {
        let mut input = b"not json\n\n{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"resources/list\"}\n".to_vec();
        input.extend(b"{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"format\"}}\n");
        input.extend(vec![b'x'; MAX_MESSAGE_BYTES as usize + 10]);
        input.extend(b"\n{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"ping\"}\n");
        let mut output = Vec::new();
        let context = Context { version: "1".into(), roots: Roots::default(), settings: PathBuf::new(), builtin_themes: Vec::new(), themes_folder: None, fonts: Vec::new };
        serve(&input[..], &mut output, &context).unwrap();
        let replies: Vec<Value> = String::from_utf8(output).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        let codes: Vec<&Value> = replies.iter().map(|r| &r["error"]["code"]).collect();
        assert_eq!(codes, [&json!(PARSE_ERROR), &json!(METHOD_NOT_FOUND), &json!(INVALID_PARAMS), &json!(INVALID_REQUEST), &Value::Null]);
        assert_eq!(replies[4]["id"], 3, "the server reads on after a message too long");
    }
}
