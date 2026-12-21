//! Quiz model, live game state machine and scoring. No UI and no I/O, so the
//! rules can be tested in isolation and replayed from a journal.

pub mod category;
pub mod game;
pub mod layout;
pub mod media;
pub mod media_player;
pub mod model;
pub mod pronunciation;
pub mod results;
pub mod settings;
pub mod sheet;
pub mod sound_board;
pub mod sounds;
pub mod stage;
pub mod style;
mod text;
pub mod text_limits;
pub mod theme;
pub mod view;
pub mod welcome;

pub use category::{category_named, fresh_category_name, Category, MAX_CATEGORY_NAME_CHARS};
pub use game::{
    team_names, Asked, Buzz, BuzzerId, BuzzerMode, Button, Clock, Command, Controls, Cue, Effect, Game, GameError, Light, Mark, NextStep, Phase, QuestionEnd, QuestionStep,
    Response, ShowPosition, Stamped, MAX_BUZZER_ID, MAX_NAME_CHARS, MAX_TEAMS, MAX_TEAM_FILE_KB, PRESS_GRACE_MS, REPLAYS_AS_PLAYED_FROM, RULES_VERSION,
};
pub use layout::{Frame, ItemContent, LayoutItem, SlidePart, MAX_LAYOUT_ITEMS, MIN_FRAME_SIDE, STAGE_HEIGHT, STAGE_WIDTH};
pub use media::{
    extension, is_portable_path, is_safe_reference, portable_name, portable_reference, Background, MediaIssue, MediaKind, Playback, Replay, SoundClip, SoundStart, Span,
    VideoClip, VideoEffect, MAX_GAIN_DB, MAX_INTRO_PAUSE_MS, MAX_REPLAY_DELAY_MS, MAX_VIDEO_SPEED, MEDIA_PREFIX, MIN_GAIN_DB, MIN_VIDEO_SPEED,
    NEW_VIDEO_INTRO_PAUSE_MS,
};
pub use media_player::{MediaPlayer, NowPlaying, PlayerCommand, MAX_DROPPED_MB, MAX_PLAYER_VOLUME};
pub use settings::{
    AllAnswered, AutoStep, QuizSettings, DEFAULT_AFTER_REVEAL_DELAY_S, DEFAULT_ALL_ANSWERED_DELAY_S, MAX_AFTER_REVEAL_DELAY_S, MAX_ALL_ANSWERED_DELAY_S,
    FIRST_MALE_VOICE, MAX_JOKERS, MAX_VOICE, QuizLanguage, ReadAloud, ReadPart, DEFAULT_VOICE_SPEED, MAX_VOICE_SPEED, MIN_VOICE_SPEED, VOICE_SPEED_STEP,
};
pub use model::{
    AnswerLimits, AnswerMode, CorrectAnswer, Plays, Problem, Question, Quiz, QuizJsonError, ReadQuiz, ShapeChange, Slide, SlideContent, SlideType, ValidationError,
    DEFAULT_POINTS, DEFAULT_TIME_LIMIT_S, FULL_SHARE, MAX_ANSWERS, MAX_EVERYONE_ANSWERS, MAX_POINTS, MAX_TIME_LIMIT_S,
    MIN_EVERYONE_ANSWERS, SCHEMA_VERSION,
};
pub use sheet::{defused, export_table, exported_media, import_tables, rows_without_correct, CellType, ImportIssue, ImportNote, ImportedRows, Notes, Place, SheetError, Table, TypedCell};
pub use pronunciation::Pronunciation;
pub use text::file_key;
pub use text_limits::TextField;
pub use stage::{Stage, LAST_SECONDS_MS};
pub use sound_board::{BoardChange, BoardError, Pad, PadClick, PadColor, PadSource, SoundBoard};
pub use sounds::{is_sound_id, QuizSounds, SoundChoice, SoundSlot, DEFAULT_EFFECTS_VOLUME, DEFAULT_MUSIC_VOLUME, MAX_SOUND_ID_LEN, MAX_SOUND_VOLUME};
pub use style::{
    Color, FontName, Gradient, GradientKind, SlideStyle, TextAlign, TextSize, TextStyle, TimerDesign, Transparency, MAX_FONT_NAME_CHARS, MAX_TEXT_SIZE,
    MAX_TRANSPARENCY, MIN_TEXT_SIZE, NORMAL_TEXT_PX, TEXT_LEVELS, TEXT_PX, stored_text_size,
};
pub use theme::{
    is_theme_id, resolve_themes, Corners, HeadingCase, Ignored, ResolvedThemes, ScreenKey, SkippedTheme, Theme, ThemeError, ThemeFile, ThemeManifest,
    ThemeSource, BUILTIN_PREFIX, CUSTOM_PREFIX, DEFAULT_THEME_ID, FONT_EXTENSIONS, MAX_LABEL_CHARS, MAX_THEME_JSON_BYTES, custom_theme_id, is_blank_label, same_theme_name,
};
pub use results::{AskedQuestion, PlayerResult, ShowResults};
pub use view::GameView;
pub use welcome::{Welcome, WelcomeFile};

#[cfg(test)]
mod ui_constants {
    /// The UI needs some of the core's constants. ts-rs exports types only,
    /// so this writes them next to the generated types.
    #[test]
    fn export_constants_for_the_ui() {
        let Ok(dir) = std::env::var("TS_RS_EXPORT_DIR") else { return };
        let constants = [
            ("MAX_ANSWERS", crate::MAX_ANSWERS.to_string()),
            ("MAX_EVERYONE_ANSWERS", crate::MAX_EVERYONE_ANSWERS.to_string()),
            ("MIN_EVERYONE_ANSWERS", crate::MIN_EVERYONE_ANSWERS.to_string()),
            ("ANSWER_LIMITS", answer_limits()),
            ("SLIDE_PLAYS", slide_plays()),
            ("DEFAULT_TIME_LIMIT_S", crate::DEFAULT_TIME_LIMIT_S.to_string()),
            ("DEFAULT_POINTS", crate::DEFAULT_POINTS.to_string()),
            ("MAX_POINTS", crate::MAX_POINTS.to_string()),
            ("MAX_TIME_LIMIT_S", crate::MAX_TIME_LIMIT_S.to_string()),
            ("FINAL_LAST_STEP", crate::game::FINAL_LAST_STEP.to_string()),
            ("MIN_GAIN_DB", crate::MIN_GAIN_DB.to_string()),
            ("MAX_GAIN_DB", crate::MAX_GAIN_DB.to_string()),
            ("MIN_VIDEO_SPEED", crate::MIN_VIDEO_SPEED.to_string()),
            ("MAX_VIDEO_SPEED", crate::MAX_VIDEO_SPEED.to_string()),
            ("MAX_INTRO_PAUSE_MS", crate::MAX_INTRO_PAUSE_MS.to_string()),
            ("NEW_VIDEO_INTRO_PAUSE_MS", crate::NEW_VIDEO_INTRO_PAUSE_MS.to_string()),
            ("MAX_REPLAY_DELAY_MS", crate::MAX_REPLAY_DELAY_MS.to_string()),
            ("DEFAULT_THEME_ID", serde_json::to_string(crate::DEFAULT_THEME_ID).unwrap()),
            ("BUILTIN_PREFIX", serde_json::to_string(crate::BUILTIN_PREFIX).unwrap()),
            ("MAX_BUZZER_ID", crate::MAX_BUZZER_ID.to_string()),
            ("MAX_TEAMS", crate::MAX_TEAMS.to_string()),
            ("MAX_TEAM_FILE_KB", crate::MAX_TEAM_FILE_KB.to_string()),
            ("MAX_NAME_CHARS", crate::MAX_NAME_CHARS.to_string()),
            ("MIN_BOARD_ROWS", crate::sound_board::MIN_ROWS.to_string()),
            ("MAX_BOARD_ROWS", crate::sound_board::MAX_ROWS.to_string()),
            ("MIN_BOARD_COLUMNS", crate::sound_board::MIN_COLUMNS.to_string()),
            ("MAX_BOARD_COLUMNS", crate::sound_board::MAX_COLUMNS.to_string()),
            ("MAX_PAD_LABEL_CHARS", crate::sound_board::MAX_PAD_LABEL_CHARS.to_string()),
            ("MAX_DROPPED_MB", crate::MAX_DROPPED_MB.to_string()),
            ("MAX_PLAYER_VOLUME", crate::MAX_PLAYER_VOLUME.to_string()),
            ("MIN_TEXT_SIZE", crate::MIN_TEXT_SIZE.to_string()),
            ("MAX_TEXT_SIZE", crate::MAX_TEXT_SIZE.to_string()),
            ("MAX_FONT_NAME_CHARS", crate::MAX_FONT_NAME_CHARS.to_string()),
            ("TEXT_PX", format!("{{ {} }} as const", crate::TEXT_PX.iter().map(|(name, px)| format!("{name}: {px}")).collect::<Vec<_>>().join(", "))),
            ("NORMAL_TEXT_PX", crate::NORMAL_TEXT_PX.to_string()),
            (
                "TEXT_LEVELS",
                format!(
                    "{{ {} }} as const",
                    crate::TEXT_LEVELS.iter().map(|(name, shown, bold)| format!("{name}: {{ shown: {shown}, bold: {bold} }}")).collect::<Vec<_>>().join(", ")
                ),
            ),
            ("MAX_TRANSPARENCY", crate::MAX_TRANSPARENCY.to_string()),
            ("MAX_CATEGORY_NAME_CHARS", crate::MAX_CATEGORY_NAME_CHARS.to_string()),
            ("FULL_SHARE", crate::FULL_SHARE.to_string()),
            ("TEXT_LIMITS", text_limits()),
            ("MAX_PRONUNCIATIONS", crate::text_limits::MAX_PRONUNCIATIONS.to_string()),
            ("DEFAULT_QUIZ_SETTINGS", format!("{} as const", serde_json::to_string(&crate::QuizSettings::default()).unwrap())),
            ("MAX_ALL_ANSWERED_DELAY_S", crate::MAX_ALL_ANSWERED_DELAY_S.to_string()),
            ("MAX_AFTER_REVEAL_DELAY_S", crate::MAX_AFTER_REVEAL_DELAY_S.to_string()),
            ("MAX_JOKERS", crate::MAX_JOKERS.to_string()),
            ("MAX_VOICE", crate::MAX_VOICE.to_string()),
            ("FIRST_MALE_VOICE", crate::FIRST_MALE_VOICE.to_string()),
            ("MIN_VOICE_SPEED", crate::MIN_VOICE_SPEED.to_string()),
            ("MAX_VOICE_SPEED", crate::MAX_VOICE_SPEED.to_string()),
            ("VOICE_SPEED_STEP", crate::VOICE_SPEED_STEP.to_string()),
            ("QUIZ_LANGUAGES", format!("{} as const", serde_json::to_string(&crate::QuizLanguage::ALL).unwrap())),
            ("LAST_SECONDS_MS", crate::LAST_SECONDS_MS.to_string()),
            ("DEFAULT_QUIZ_SOUNDS", format!("{} as const", serde_json::to_string(&crate::QuizSounds::default()).unwrap())),
            ("DEFAULT_WELCOME", format!("{} as const", serde_json::to_string(&crate::Welcome::default()).unwrap())),
            ("MAX_SOUND_VOLUME", crate::MAX_SOUND_VOLUME.to_string()),
            ("SOUND_SLOTS", format!("{} as const", serde_json::to_string(&crate::SoundSlot::ALL).unwrap())),
            ("EFFECT_SLOTS", sound_slots(false)),
            ("MUSIC_SLOTS", sound_slots(true)),
            ("SLOT_SOUND_IDS", slot_sound_ids()),
            ("SLOT_PLAYABLE_IDS", slot_playable_ids()),
            ("STAGES", format!("{} as const", serde_json::to_string(&crate::Stage::ALL).unwrap())),
            ("ANSWER_BUTTONS", format!("{} as const", serde_json::to_string(&crate::game::ANSWER_BUTTONS).unwrap())),
            ("SHEET_WORDS", format!("{} as const", crate::sheet::sheet_words())),
            ("STAGE_WIDTH", crate::STAGE_WIDTH.to_string()),
            ("STAGE_HEIGHT", crate::STAGE_HEIGHT.to_string()),
            ("MIN_FRAME_SIDE", crate::MIN_FRAME_SIDE.to_string()),
            ("MAX_LAYOUT_ITEMS", crate::MAX_LAYOUT_ITEMS.to_string()),
            ("SLIDE_PARTS", slide_parts()),
        ];
        let mut ts = String::from("// Generated by `cargo test` from crates/quiz-core. Do not edit this file manually.\n\n");
        for (name, value) in constants {
            ts.push_str(&format!("export const {name} = {value};\n"));
        }
        std::fs::write(std::path::Path::new(&dir).join("Constants.ts"), ts).unwrap();
    }

    /// The parts each slide type draws, each with its frame when a free
    /// layout leaves it out (`SlideType::parts`, `SlideType::default_frame`).
    fn slide_parts() -> String {
        let parts: std::collections::BTreeMap<_, Vec<_>> = crate::SlideType::ALL
            .iter()
            .map(|&kind| {
                let parts = kind.parts().iter().map(|&part| serde_json::json!({ "part": part, "frame": kind.default_frame(part) })).collect();
                (serde_json::to_value(kind).unwrap().as_str().unwrap().to_owned(), parts)
            })
            .collect();
        format!("{} as const", serde_json::to_string(&parts).unwrap())
    }

    /// The most characters each text of a quiz can have (`TextField::max_chars`).
    fn text_limits() -> String {
        let limits: std::collections::BTreeMap<_, _> = crate::TextField::ALL.into_iter().map(|field| (field, field.max_chars())).collect();
        format!("{} as const", serde_json::to_string(&limits).unwrap())
    }

    /// The moments of the show that play music, or those that play effects.
    fn sound_slots(music: bool) -> String {
        let slots: Vec<_> = crate::SoundSlot::ALL.into_iter().filter(|slot| slot.is_music() == music).collect();
        format!("{} as const", serde_json::to_string(&slots).unwrap())
    }

    /// The app's own sounds made for each moment (`SoundSlot::made_for`).
    fn slot_sound_ids() -> String {
        let ids: std::collections::BTreeMap<_, _> = crate::SoundSlot::ALL.into_iter().map(|slot| (slot, slot.made_for())).collect();
        format!("{} as const", serde_json::to_string(&ids).unwrap())
    }

    /// The app's own sounds each moment plays (`SoundSlot::playable`).
    fn slot_playable_ids() -> String {
        let ids: std::collections::BTreeMap<_, _> = crate::SoundSlot::ALL.into_iter().map(|slot| (slot, slot.playable())).collect();
        format!("{} as const", serde_json::to_string(&ids).unwrap())
    }

    /// What each slide type can play, by the type's name in the quiz file.
    fn slide_plays() -> String {
        let plays: serde_json::Map<String, serde_json::Value> = crate::SlideType::ALL
            .iter()
            .map(|kind| (serde_json::to_value(kind).unwrap().as_str().unwrap().to_owned(), serde_json::to_value(kind.plays()).unwrap()))
            .collect();
        serde_json::to_string(&plays).unwrap()
    }

    /// Each answer mode's limits, by the mode's name in the quiz file.
    fn answer_limits() -> String {
        let limits: serde_json::Map<String, serde_json::Value> = crate::AnswerMode::ALL
            .iter()
            .map(|mode| (serde_json::to_value(mode).unwrap().as_str().unwrap().to_owned(), serde_json::to_value(mode.answer_limits()).unwrap()))
            .collect();
        serde_json::to_string(&limits).unwrap()
    }
}
