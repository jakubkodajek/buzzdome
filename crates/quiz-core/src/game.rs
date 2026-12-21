//! The live show: a deterministic state machine driven by timestamped commands.
//!
//! Every accepted command is journaled by the app, so replaying the journal on
//! the same quiz rebuilds the exact state after a crash. Time never comes from a
//! clock inside this module: each command carries its own `at_ms`.

use crate::model::{AnswerMode, Question, Quiz, ShapeChange, Slide, SlideContent};
use crate::settings::{AutoStep, ReadAloud, ReadPart};
use crate::text::{composed, name_key};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub type BuzzerId = u16;

/// The largest buzzer number a command holds: the Director's buzzer fields
/// take no more (`MAX_BUZZER_ID` in Constants.ts).
pub const MAX_BUZZER_ID: BuzzerId = BuzzerId::MAX;

/// The version of the rules a journal is replayed with. Bump it whenever
/// the same commands give another show: a show begun under another
/// version replays and runs to its end with that version's rules
/// (`Game::rules_version`, `Game::replay`), as far as they are kept
/// (`REPLAYS_AS_PLAYED_FROM`), and the Director says its scores may differ
/// where they are not. A command that was refused
/// before and is taken now needs no bump, as a refused command is never
/// journaled.
///
/// 1: refused presses that were journaled count, and renaming a player
/// takes the name from another buzzer. 2: a question in play restarts
/// with `RestartQuestion`, which takes its score changes back, and refuses
/// `GoTo` and `GoToFinal`. 3: only the time of right answers breaks
/// ties, switching a player on or off in a running question closes it when
/// nobody is left to answer, and names are the same however their accents
/// are encoded. 4: a closed question no longer restarts, as the projector
/// shows its results. 5: a fastest-finger question takes buzzes from the
/// answer buttons where every answer has one, else from the big button
/// (`Button::buzzes_in`), and a player switched on while one is under way
/// joins at the next question. 6: a question that ended earlier in the
/// show comes back with its answer shown when the show goes to it again
/// (`Game::closed_questions`), so it is never asked and scored twice.
/// 7: a question's clock starts as Next or a jump shows the question
/// (`Game::starts_as_shown`), unless the quiz's settings keep the step of
/// Next that started it (`QuizSettings::start_on_next`).
/// 8: a fastest-finger question queues every buzz (`Game::queues_buzzes`):
/// players who buzz while another answers wait their turn in buzz order,
/// a buzz judged wrong passes the question to the next one with the clock
/// still stopped, and the clock goes on only once nobody waits.
/// 9: the welcome screen holds the buzzers back (`Game::welcome_holds_buzzers`):
/// a press there registers nobody and does nothing, so players handed
/// their buzzers early cannot join before the quizmaster opens the
/// registration. `StartOver` is refused before the slides and `GoToFinal`
/// in the final ranking, where they only skipped the welcome screen or
/// entered the final again (`Controls::start_over`, `Controls::go_to_final`).
/// An edited quiz whose slides moved is refused (`Command::TakeQuiz`).
/// The quizmaster's pause stands after a buzz judged wrong or a judged
/// player switched off (`Game::runs_after_buzz`), and a paused question
/// that closes for having nobody left to answer holds its step
/// (`QuizSettings::all_answered`) for the quizmaster's Next, as does a
/// leaderboard on the projector when a step would start (`Game::holds_new_step`). A quiz taken
/// with fewer jokers takes back jokers played on questions not ended
/// (`Command::TakeQuiz`). A pause in the grace after time up leaves the
/// clock to close the question (`PRESS_GRACE_MS`).
/// 10: Next ends a question in the grace after time up as End question and
/// time up do: with its clock left to run out and nobody left to answer,
/// as everyone having answered, for the step the quiz's settings then take
/// (`Game::end_running`). A joker can be played on an interim final ranking
/// shown in full for the question after it (`Game::joker_slide`). A player
/// added with a name another player has takes it from them, as renaming
/// does (`Command::AddPlayer`).
pub const RULES_VERSION: u32 = 10;

/// The oldest `RULES_VERSION` whose shows replay today as they were played:
/// every later change applies only to shows begun under it
/// (`Game::rules_version`). A change that cannot be kept to newer shows
/// raises this to its version.
pub const REPLAYS_AS_PLAYED_FROM: u32 = 3;

/// Steps of the final score reveal: drum roll, 3rd, 2nd, 1st, full ranking.
pub const FINAL_LAST_STEP: u8 = 4;
/// The step of the final ranking from which the winner is on screen.
pub(crate) const WINNER_STEP: u8 = FINAL_LAST_STEP - 1;

/// How long after time up a question stays open, so that presses made in
/// time but still on their way from the receiver are counted. A press counts
/// by when it was received (its `at_ms`), not by when it is applied.
pub const PRESS_GRACE_MS: u64 = 250;

/// The most team names a show can have prepared.
pub const MAX_TEAMS: usize = 200;

/// The largest file of team names read: `MAX_TEAMS` names fit in a few
/// kilobytes, so a bigger file is the wrong one.
pub const MAX_TEAM_FILE_KB: u64 = 1024;

/// Player and team names are cut to this many characters, so they fit the
/// projector's lists.
pub const MAX_NAME_CHARS: usize = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Button {
    A,
    B,
    C,
    D,
    /// The big fastest-finger button.
    Big,
}

/// A buzzer's answer buttons, in the order of the answers they give.
pub const ANSWER_BUTTONS: [Button; 4] = [Button::A, Button::B, Button::C, Button::D];

impl Button {
    /// Which answer the button gives, from 0; none for the big button.
    pub fn answer_index(self) -> Option<usize> {
        ANSWER_BUTTONS.iter().position(|&b| b == self)
    }

    /// Whether this button buzzes in on the fastest-finger `question`.
    /// Where every answer has its button (A to D) those buttons do, so the
    /// first press is also the player's answer; with no answers, or with E
    /// and F, which are read out, the big button does.
    pub fn buzzes_in(self, question: &Question) -> bool {
        let by_button = (1..=ANSWER_BUTTONS.len()).contains(&question.answers.len());
        match self.answer_index() {
            Some(i) => by_button && i < question.answers.len(),
            None => !by_button,
        }
    }
}

/// What the buzzer lights should show. Drivers map these to their hardware.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Light {
    Off,
    Ready,
    /// Out of the question: the question's one buzz used by another
    /// player, the player plays from the next question or is switched off;
    /// while another player's buzz is judged too, where buzzes do not queue
    /// (`Game::queues_buzzes`).
    Locked,
    /// Answered an everyone-answers question, waiting for its reveal.
    Answered,
    /// Buzzed in a fastest-finger question and waiting its turn
    /// (`Game::queues_buzzes`).
    Waiting,
    /// The buzz being judged: the player answering.
    First,
    Correct,
    /// Judged wrong: after the reveal, or a fastest-finger buzz for the rest
    /// of its question.
    Wrong,
}

impl Light {
    pub const ALL: [Light; 8] =
        [Light::Off, Light::Ready, Light::Locked, Light::Answered, Light::Waiting, Light::First, Light::Correct, Light::Wrong];
}

/// Stops compiling when a light is added: add it to `Light::ALL` too, then here.
const _: fn(Light) = |light| match light {
    Light::Off | Light::Ready | Light::Locked | Light::Answered | Light::Waiting | Light::First | Light::Correct | Light::Wrong => {}
};

/// What the buzzers take in the current step, as a whole: for receivers
/// that take presses only while told to, and to order fastest-finger
/// presses by the buzzers' own timers. It follows from the same state as
/// the lights (`Game::buzzer_mode`), so the two never disagree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuzzerMode {
    /// Presses play no part: between questions, before a question starts,
    /// once it closed, and on a welcome screen that holds the buzzers back.
    Off,
    /// The lobby: a press registers its buzzer.
    Register,
    /// An everyone-answers question runs: each player answers A to D.
    Answers,
    /// A fastest-finger question runs: the first buzz of a player who has
    /// not answered yet wins (`Button::buzzes_in`).
    FastestFinger,
    /// A buzz is being judged. From rules version 8 the others can still
    /// buzz in, to wait their turn (`Game::queues_buzzes`).
    Buzzed,
    /// The question's results show: right or wrong.
    Results,
}

impl BuzzerMode {
    /// Whether presses can buzz in a fastest-finger round: while it runs
    /// and while a buzz is judged. They count only from buzzers that showed
    /// ready, in their timers' order (`docs/design.md` 2.6).
    pub fn takes_buzzes(self) -> bool {
        matches!(self, BuzzerMode::FastestFinger | BuzzerMode::Buzzed)
    }
}

/// A moment of the show that plays a sound, flashes the stage lights and
/// is sent to outside programs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Cue {
    ClockStart,
    Buzz,
    Correct,
    Wrong,
    TimeUp,
    Reveal,
    /// The leaderboard opens.
    Leaderboard,
    /// The final ranking shows a place before the winner's, one a player holds.
    Place,
    /// The final ranking shows the winner.
    Winner,
}

impl Cue {
    /// In the order outside programs number them (`lights::signals`), so a
    /// new cue goes last.
    pub const ALL: [Cue; 9] = [Cue::ClockStart, Cue::Buzz, Cue::Correct, Cue::Wrong, Cue::TimeUp, Cue::Reveal, Cue::Leaderboard, Cue::Place, Cue::Winner];
}

/// Side effects for the app to carry out after a command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Effect {
    Lights { lights: Vec<(BuzzerId, Light)> },
    Sound { cue: Cue },
    /// The lights set before this reach the buzzers before those set after
    /// it, as a change of their own (`Effect::light_frames`).
    LightBreak,
}

impl Effect {
    /// Every light `effects` set, a buzzer's later light winning: to light
    /// the buzzers once for one change. Lit effect by effect, a buzzer
    /// judged wrong would show the round's light in between.
    pub fn lights(effects: &[Effect]) -> Vec<(BuzzerId, Light)> {
        let mut lights = BTreeMap::new();
        for effect in effects {
            if let Effect::Lights { lights: set } = effect {
                lights.extend(set.iter().copied());
            }
        }
        lights.into_iter().collect()
    }

    /// The lights `effects` set, in the changes the buzzers are to see one
    /// after the other: one change (`lights`) for the effects between two
    /// `LightBreak`s, none for those that set no light.
    pub fn light_frames(effects: &[Effect]) -> Vec<Vec<(BuzzerId, Light)>> {
        effects.split(|effect| *effect == Effect::LightBreak).map(Effect::lights).filter(|frame| !frame.is_empty()).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Command {
    /// A buzzer button was pressed. Drivers deliver presses in hardware order.
    #[serde(rename_all = "camelCase")]
    Press { buzzer: BuzzerId, button: Button },
    /// Advance the show one step (Space).
    Next,
    /// Jump to a slide; a question there starts from the beginning, or,
    /// from rules version 6, comes back with its answer shown when it
    /// ended earlier in the show (`Game::closed_questions`). Refused while
    /// a question is in play (`Controls::go_to`).
    #[serde(rename_all = "camelCase")]
    GoTo { slide: usize },
    /// Skip the remaining slides and show the final scores; refused as `GoTo` is.
    GoToFinal,
    /// Begin the show again in the lobby, as after a rehearsal, with the
    /// same players, their names and the team names: the scores reset
    /// (`ResetScores`), every joker played comes back and every question
    /// is asked again. Refused as `GoTo` is.
    StartOver,
    /// Pause the question clock, or hold the step the quiz's settings take
    /// by themselves once everyone answered (`Game::pending_step`).
    PauseClock,
    ResumeClock,
    /// End the running question now (time up, or the quizmaster ends it).
    CloseQuestion,
    /// Start the question in play again, as after a crash
    /// (`Game::recovery_command`): its score changes are taken back, and it
    /// waits for `Next` to start its clock. Refused once it closed.
    RestartQuestion,
    /// The Director finished reading out the question on `slide`, or has
    /// nothing to read: a question shown waiting for it
    /// (`Controls::reading_done`) starts its clock. Ignored otherwise, as
    /// when Next started it first or the show left the slide.
    #[serde(rename_all = "camelCase")]
    ReadingDone { slide: usize },
    /// What the Director reads out from now on in this show, in place of
    /// what the quiz's settings say (`QuizSettings::read_aloud`): the
    /// quizmaster's quick switch. A later show starts as the quiz says
    /// again, while a quiz taken during the show (`TakeQuiz`) keeps the
    /// switch. Switched off while a question waits for its reading
    /// (`Controls::reading_done`), its clock starts.
    #[serde(rename_all = "camelCase")]
    SetReadAloud { read_aloud: ReadAloud },
    /// Whether the Director reads `part` out from now on in this show, in
    /// place of what the quiz's settings say
    /// (`QuizSettings::read_correct_answer`, `read_info_slides`): the
    /// quizmaster's quick switches, kept as `SetReadAloud` keeps its.
    #[serde(rename_all = "camelCase")]
    SetReading { part: ReadPart, on: bool },
    JudgeRight,
    JudgeWrong,
    /// Registers a buzzer's player; from rules version 10, as with
    /// `RenamePlayer`, a player who had that name loses it.
    #[serde(rename_all = "camelCase")]
    AddPlayer { buzzer: BuzzerId, name: String },
    /// Names a buzzer's player; as with `PairTeam`, a player who had that
    /// name loses it, so a name is never on two buzzers.
    #[serde(rename_all = "camelCase")]
    RenamePlayer { buzzer: BuzzerId, name: String },
    /// Replaces the team names prepared for the show, in order. Empty names
    /// and repeats (`same_name`) are left out.
    SetTeams { names: Vec<String> },
    /// Gives a buzzer a team name; a player who had that name loses it.
    #[serde(rename_all = "camelCase")]
    PairTeam { buzzer: BuzzerId, name: String },
    #[serde(rename_all = "camelCase")]
    SetPlayerEnabled { buzzer: BuzzerId, enabled: bool },
    #[serde(rename_all = "camelCase")]
    AdjustScore { buzzer: BuzzerId, delta: i32 },
    /// Every player's score and answering time go back to zero, as after a
    /// trial round or for a round scored on its own; the show stays where
    /// it is, with the jokers played and the questions that ended. Refused
    /// as `GoTo` is.
    ResetScores,
    /// The player plays their joker (`on`), or takes it back, on the
    /// question it goes on now (`Game::joker_slide`): the current one, or
    /// between questions the next (`QuizSettings::jokers`,
    /// `Game::can_set_joker`).
    #[serde(rename_all = "camelCase")]
    SetJoker { buzzer: BuzzerId, on: bool },
    #[serde(rename_all = "camelCase")]
    ShowLeaderboard { visible: bool },
    /// Start the current slide's video from the start of its part, or start
    /// it again. A video that does not start by itself waits for this.
    PlayVideo,
    /// The show goes on with `quiz`, its quiz as edited and saved since the
    /// show began, in place of its copy: as it resumes, when the
    /// quizmaster chooses so. The journal keeps the whole quiz, read as a
    /// quiz file is (`Quiz::read_value`), so the show replays without the
    /// file. What the show has done stands (scores, questions that ended,
    /// jokers), and so does the question on screen once it has results
    /// (`Game::scored_slide`), which keeps its slide as played. Refused
    /// while a question is in play, whose clock and answers go by the quiz
    /// it began with, and for a quiz of another shape
    /// (`Quiz::shape_change`): from rules version 9 also one whose slides
    /// moved, were removed or added keeping each place's shape (compared by
    /// `Slide::id`); a show begun before compared each place's shape alone,
    /// and replays so, while the app checks every show by id before it
    /// journals the quiz (`take_edited`). Only the app gives it, never a window
    /// (`may_give`). A quiz taken while a question waits for its reading
    /// leaves it waiting, even if the show then reads nothing (the taken
    /// quiz reads less and the quizmaster did not switch reading); the
    /// Director's `ReadingDone` or Next starts it. From rules version 9 a
    /// quiz that gives fewer jokers takes back those played on questions
    /// that have not ended beyond its count, all of them in a quiz without
    /// jokers (`Game::trim_jokers`); before, they stayed and doubled.
    TakeQuiz {
        #[serde(deserialize_with = "journaled_quiz")]
        quiz: Box<Quiz>,
    },
}

/// Reads the quiz of a journaled `Command::TakeQuiz` as a quiz file is
/// read, migrated from an older schema version.
fn journaled_quiz<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Box<Quiz>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Quiz::read_value(value).map(|read| Box::new(read.quiz)).map_err(serde::de::Error::custom)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stamped {
    /// When the command was given or the press received, in milliseconds
    /// since the Unix epoch on the app's show clock (`buzzers::clock`): it
    /// reads the wall clock once and counts on from a monotonic clock, so
    /// within a run that clock never goes back, whatever the system clock
    /// does. Commands still may, by up to the receiver's timer window:
    /// fastest-finger presses held for it go on in the order of the
    /// buzzers' timers, each stamped with its own arrival
    /// (`buzzers::timer_order`). Across a restart it may: a resumed show restarts a question that was
    /// in play (`Game::recovery_command`), so no clock spans two runs.
    pub at_ms: u64,
    pub command: Command,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GameError {
    #[error("this command does not apply in the current step")]
    NotNow,
    #[error("unknown buzzer {0}")]
    UnknownBuzzer(BuzzerId),
    #[error("no slide {0}")]
    NoSuchSlide(usize),
    #[error("buzzer {0} already exists")]
    DuplicateBuzzer(BuzzerId),
    #[error("more than {MAX_TEAMS} team names")]
    TooManyTeams,
    /// `Command::TakeQuiz` with a quiz of another shape.
    #[error("the edited quiz has other slides: {0:?}")]
    OtherShape(ShapeChange),
}

/// Which step-dependent quizmaster commands the current step takes
/// (see `Game::controls`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Controls {
    pub next: bool,
    /// `Next` from the quizmaster's remote: as `next`, but not while a
    /// question runs. On the remote one key starts a question and goes on
    /// after it, so a second press by mistake would end the question as it
    /// starts; End question or the Director ends it, and once it closed
    /// Next goes on again.
    pub remote_next: bool,
    /// `JudgeRight` and `JudgeWrong`.
    pub judge: bool,
    /// `PauseClock`: also while the show waits to take a step by itself.
    pub pause_clock: bool,
    pub resume_clock: bool,
    pub close_question: bool,
    pub play_video: bool,
    /// `GoTo` and `ResetScores`: not while a question is in play, whose
    /// score changes would go with it.
    pub go_to: bool,
    /// `GoToFinal`: as `go_to`, and from rules version 9 not in the final
    /// ranking it goes to, which it would only enter again from its start
    /// (an interim final-ranking slide still goes on to it).
    pub go_to_final: bool,
    /// `StartOver`: as `go_to`, and from rules version 9 not on the welcome
    /// screen or in the lobby, before the slides began.
    pub start_over: bool,
    /// `RestartQuestion`: while a question is in play, the way to leave it
    /// without scoring it and ask it again. Not once it closed, as its
    /// results are on screen; a show begun before rules version 4 also
    /// restarts it closed, until its answer is shown.
    pub restart_question: bool,
    /// `SetJoker`: in a quiz with jokers, before the current question ends,
    /// or between questions for the next (`Game::joker_slide`); for each
    /// player as `Game::can_set_joker` says.
    pub set_joker: bool,
    /// `ReadingDone`: the question on screen was shown waiting for its
    /// reading to end (`QuizSettings::clock_after_reading`); Next starts
    /// it as well.
    pub reading_done: bool,
    /// What `Next` does now, for the button that gives it; None when
    /// `next` is false.
    pub next_step: Option<NextStep>,
}

/// What `Next` does in the current step (`Controls::next_step`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum NextStep {
    /// From the welcome screen to the players' registration.
    Registration,
    /// Starts the question's clock (also once it was read out).
    StartQuestion,
    /// Ends the running question at once.
    EndQuestion,
    /// Shows the closed question's answer.
    ShowAnswer,
    /// From the registration (the lobby) to the first slide.
    StartQuiz,
    /// From the last slide to the final ranking after it.
    FinalRanking,
    /// The final ranking's next step: it reveals `place` (3, 2, then the
    /// winner, 1), or the whole ranking (none). A place that nobody holds,
    /// after shared places, reveals nobody, though the step is still taken.
    FinalStep { place: Option<u8> },
    /// Goes on to the next slide.
    NextSlide,
}

/// A countdown that can pause. `limit_ms == None` means untimed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Clock {
    pub limit_ms: Option<u64>,
    pub elapsed_before_ms: u64,
    pub running_since_ms: Option<u64>,
    /// Presses received from this time on count: when the question started,
    /// or when it went on after a player's buzz. The quizmaster's pause does
    /// not move it.
    pub presses_from_ms: u64,
    /// The quizmaster paused the clock (`Command::PauseClock`) and has not
    /// resumed it, apart from the pause a buzz makes: from rules version 9
    /// a clock stopped by a buzz goes on after it only if it ran before
    /// (`Game::runs_after_buzz`). The show's own: the windows go by
    /// `Game::controls`, so it is left out of what they get.
    #[serde(skip)]
    #[ts(skip)]
    pub quizmaster_paused: bool,
}

impl Clock {
    fn start(limit_ms: Option<u64>, now: u64) -> Clock {
        Clock { limit_ms, elapsed_before_ms: 0, running_since_ms: Some(now), presses_from_ms: now, quizmaster_paused: false }
    }

    pub fn elapsed_ms(&self, now: u64) -> u64 {
        let running = self.running_since_ms.map_or(0, |since| now.saturating_sub(since));
        let elapsed = self.elapsed_before_ms + running;
        self.limit_ms.map_or(elapsed, |limit| elapsed.min(limit))
    }

    pub fn remaining_ms(&self, now: u64) -> Option<u64> {
        self.limit_ms.map(|limit| limit - self.elapsed_ms(now))
    }

    pub fn is_running(&self) -> bool {
        self.running_since_ms.is_some()
    }

    fn pause(&mut self, now: u64) {
        if self.running_since_ms.is_some() {
            self.elapsed_before_ms = self.elapsed_ms(now);
            self.running_since_ms = None;
        }
    }

    fn resume(&mut self, now: u64) {
        if self.running_since_ms.is_none() {
            self.running_since_ms = Some(now);
        }
    }

    fn expired(&self, now: u64) -> bool {
        self.remaining_ms(now) == Some(0)
    }

    /// The question goes on after a player's buzz was judged wrong where
    /// buzzes do not queue (`Game::queues_buzzes`), its clock running if
    /// `runs` (`Game::runs_after_buzz`); presses received while that player
    /// answered do not count.
    fn go_on_after_buzz(&mut self, now: u64, runs: bool) {
        if runs {
            self.resume(now);
        }
        self.presses_from_ms = now;
    }

    /// A press received at `now` was made while this clock ran or stood
    /// paused, and before time up. Presses can be applied a moment after they
    /// were received, so this goes by `now` alone: one received while the
    /// quizmaster paused counts even when applied after the resume, and one
    /// received before the question started does not, nor, where buzzes do
    /// not queue, one received while another team's buzz held the clock
    /// (`go_on_after_buzz`).
    fn takes_press_at(&self, now: u64) -> bool {
        !self.expired(now) && now >= self.presses_from_ms
    }
}

/// What a press does in the running question (`Game::press_play`).
enum PressPlay {
    /// An answer in an everyone-answers question, given `elapsed_ms` into it.
    Answer { elapsed_ms: u64 },
    /// The buzz in a fastest-finger question; `clock` is the question's.
    Buzz { clock: Clock },
    /// A buzz while another player's is judged: it waits its turn
    /// (`Game::queues_buzzes`).
    Queue,
}

/// A buzz in the current fastest-finger question: whose, and the button,
/// which is the player's answer on a question whose answers each have one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Buzz {
    pub buzzer: BuzzerId,
    pub button: Button,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(tag = "step", rename_all = "camelCase")]
pub enum QuestionStep {
    /// Question on screen, clock not started.
    Ready,
    Running { clock: Clock },
    /// Fastest finger: a player buzzed with `button`, which is their answer
    /// on a question whose answers each have a button, and is judged; the
    /// clock is paused until judged, and stays paused while buzzes wait
    /// their turn (`Game::queues_buzzes`).
    #[serde(rename_all = "camelCase")]
    Buzzed { buzzer: BuzzerId, button: Button, clock: Clock },
    /// Answers are in; points are applied.
    Closed,
    /// The correct answer is on screen. In fastest finger, `winner` is the
    /// buzzer judged right, if any.
    Revealed { winner: Option<BuzzerId> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(tag = "phase", rename_all = "camelCase")]
pub enum Phase {
    /// The quiz's welcome screen, which the show opens on when the quiz has
    /// one switched on (`Quiz::welcome`); Next goes on to the lobby. From
    /// rules version 9 it holds the buzzers back
    /// (`Game::welcome_holds_buzzers`); before, a press there registered as
    /// in the lobby.
    Welcome,
    /// Before the first slide: buzzers register by pressing any button.
    Lobby,
    Billboard,
    Explanation,
    EndOfRound,
    Question(QuestionStep),
    Final { step: u8 },
}

/// Where a show stands (`Game::position`), as the Director names it when
/// it offers to resume the show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(tag = "at", rename_all = "camelCase")]
pub enum ShowPosition {
    /// The welcome screen or the lobby, before the first slide.
    BeforeSlides,
    /// A question: the `number`th (from 1) of the quiz's `count` questions.
    Question { number: usize, count: usize },
    /// Another slide: the `number`th (from 1) of the quiz's `count` slides.
    Slide { number: usize, count: usize },
    /// The final ranking after the last slide of a quiz without a final slide.
    FinalRanking,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Player {
    pub buzzer: BuzzerId,
    /// Empty until the quizmaster names the player; the UI shows the buzzer number.
    pub name: String,
    pub score: i32,
    pub enabled: bool,
    /// How long the player took for their right answers, together; breaks
    /// ties in the ranking (`Game::ranking`).
    pub total_answer_ms: u64,
    /// What the quizmaster added to the score by hand (`Command::AdjustScore`):
    /// the score is this and what the questions asked gave (`Game::asked`).
    pub adjusted: i32,
}

impl Player {
    /// Scores never wrap around, whatever the quizmaster adds.
    fn add_score(&mut self, delta: i32) {
        self.score = self.score.saturating_add(delta);
    }

    /// What places the player, best first: the higher score, then the less
    /// answering time.
    fn standing(&self) -> (Reverse<i32>, u64) {
        (Reverse(self.score), self.total_answer_ms)
    }
}

/// A name as typed, without surrounding spaces, composed (`text::composed`)
/// and at most `MAX_NAME_CHARS` long.
fn clean_name(name: &str) -> String {
    composed(name.trim()).chars().take(MAX_NAME_CHARS).collect::<String>().trim_end().to_string()
}

/// The team names to prepare from `names` as given: trimmed and cut to
/// `MAX_NAME_CHARS`, without blanks or repeats (`same_name`), in their order.
/// More than `MAX_TEAMS` is refused as soon as it is seen, so a wrong file of
/// thousands of lines costs no more than reading `MAX_TEAMS` of them.
pub fn team_names<'a>(names: impl IntoIterator<Item = &'a str>) -> Result<Vec<String>, GameError> {
    let mut seen = HashSet::new();
    let mut teams = Vec::new();
    for name in names.into_iter().map(clean_name) {
        if name.is_empty() || !seen.insert(name_key(&name)) {
            continue;
        }
        if teams.len() == MAX_TEAMS {
            return Err(GameError::TooManyTeams);
        }
        teams.push(name);
    }
    Ok(teams)
}

/// Two names are the same team when they differ only in case or in how
/// their accents are encoded (`text::name_key`); an empty name is nobody's.
pub fn same_name(a: &str, b: &str) -> bool {
    !a.is_empty() && name_key(a) == name_key(b)
}

/// Two phases of a slide are the same step as the quizmaster sees it: a
/// clock paused or resumed is, another buzzer buzzed in or another place of
/// the ranking shown is not.
fn same_step(a: &Phase, b: &Phase) -> bool {
    match (a, b) {
        (Phase::Question(QuestionStep::Buzzed { buzzer: x, .. }), Phase::Question(QuestionStep::Buzzed { buzzer: y, .. })) => x == y,
        (Phase::Question(x), Phase::Question(y)) => std::mem::discriminant(x) == std::mem::discriminant(y),
        _ => a == b,
    }
}

/// A player's answer, or their buzz in a fastest-finger question: the
/// button, and when it was pressed on the question's clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Response {
    pub button: Button,
    pub elapsed_ms: u64,
}

impl Response {
    /// Whether the answer is one of `question`'s right ones.
    pub fn is_right(&self, question: &Question) -> bool {
        self.button.answer_index().is_some_and(|i| question.is_correct(i))
    }
}

/// What a question gave a player: what they answered or buzzed with, if
/// anything (a penalty for no answer gives none), whether it was right, and
/// the points, a joker's doubling included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Mark {
    pub answer: Option<Response>,
    /// One of the question's right answers, or a buzz judged right.
    pub right: bool,
    pub points: i32,
    /// The player played their joker on the question (`QuizSettings::jokers`).
    pub joker: bool,
}

impl Mark {
    /// The answering time the question added to the player's: a right
    /// answer's time (`Player::total_answer_ms`).
    pub fn answer_ms(&self) -> u64 {
        match self.answer {
            Some(answer) if self.right => answer.elapsed_ms,
            _ => 0,
        }
    }
}

/// A question as the show asked it: its slide, and what it gave the
/// players it scored, by buzzer (`Game::asked`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub slide: usize,
    pub marks: BTreeMap<BuzzerId, Mark>,
}

/// How the current question's clock stood as the question ended
/// (`Game::question_end`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuestionEnd {
    /// Its time ran out.
    pub timed_out: bool,
    /// What a right answer scored as the clock stopped, before a joker
    /// doubles it: a fastest finger judged right scores what it stood at
    /// when they buzzed.
    pub points: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Game {
    quiz: Quiz,
    slide: usize,
    phase: Phase,
    players: BTreeMap<BuzzerId, Player>,
    /// Everyone-answers: the first answer of each player in the current question.
    responses: BTreeMap<BuzzerId, Response>,
    /// Everyone-answers: the players the closed question counts, those
    /// switched on when it closed. Its scores, results, answer counts and
    /// lights go by them alone, whoever is switched on or off later.
    counted: BTreeSet<BuzzerId>,
    /// Fastest finger: players who answered wrong in the current question.
    locked_out: BTreeSet<BuzzerId>,
    /// Fastest finger: every buzz of the current question, in the order
    /// the show took them (`Game::buzzes`).
    buzzes: Vec<Buzz>,
    /// Fastest finger: players switched on or registered while the current
    /// question was under way (rules version 5). The others' buzzer timers
    /// count from when they lit ready, by which a buzz is ordered (BZ-5):
    /// theirs would count from later, so they play from the next question.
    joins_next: BTreeSet<BuzzerId>,
    /// The questions asked in the show that the show left, in order, with
    /// what each gave the players (`Game::asked`).
    asked: Vec<Asked>,
    /// The current question as asked, once it gave anything or ended: what
    /// `RestartQuestion` takes back, and the show's last asked question
    /// once it moves on.
    asking: Option<Asked>,
    /// The slides whose question ended in this show (`end_question`). Going to one again
    /// shows its answer (rules version 6): its scores stand, and asking it
    /// again would score it twice.
    closed_questions: BTreeSet<usize>,
    /// How the current question's clock stood as it ended, once it has
    /// (`question_end`).
    question_end: Option<QuestionEnd>,
    /// The questions players play their joker on, as (slide, buzzer): the
    /// ones that ended, and the current or next one (`joker_slide`,
    /// `QuizSettings::jokers`).
    jokers: BTreeSet<(usize, BuzzerId)>,
    /// When the step the quiz's settings take by itself (`pending_step`)
    /// began to count down: when the current question closed for having
    /// nobody left to answer, or when its answer was shown. None once the
    /// quizmaster holds it.
    auto_step_from: Option<u64>,
    /// The step the quiz's settings take by itself (`auto_step_wait`) waits
    /// for the quizmaster's Next because it was held: at its start (their
    /// pause, the leaderboard) or while it counted down (`hold_pending_step`).
    /// False when no step was due, as after a question closed by time or by
    /// the quizmaster. Only the windows read it (`step_held`).
    step_held: bool,
    leaderboard_visible: bool,
    /// Team names prepared for the show; a team is paired with the buzzer
    /// whose player has its name (`view::TeamView`).
    teams: Vec<String>,
    /// How many times the quizmaster started the current slide's video
    /// (`Command::PlayVideo`); the projector starts it whenever this grows.
    video_plays: u32,
    /// How many times a question was asked from its start in this show:
    /// shown ready, or restarted (`Command::RestartQuestion`). The windows
    /// start a question's sound and reading afresh whenever this grows.
    askings: u32,
    /// The question on screen was shown waiting for the Director to read it
    /// out before its clock starts (`Command::ReadingDone`). A quiz taken
    /// meanwhile (`Command::TakeQuiz`) leaves it set even if the show then
    /// reads nothing; `ReadingDone` or Next ends the wait.
    awaiting_reading: bool,
    /// What the quizmaster switched reading out to in this show
    /// (`Command::SetReadAloud`); None while it reads as the quiz says.
    read_aloud: Option<ReadAloud>,
    /// What the quizmaster switched reading the right answer out to in
    /// this show (`Command::SetReading`); None while it reads as the quiz says.
    read_correct_answer: Option<bool>,
    /// The same for section and explanation slides.
    read_info_slides: Option<bool>,
    /// How many steps the show has taken (`same_step`). A window sends the
    /// one it shows with a command meant for it, which is dropped once the
    /// show has taken another: one step per press, also when the show took
    /// one by itself or another window did just before.
    step_no: u32,
    /// The `RULES_VERSION` the show runs under: today's for a new show, its
    /// journal's for a replayed one (`replay`). A show resumed after an
    /// update goes on under the rules it began with, so its whole journal,
    /// from before the update and after, replays into the same show.
    rules_version: u32,
}

impl Game {
    pub fn new(quiz: Quiz) -> Game {
        let phase = if quiz.welcome.on { Phase::Welcome } else { Phase::Lobby };
        Game {
            quiz,
            slide: 0,
            phase,
            players: BTreeMap::new(),
            responses: BTreeMap::new(),
            counted: BTreeSet::new(),
            locked_out: BTreeSet::new(),
            buzzes: Vec::new(),
            joins_next: BTreeSet::new(),
            asked: Vec::new(),
            asking: None,
            closed_questions: BTreeSet::new(),
            question_end: None,
            jokers: BTreeSet::new(),
            auto_step_from: None,
            step_held: false,
            leaderboard_visible: false,
            teams: Vec::new(),
            video_plays: 0,
            askings: 0,
            awaiting_reading: false,
            read_aloud: None,
            read_correct_answer: None,
            read_info_slides: None,
            step_no: 0,
            rules_version: RULES_VERSION,
        }
    }

    /// Rebuilds a game from a journal begun under `rules_version`, and keeps
    /// running it under that version. Commands that fail are skipped,
    /// exactly as they were rejected when first applied.
    pub fn replay<'a>(quiz: Quiz, journal: impl IntoIterator<Item = &'a Stamped>, rules_version: u32) -> Game {
        let mut game = Game { rules_version, ..Game::new(quiz) };
        for stamped in journal {
            let _ = game.apply(stamped);
        }
        game
    }

    /// The `RULES_VERSION` the show runs under (`replay`).
    pub fn rules_version(&self) -> u32 {
        self.rules_version
    }

    /// After a crash the clock of a running question is meaningless, so the
    /// question starts again (it cannot go on from a clock that was lost). A step the show
    /// was to take by itself is held, so it waits for the quizmaster, who
    /// first sees where the show stands (`pending_step`). Returns the
    /// command to apply and journal, if one is needed.
    pub fn recovery_command(&self) -> Option<Command> {
        if self.pending_step().is_some() {
            return Some(Command::PauseClock);
        }
        self.question_in_play().then_some(Command::RestartQuestion)
    }

    /// The slide of the question on screen once it has results (closed, or
    /// its answer shown): they stand as scored, so taking an edited quiz
    /// keeps this slide as played (`Command::TakeQuiz`).
    pub fn scored_slide(&self) -> Option<usize> {
        matches!(self.phase, Phase::Question(QuestionStep::Closed | QuestionStep::Revealed { .. })).then_some(self.slide)
    }

    /// A question's clock runs (or stands paused), or a buzz waits for the
    /// quizmaster's judgement: leaving the slide would throw the question's
    /// score changes away with it.
    fn question_in_play(&self) -> bool {
        matches!(self.phase, Phase::Question(QuestionStep::Running { .. } | QuestionStep::Buzzed { .. }))
    }

    /// The question can start again: it is in play. Once it closed the
    /// projector shows its results, which would give the answer away.
    /// Before rules version 4 it also restarted closed, until the reveal.
    fn question_restartable(&self) -> bool {
        let closed = self.phase == Phase::Question(QuestionStep::Closed);
        self.question_in_play() || (self.rules_version < 4 && closed)
    }

    pub fn quiz(&self) -> &Quiz {
        &self.quiz
    }

    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    pub fn slide_index(&self) -> usize {
        self.slide
    }

    /// The slide on screen; none before the first slide (`before_slides`)
    /// and in the final ranking that follows the last slide of a quiz
    /// without a final slide.
    pub fn current_slide(&self) -> Option<&Slide> {
        match self.phase {
            Phase::Welcome | Phase::Lobby => None,
            _ => self.quiz.slides.get(self.slide),
        }
    }

    /// Where the show stands: on a question, its place among the quiz's
    /// questions; on another slide, its place among the slides.
    pub fn position(&self) -> ShowPosition {
        if self.before_slides() {
            return ShowPosition::BeforeSlides;
        }
        let Some(slide) = self.current_slide() else { return ShowPosition::FinalRanking };
        let slides = &self.quiz.slides;
        let is_question = |slide: &&Slide| matches!(slide.content, SlideContent::Question(_));
        if is_question(&slide) {
            let number = slides[..=self.slide].iter().filter(is_question).count();
            ShowPosition::Question { number, count: slides.iter().filter(is_question).count() }
        } else {
            ShowPosition::Slide { number: self.slide + 1, count: slides.len() }
        }
    }

    /// The slide `Next` goes to once the current one is done: the one after
    /// it, or after the last slide the final ranking, unless the quiz has a
    /// final slide of its own (it then ends with its last slide). None when
    /// the show is over.
    pub fn following(&self) -> Option<usize> {
        let next = match self.phase {
            Phase::Welcome | Phase::Lobby => 0,
            _ => self.slide + 1,
        };
        let count = self.quiz.slides.len();
        (next < count || (next == count && self.quiz.final_slide().is_none())).then_some(next)
    }

    /// The slide the quizmaster's Back goes to (`GoTo`): the one before
    /// the slide on screen, the last one from the final ranking after it.
    /// None on the first slide, before it and while a question is in play.
    pub fn previous(&self) -> Option<usize> {
        if self.before_slides() || !self.can_jump() {
            return None;
        }
        self.slide.checked_sub(1)
    }

    /// The show is on its welcome screen or in the lobby, before the first slide.
    pub fn before_slides(&self) -> bool {
        matches!(self.phase, Phase::Welcome | Phase::Lobby)
    }

    /// Whether the show is on its welcome screen and, from rules version 9,
    /// holds the buzzers back there: their presses register nobody until
    /// Next opens the registration, so the room can be handed its buzzers
    /// first. Before, a press there registered as in the lobby.
    pub fn welcome_holds_buzzers(&self) -> bool {
        self.phase == Phase::Welcome && self.rules_version >= 9
    }

    /// Whether a press of `buzzer` now adds a team once the slides began
    /// (`Game::press` registers any buzzer it does not know): a team that
    /// came late, or a spare buzzer pressed by mistake, which the
    /// quizmaster is told of, as a team that never answers keeps a question
    /// from ending once everyone answered.
    pub fn joins_late(&self, buzzer: BuzzerId) -> bool {
        !self.before_slides() && !self.players.contains_key(&buzzer)
    }

    /// The next `Next` leaves the current slide (rather than moving on
    /// within it); from the welcome screen it goes on to the lobby.
    fn next_leaves_slide(&self) -> bool {
        match &self.phase {
            Phase::Welcome => false,
            Phase::Lobby | Phase::Billboard | Phase::Explanation | Phase::EndOfRound => true,
            Phase::Question(step) => matches!(step, QuestionStep::Revealed { .. }),
            Phase::Final { step } => *step >= FINAL_LAST_STEP,
        }
    }

    pub fn players(&self) -> impl Iterator<Item = &Player> {
        self.players.values()
    }

    pub fn teams(&self) -> &[String] {
        &self.teams
    }

    pub fn responses(&self) -> &BTreeMap<BuzzerId, Response> {
        &self.responses
    }

    pub fn locked_out(&self) -> &BTreeSet<BuzzerId> {
        &self.locked_out
    }

    /// See `joins_next`.
    pub fn joins_next(&self) -> &BTreeSet<BuzzerId> {
        &self.joins_next
    }

    /// Every buzz of the current fastest-finger question, in the order the
    /// show took them, which is the hardware's (BZ-5): those judged, the
    /// one being judged and those waiting their turn (`queues_buzzes`).
    pub fn buzzes(&self) -> &[Buzz] {
        &self.buzzes
    }

    /// Whether a fastest-finger question queues every buzz, from rules
    /// version 8: a player who buzzes while another's buzz is judged waits
    /// their turn, a buzz judged wrong passes the question to the next one
    /// waiting with the clock still stopped, and the clock goes on once
    /// nobody waits. Before, a buzz locked the others out until it was
    /// judged, and the clock went on after each wrong one. A question with
    /// one buzz (`QuizSettings::one_buzz`) ends at its first wrong buzz, so
    /// it queues none and the others stay locked while it is judged.
    pub fn queues_buzzes(&self) -> bool {
        self.rules_version >= 8 && !self.quiz.settings.one_buzz
    }

    /// Whether the player buzzed in the current question already.
    fn buzzed_in(&self, buzzer: BuzzerId) -> bool {
        self.buzzes.iter().any(|buzz| buzz.buzzer == buzzer)
    }

    /// Whether the player's buzz waits its turn: they buzzed, are not being
    /// judged, were not judged, and can still answer (`sits_out`). A player
    /// switched off while waiting is passed over.
    pub(crate) fn waits_turn(&self, buzzer: BuzzerId) -> bool {
        let judged_now = matches!(self.phase, Phase::Question(QuestionStep::Buzzed { buzzer: b, .. }) if b == buzzer);
        let on = self.players.get(&buzzer).is_some_and(|p| p.enabled);
        on && self.buzzed_in(buzzer) && !judged_now && !self.sits_out(buzzer)
    }

    /// The buzz whose turn comes next: the first one waiting (`waits_turn`).
    fn next_in_turn(&self) -> Option<Buzz> {
        self.buzzes.iter().copied().find(|buzz| self.waits_turn(buzz.buzzer))
    }

    /// Whether the player has no buzz left in the current fastest-finger
    /// question: they answered it wrong, play from the next one, or its one
    /// buzz was judged wrong (`QuizSettings::one_buzz`).
    fn sits_out(&self, buzzer: BuzzerId) -> bool {
        let buzz_used = self.quiz.settings.one_buzz && !self.locked_out.is_empty();
        buzz_used || self.locked_out.contains(&buzzer) || self.joins_next.contains(&buzzer)
    }

    /// Whether a player who joins now plays from the next question
    /// (`joins_next`).
    fn joins_at_next_question(&self) -> bool {
        let fastest_finger = self.question().is_some_and(|q| q.mode == AnswerMode::FastestFinger);
        self.rules_version >= 5 && fastest_finger && self.question_in_play()
    }

    /// See `counted`: empty until an everyone-answers question closes.
    pub fn counted(&self) -> &BTreeSet<BuzzerId> {
        &self.counted
    }

    /// The points the current question gave `buzzer`'s player, for feedback on screen.
    pub fn delta(&self, buzzer: BuzzerId) -> Option<i32> {
        self.mark(buzzer).map(|mark| mark.points)
    }

    /// What the current question gave `buzzer`'s player, if anything.
    fn mark(&self, buzzer: BuzzerId) -> Option<&Mark> {
        self.asking.as_ref()?.marks.get(&buzzer)
    }

    /// The questions the show asked, in order, with what each gave the
    /// players: every point they won or lost in a question is in it, so a
    /// player's score is what these gave them and what the quizmaster
    /// added by hand (`Player::adjusted`). The current question is the
    /// last once it gave anything or ended. A question asked again from its
    /// start (`RestartQuestion`) counts once, and none are kept from before
    /// the scores were reset (`ResetScores`).
    pub fn asked(&self) -> impl Iterator<Item = &Asked> {
        self.asked.iter().chain(&self.asking)
    }

    pub fn leaderboard_visible(&self) -> bool {
        self.leaderboard_visible
    }

    /// The players switched on, each with their place: by score (high
    /// first), then by the time their right answers took (less first).
    /// Players equal in both share a place, and as many places as share it
    /// are skipped after it (1, 1, 3); they are listed by buzzer.
    pub fn ranking(&self) -> Vec<(usize, &Player)> {
        let mut players: Vec<&Player> = self.players.values().filter(|p| p.enabled).collect();
        players.sort_by_key(|p| (p.standing(), p.buzzer));
        let mut ranking: Vec<(usize, &Player)> = Vec::with_capacity(players.len());
        for (i, player) in players.into_iter().enumerate() {
            let place = match ranking.last() {
                Some(&(place, above)) if above.standing() == player.standing() => place,
                _ => i + 1,
            };
            ranking.push((place, player));
        }
        ranking
    }

    /// Every player with their place: those switched on in the ranking's
    /// order (`ranking`), then the others, without one, by buzzer.
    pub fn standings(&self) -> Vec<(Option<usize>, &Player)> {
        let ranked = self.ranking().into_iter().map(|(place, player)| (Some(place), player));
        ranked.chain(self.players.values().filter(|p| !p.enabled).map(|player| (None, player))).collect()
    }

    /// What the final ranking's `step` sounds: its place, from the third,
    /// when a player holds it, and the winner as the first.
    fn final_cue(&self, step: u8) -> Option<Cue> {
        let place = usize::from(FINAL_LAST_STEP.checked_sub(step)?);
        let held = (1..FINAL_LAST_STEP).contains(&step) && self.ranking().iter().any(|&(at, _)| at == place);
        held.then_some(if step == WINNER_STEP { Cue::Winner } else { Cue::Place })
    }

    /// How the current question's clock stood as the question ended: none
    /// before it ends, and on a question the show came back to after it
    /// ended (rules version 6), whose clock is gone.
    pub fn question_end(&self) -> Option<QuestionEnd> {
        self.question_end
    }

    pub fn clock(&self) -> Option<&Clock> {
        match &self.phase {
            Phase::Question(QuestionStep::Running { clock } | QuestionStep::Buzzed { clock, .. }) => Some(clock),
            _ => None,
        }
    }

    /// The quizmaster commands the current step takes; `apply` refuses the
    /// others with `NotNow`. Buttons and keys offer only these.
    pub fn controls(&self) -> Controls {
        let step = match &self.phase {
            Phase::Question(step) => Some(step),
            _ => None,
        };
        let running = match step {
            Some(QuestionStep::Running { clock }) => Some(clock),
            _ => None,
        };
        let buzzed = matches!(step, Some(QuestionStep::Buzzed { .. }));
        let next_step = self.next_step();
        Controls {
            next: next_step.is_some(),
            remote_next: next_step.is_some() && running.is_none(),
            judge: buzzed,
            pause_clock: running.is_some_and(Clock::is_running) || self.pending_step().is_some(),
            resume_clock: running.is_some_and(|clock| !clock.is_running()),
            close_question: running.is_some(),
            play_video: self.shows_video(),
            go_to: self.can_jump(),
            go_to_final: self.can_go_to_final(),
            start_over: self.can_start_over(),
            restart_question: self.question_restartable(),
            set_joker: self.open_joker_slide().is_some(),
            reading_done: self.awaiting_reading,
            next_step,
        }
    }

    /// The show is over: its last slide is done, and Next goes nowhere.
    pub fn is_over(&self) -> bool {
        self.next_leaves_slide() && self.following().is_none()
    }

    /// What `next` does in this step; None when it refuses (`NotNow`):
    /// while a buzz waits to be judged, and past the last slide. The one
    /// place that says it: `next` takes the step it gives.
    fn next_step(&self) -> Option<NextStep> {
        if self.next_leaves_slide() {
            let following = self.following()?;
            // A quiz of no slides goes from its lobby to the final ranking.
            return Some(match self.phase {
                _ if following == self.quiz.slides.len() => NextStep::FinalRanking,
                Phase::Lobby => NextStep::StartQuiz,
                _ => NextStep::NextSlide,
            });
        }
        match &self.phase {
            Phase::Welcome => Some(NextStep::Registration),
            Phase::Question(QuestionStep::Ready) => Some(NextStep::StartQuestion),
            Phase::Question(QuestionStep::Running { .. }) => Some(NextStep::EndQuestion),
            Phase::Question(QuestionStep::Closed) => Some(NextStep::ShowAnswer),
            Phase::Final { step } => Some(NextStep::FinalStep { place: FINAL_LAST_STEP.checked_sub(step + 1).filter(|&place| place > 0) }),
            // Buzzed; the other phases leave the slide (`next_leaves_slide`).
            _ => None,
        }
    }

    /// The question jokers can be played on now: in a quiz with jokers,
    /// the one a joker played now goes on (`joker_slide`).
    fn open_joker_slide(&self) -> Option<usize> {
        self.joker_slide().filter(|_| self.quiz.settings.jokers > 0)
    }

    /// The question a joker played now goes on: the current one while it
    /// waits to start or runs. From rules version 7, whose questions start
    /// as they are shown (`starts_as_shown`), also between questions: on
    /// the slide before a question that has not ended (the lobby, a
    /// billboard announcing it, an explanation, the end of a round, or the
    /// answer of the question before), the question Next shows next. From
    /// rules version 10 also on an interim final ranking once it is shown
    /// in full (its last step, where Next leaves it), not during the drum
    /// roll and the places, while the quizmaster steps through them.
    pub fn joker_slide(&self) -> Option<usize> {
        let between_questions = match self.phase {
            Phase::Question(QuestionStep::Ready | QuestionStep::Running { .. }) => return Some(self.slide),
            Phase::Welcome
            | Phase::Lobby
            | Phase::Billboard
            | Phase::Explanation
            | Phase::EndOfRound
            | Phase::Question(QuestionStep::Revealed { .. }) => self.rules_version >= 7,
            Phase::Final { step } => self.rules_version >= 10 && step >= FINAL_LAST_STEP,
            _ => false,
        };
        if !between_questions {
            return None;
        }
        let next = self.following()?;
        let question = matches!(self.quiz.slides.get(next).map(|s| &s.content), Some(SlideContent::Question(_)));
        (question && !self.closed_questions.contains(&next)).then_some(next)
    }

    /// Whether the player's joker can be played (`on`) or taken back now
    /// (`joker_slot`).
    pub fn can_set_joker(&self, buzzer: BuzzerId, on: bool) -> bool {
        self.joker_slot(buzzer, on).is_some()
    }

    /// The question the player's joker is played on (`on`) or taken back
    /// from now, when it can be: while jokers can be played
    /// (`open_joker_slide`), as long as the question gave the player
    /// nothing yet, and to play it, with one left.
    fn joker_slot(&self, buzzer: BuzzerId, on: bool) -> Option<usize> {
        let slide = self.open_joker_slide()?;
        let given = slide == self.slide && self.mark(buzzer).is_some();
        let open = self.players.contains_key(&buzzer) && !given;
        (open && (!on || self.jokers.contains(&(slide, buzzer)) || self.jokers_left(buzzer) > 0)).then_some(slide)
    }

    /// Whether the player plays their joker on the current question.
    pub fn plays_joker(&self, buzzer: BuzzerId) -> bool {
        self.jokers.contains(&(self.slide, buzzer))
    }

    /// Whether the player's joker is on the question a joker played now
    /// goes on (`joker_slide`); false when none takes one.
    pub fn joker_chosen(&self, buzzer: BuzzerId) -> bool {
        self.joker_slide().is_some_and(|slide| self.jokers.contains(&(slide, buzzer)))
    }

    /// The jokers the player has left in the show (`QuizSettings::jokers`).
    pub fn jokers_left(&self, buzzer: BuzzerId) -> u8 {
        let played = self.jokers.iter().filter(|&&(_, player)| player == buzzer).count();
        self.quiz.settings.jokers.saturating_sub(u8::try_from(played).unwrap_or(u8::MAX))
    }

    /// The jokers played in the show, as (slide, buzzer): on questions that
    /// ended, and on the current or next one (`joker_slide`).
    pub fn played_jokers(&self) -> impl Iterator<Item = (usize, BuzzerId)> + '_ {
        self.jokers.iter().copied()
    }

    /// Whether the question on slide `slide` ended in this show
    /// (`closed_questions`).
    pub fn question_ended(&self, slide: usize) -> bool {
        self.closed_questions.contains(&slide)
    }

    /// True when the screen shows the current slide's video: a slide with a
    /// video whose screen has room for it (a ranking has none).
    fn shows_video(&self) -> bool {
        let screen = matches!(self.phase, Phase::Billboard | Phase::Explanation | Phase::Question(_));
        screen && self.current_slide().is_some_and(|slide| slide.video.is_some())
    }

    /// See `video_plays`.
    pub fn video_plays(&self) -> u32 {
        self.video_plays
    }

    /// See `askings`.
    pub fn askings(&self) -> u32 {
        self.askings
    }

    /// See `step_no`.
    pub fn step_no(&self) -> u32 {
        self.step_no
    }

    /// True while the show holds still: a player is answering, the question
    /// clock is paused, or the question is over. A slide's video and a synced
    /// background video (BG-4) pause then.
    pub fn on_hold(&self) -> bool {
        match &self.phase {
            Phase::Question(QuestionStep::Running { clock }) => !clock.is_running(),
            Phase::Question(QuestionStep::Buzzed { .. } | QuestionStep::Closed | QuestionStep::Revealed { .. }) => true,
            _ => false,
        }
    }

    /// A command the app must issue on its own at `now`, such as time up
    /// (`PRESS_GRACE_MS` after the clock runs out), or the step the quiz's
    /// settings take by themselves (`pending_step`).
    pub fn due_command(&self, now: u64) -> Option<Command> {
        match &self.phase {
            Phase::Question(QuestionStep::Running { clock }) if clock.expired(now.saturating_sub(PRESS_GRACE_MS)) => {
                Some(Command::CloseQuestion)
            }
            _ => {
                let (_, command, at) = self.pending_step()?;
                (now >= at).then_some(command)
            }
        }
    }

    /// The quizmaster took over: the step the show was to take by itself
    /// (`pending_step`) waits for their Next.
    fn hold_pending_step(&mut self) {
        if self.auto_step_from.take().is_some() {
            self.step_held = true;
        }
    }

    /// Whether the step the quiz's settings take by itself in this step of
    /// the question waits for the quizmaster's Next because it was held
    /// (`step_held`), not because none was due.
    pub fn step_held(&self) -> bool {
        self.step_held && self.auto_step_wait().is_some()
    }

    /// The step the show takes by itself, and when: once a question closed
    /// for having nobody left to answer (`QuizSettings::all_answered`), or
    /// once its answer was shown (`QuizSettings::next_after_reveal`), the
    /// settings' wait after `auto_step_from`. The quizmaster can take a
    /// step first, or hold it (`PauseClock`). Gives the step, the command
    /// that takes it and its time.
    pub(crate) fn pending_step(&self) -> Option<(AutoStep, Command, u64)> {
        let (step, wait_ms) = self.auto_step_wait()?;
        let at = self.auto_step_from?.saturating_add(wait_ms);
        let command = match step {
            AutoStep::Reveal => Command::Next,
            // As Next goes on from the slide, past the last to the final ranking.
            AutoStep::NextSlide => match self.following()? {
                slide if slide < self.quiz.slides.len() => Command::GoTo { slide },
                _ => Command::GoToFinal,
            },
        };
        Some((step, command, at))
    }

    /// The step this step of the question leads to by itself, and the
    /// settings' whole wait for it, counted from `auto_step_from`.
    pub(crate) fn auto_step_wait(&self) -> Option<(AutoStep, u64)> {
        let settings = self.quiz.settings;
        match self.phase {
            Phase::Question(QuestionStep::Closed) => Some((settings.all_answered.auto_step()?, settings.all_answered_delay_ms())),
            Phase::Question(QuestionStep::Revealed { .. }) if settings.next_after_reveal => {
                Some((AutoStep::NextSlide, settings.next_after_reveal_delay_ms()))
            }
            _ => None,
        }
    }

    pub(crate) fn question(&self) -> Option<&Question> {
        match &self.quiz.slides.get(self.slide)?.content {
            SlideContent::Question(q) => Some(q),
            _ => None,
        }
    }

    fn enabled_buzzers(&self) -> impl Iterator<Item = BuzzerId> + '_ {
        self.players.values().filter(|p| p.enabled).map(|p| p.buzzer)
    }

    /// The light a switched-on buzzer shows in the current step: ready while
    /// its player can press (before the slides, to register, unless the
    /// welcome screen holds the buzzers back), answered once they answered
    /// an everyone-answers question, waiting once they buzzed and wait
    /// their turn, wrong once their buzz was judged wrong, locked
    /// once they sit out (and, where buzzes do not queue, once another
    /// player buzzed), first for the buzz being judged, and from the reveal
    /// the result: right or wrong for the players an everyone-answers
    /// question counted, right for the fastest finger judged right. Dark
    /// otherwise, also once a question closed, until its reveal; a buzz
    /// judged wrong that closed it still shows wrong then (`judge`). A
    /// switched-off buzzer shows locked.
    fn light_of(&self, buzzer: BuzzerId) -> Light {
        match &self.phase {
            Phase::Welcome if self.welcome_holds_buzzers() => Light::Off,
            Phase::Welcome | Phase::Lobby => Light::Ready,
            Phase::Question(QuestionStep::Running { .. }) => {
                if self.responses.contains_key(&buzzer) {
                    Light::Answered
                } else if self.locked_out.contains(&buzzer) {
                    Light::Wrong
                } else if self.sits_out(buzzer) || self.buzzed_in(buzzer) {
                    Light::Locked
                } else {
                    Light::Ready
                }
            }
            Phase::Question(QuestionStep::Buzzed { buzzer: first, .. }) => {
                if *first == buzzer {
                    Light::First
                } else if self.locked_out.contains(&buzzer) {
                    // Judged wrong: it stays so while the question runs.
                    Light::Wrong
                } else if !self.queues_buzzes() || self.sits_out(buzzer) {
                    Light::Locked
                } else if self.buzzed_in(buzzer) {
                    // Waiting their turn, or passed over as switched off.
                    Light::Waiting
                } else {
                    // Can still buzz: the light, and so the buzzer's timer, goes on unchanged (`docs/design.md` 2.6).
                    Light::Ready
                }
            }
            Phase::Question(QuestionStep::Revealed { winner: Some(winner) }) => {
                if *winner == buzzer { Light::Correct } else { Light::Locked }
            }
            Phase::Question(QuestionStep::Revealed { winner: None }) if self.counted.contains(&buzzer) => {
                let right = self.question().zip(self.responses.get(&buzzer)).is_some_and(|(q, r)| r.is_right(q));
                if right { Light::Correct } else { Light::Wrong }
            }
            _ => Light::Off,
        }
    }

    /// What the buzzers take in the current step, as a whole: the steps of
    /// `light_of`, in which a buzzer can be ready, lit for the buzz being
    /// judged or show a result.
    pub fn buzzer_mode(&self) -> BuzzerMode {
        match &self.phase {
            Phase::Welcome if self.welcome_holds_buzzers() => BuzzerMode::Off,
            Phase::Welcome | Phase::Lobby => BuzzerMode::Register,
            Phase::Question(QuestionStep::Running { .. }) => match self.question().map(|q| q.mode) {
                Some(AnswerMode::Everyone) => BuzzerMode::Answers,
                Some(AnswerMode::FastestFinger) => BuzzerMode::FastestFinger,
                None => BuzzerMode::Off,
            },
            Phase::Question(QuestionStep::Buzzed { .. }) => BuzzerMode::Buzzed,
            Phase::Question(QuestionStep::Revealed { winner }) if winner.is_some() || !self.counted.is_empty() => BuzzerMode::Results,
            _ => BuzzerMode::Off,
        }
    }

    /// Every player's light in the current step, switched-off ones locked:
    /// what the buzzers should show when a show begins or resumes.
    pub fn lights(&self) -> Vec<(BuzzerId, Light)> {
        self.players.values().map(|p| (p.buzzer, self.lit_if_on(p.buzzer, self.light_of(p.buzzer)))).collect()
    }

    /// `light` on the buzzer of a player switched on, else locked, also for
    /// a player switched off while their buzz waited to be judged.
    fn lit_if_on(&self, buzzer: BuzzerId, light: Light) -> Light {
        if self.players.get(&buzzer).is_some_and(|p| p.enabled) { light } else { Light::Locked }
    }

    /// Every switched-on buzzer's light in the current step (`light_of`).
    fn lights_now(&self) -> Effect {
        Effect::Lights { lights: self.enabled_buzzers().map(|b| (b, self.light_of(b))).collect() }
    }

    /// Whether the running question has nobody left to wait for: every
    /// player switched on answered it, or in fastest finger answered it
    /// wrong.
    fn nobody_left_to_answer(&self) -> bool {
        self.enabled_buzzers().all(|b| self.responses.contains_key(&b) || self.sits_out(b))
    }

    /// Whether the running question closes now for having nobody left to
    /// answer it: not while a timed one's clock is to run out
    /// (`QuizSettings::run_clock_out`).
    fn closes_as_answered(&self) -> bool {
        let runs_out = self.quiz.settings.run_clock_out && self.clock().is_some_and(|clock| clock.limit_ms.is_some());
        !runs_out && self.nobody_left_to_answer()
    }

    pub fn apply(&mut self, stamped: &Stamped) -> Result<Vec<Effect>, GameError> {
        let (slide, phase) = (self.slide, self.phase.clone());
        let effects = self.apply_command(stamped)?;
        if self.slide != slide || !same_step(&self.phase, &phase) {
            self.step_no = self.step_no.wrapping_add(1);
        }
        Ok(effects)
    }

    fn apply_command(&mut self, stamped: &Stamped) -> Result<Vec<Effect>, GameError> {
        let now = stamped.at_ms;
        match &stamped.command {
            Command::Press { buzzer, button } => Ok(self.press(*buzzer, *button, now)),
            Command::Next => self.next(now),
            Command::GoTo { slide } => {
                if *slide >= self.quiz.slides.len() {
                    return Err(GameError::NoSuchSlide(*slide));
                }
                self.jump_to(*slide, now)
            }
            Command::GoToFinal => {
                if !self.can_go_to_final() {
                    return Err(GameError::NotNow);
                }
                self.jump_to(self.final_index(), now)
            }
            Command::StartOver => {
                if !self.can_start_over() {
                    return Err(GameError::NotNow);
                }
                self.reset_scores();
                self.jokers.clear();
                self.closed_questions.clear();
                Ok(self.enter(0, Phase::Lobby))
            }
            Command::PauseClock if self.pending_step().is_some() => {
                self.hold_pending_step();
                Ok(vec![])
            }
            Command::PauseClock => match &mut self.phase {
                // At zero the time is up: the grace after it only waits for
                // presses already on their way (`PRESS_GRACE_MS`), so a pause
                // holds nothing and leaves the clock to close the question in
                // time. Before rules version 9 it stopped the clock at zero,
                // which ended the grace and refused presses made in time.
                Phase::Question(QuestionStep::Running { clock })
                    if self.rules_version >= 9 && clock.is_running() && clock.expired(now) =>
                {
                    Ok(vec![])
                }
                Phase::Question(QuestionStep::Running { clock }) if clock.is_running() => {
                    clock.pause(now);
                    clock.quizmaster_paused = true;
                    Ok(vec![])
                }
                _ => Err(GameError::NotNow),
            },
            Command::ResumeClock => match &mut self.phase {
                Phase::Question(QuestionStep::Running { clock }) if !clock.is_running() => {
                    clock.resume(now);
                    clock.quizmaster_paused = false;
                    Ok(vec![])
                }
                _ => Err(GameError::NotNow),
            },
            Command::CloseQuestion => match &self.phase {
                Phase::Question(QuestionStep::Running { .. }) => Ok(self.end_running(now)),
                _ => Err(GameError::NotNow),
            },
            Command::RestartQuestion => {
                if !self.question_restartable() {
                    return Err(GameError::NotNow);
                }
                for (buzzer, mark) in self.asking.take().map(|asked| asked.marks).unwrap_or_default() {
                    if let Some(player) = self.players.get_mut(&buzzer) {
                        player.add_score(mark.points.saturating_neg());
                        player.total_answer_ms = player.total_answer_ms.saturating_sub(mark.answer_ms());
                    }
                }
                Ok(self.enter_slide(self.slide))
            }
            Command::ReadingDone { slide } => {
                if !self.awaiting_reading || *slide != self.slide {
                    return Ok(vec![]);
                }
                // Its buzzers went dark as it was shown, so they turn ready in a change of their own.
                Ok(self.start_clock(now))
            }
            Command::SetReadAloud { read_aloud } => {
                self.read_aloud = Some(*read_aloud);
                // Nothing is read out any more, so nothing to wait for: it starts as `ReadingDone` starts it.
                if self.awaiting_reading && *read_aloud == ReadAloud::Off {
                    return Ok(self.start_clock(now));
                }
                Ok(vec![])
            }
            Command::SetReading { part, on } => {
                *match part {
                    ReadPart::CorrectAnswer => &mut self.read_correct_answer,
                    ReadPart::InfoSlides => &mut self.read_info_slides,
                } = Some(*on);
                Ok(vec![])
            }
            Command::JudgeRight => self.judge(true, now),
            Command::JudgeWrong => self.judge(false, now),
            Command::AddPlayer { buzzer, name } => {
                if self.players.contains_key(buzzer) {
                    return Err(GameError::DuplicateBuzzer(*buzzer));
                }
                // Before rules version 10 a player added by hand kept a name another player had.
                if self.rules_version >= 10 {
                    self.take_name_from_others(*buzzer, &clean_name(name));
                }
                Ok(vec![self.join(*buzzer, name.clone())])
            }
            Command::SetTeams { names } => {
                self.teams = team_names(names.iter().map(String::as_str))?;
                Ok(vec![])
            }
            Command::RenamePlayer { buzzer, name } | Command::PairTeam { buzzer, name } => {
                let name = clean_name(name);
                self.player_mut(*buzzer)?;
                self.take_name_from_others(*buzzer, &name);
                self.player_mut(*buzzer)?.name = name;
                Ok(vec![])
            }
            Command::SetPlayerEnabled { buzzer, enabled } => self.set_enabled(*buzzer, *enabled, now),
            Command::AdjustScore { buzzer, delta } => {
                let player = self.player_mut(*buzzer)?;
                player.add_score(*delta);
                player.adjusted = player.adjusted.saturating_add(*delta);
                Ok(vec![])
            }
            Command::ResetScores => {
                if !self.can_jump() {
                    return Err(GameError::NotNow);
                }
                self.reset_scores();
                Ok(vec![])
            }
            Command::SetJoker { buzzer, on } => {
                self.player_mut(*buzzer)?;
                let slide = self.joker_slot(*buzzer, *on).ok_or(GameError::NotNow)?;
                if *on {
                    self.jokers.insert((slide, *buzzer));
                } else {
                    self.jokers.remove(&(slide, *buzzer));
                }
                Ok(vec![])
            }
            Command::ShowLeaderboard { visible } => {
                let opens = *visible && !self.leaderboard_visible;
                self.leaderboard_visible = *visible;
                if *visible {
                    self.hold_pending_step();
                }
                Ok(if opens { vec![Effect::Sound { cue: Cue::Leaderboard }] } else { vec![] })
            }
            Command::TakeQuiz { quiz } => {
                if self.question_in_play() {
                    return Err(GameError::NotNow);
                }
                // A show begun before rules version 9 took moved slides of the same shape.
                let change = if self.rules_version >= 9 { self.quiz.shape_change(quiz) } else { self.quiz.shape_change_by_place(quiz) };
                if let Some(change) = change {
                    return Err(GameError::OtherShape(change));
                }
                let mut taken = (**quiz).clone();
                // Its results on screen and on the buzzers go by the answers it was scored by.
                if let Some(slide) = self.scored_slide() {
                    taken.slides[slide] = self.quiz.slides[slide].clone();
                }
                self.quiz = taken;
                if self.rules_version >= 9 {
                    self.trim_jokers();
                }
                Ok(vec![])
            }
            Command::PlayVideo => {
                if !self.shows_video() {
                    return Err(GameError::NotNow);
                }
                self.video_plays = self.video_plays.saturating_add(1);
                self.hold_pending_step();
                Ok(vec![])
            }
        }
    }

    /// Takes back the jokers played on questions that have not ended
    /// (`closed_questions`) beyond what the quiz's settings now give a
    /// player (`QuizSettings::jokers`), all of them in a quiz without
    /// jokers, where none could be taken back by hand: a quiz taken during
    /// the show (`Command::TakeQuiz`) may give fewer. Those on questions
    /// that ended stand, as their scores do; the later ones go first.
    fn trim_jokers(&mut self) {
        let allowed = usize::from(self.quiz.settings.jokers);
        let mut played: BTreeMap<BuzzerId, usize> = BTreeMap::new();
        for &(_, buzzer) in &self.jokers {
            *played.entry(buzzer).or_default() += 1;
        }
        let unended: Vec<(usize, BuzzerId)> = self.jokers.iter().rev().copied().filter(|(slide, _)| !self.closed_questions.contains(slide)).collect();
        for joker in unended {
            let count = played.entry(joker.1).or_default();
            if *count > allowed {
                *count -= 1;
                self.jokers.remove(&joker);
            }
        }
    }

    /// Every player's score, answering time and changes by hand back to
    /// zero, with no question asked so far counting for them (`asked`),
    /// the current one neither.
    fn reset_scores(&mut self) {
        for player in self.players.values_mut() {
            player.score = 0;
            player.total_answer_ms = 0;
            player.adjusted = 0;
        }
        self.asked.clear();
        self.asking = None;
    }

    fn player_mut(&mut self, buzzer: BuzzerId) -> Result<&mut Player, GameError> {
        self.players.get_mut(&buzzer).ok_or(GameError::UnknownBuzzer(buzzer))
    }

    /// Switches a player on or off. A running question that then has nobody
    /// left to answer closes, as it would on the last answer. Switching on
    /// a player who is on changes nothing. Switching off the player whose
    /// buzz is judged passes the question on unscored, as for a buzz
    /// judged wrong (`pass_turn`), when buzzes queue (`queues_buzzes`).
    fn set_enabled(&mut self, buzzer: BuzzerId, enabled: bool, now: u64) -> Result<Vec<Effect>, GameError> {
        let player = self.player_mut(buzzer)?;
        let switched_on = enabled && !player.enabled;
        player.enabled = enabled;
        if switched_on && self.joins_at_next_question() {
            self.joins_next.insert(buzzer);
        }
        let mut effects = Vec::new();
        if let Phase::Question(QuestionStep::Buzzed { buzzer: judged, clock, .. }) = self.phase {
            if !enabled && judged == buzzer && self.queues_buzzes() {
                self.pass_turn(clock, now);
                effects.push(self.lights_now());
            }
        }
        let light = self.lit_if_on(buzzer, self.light_of(buzzer));
        effects.push(Effect::Lights { lights: vec![(buzzer, light)] });
        // Before rules version 3 a switch never closed a question.
        let running = matches!(self.phase, Phase::Question(QuestionStep::Running { .. }));
        if self.rules_version >= 3 && running && self.closes_as_answered() {
            effects.extend(self.close_answered(now));
        }
        Ok(effects)
    }

    /// Clears `name` from every player but `buzzer`'s, so a name is never
    /// on two buzzers (`same_name`).
    fn take_name_from_others(&mut self, buzzer: BuzzerId, name: &str) {
        for player in self.players.values_mut() {
            if player.buzzer != buzzer && same_name(&player.name, name) {
                player.name.clear();
            }
        }
    }

    /// Registers a new player, switched on, and lights their buzzer. In a
    /// fastest-finger question under way they play from the next question,
    /// as a player switched on then does (`joins_next`).
    fn join(&mut self, buzzer: BuzzerId, name: String) -> Effect {
        self.players.entry(buzzer).or_insert(Player {
            buzzer,
            name: clean_name(&name),
            score: 0,
            enabled: true,
            total_answer_ms: 0,
            adjusted: 0,
        });
        if self.joins_at_next_question() {
            self.joins_next.insert(buzzer);
        }
        Effect::Lights { lights: vec![(buzzer, self.light_of(buzzer))] }
    }

    fn press(&mut self, buzzer: BuzzerId, button: Button, now: u64) -> Vec<Effect> {
        if self.welcome_holds_buzzers() {
            return Vec::new();
        }
        // Any press from an unknown buzzer registers it, also late arrivals.
        let mut joined = None;
        if !self.players.contains_key(&buzzer) {
            let light = self.join(buzzer, String::new());
            if self.before_slides() || self.joins_next.contains(&buzzer) {
                return vec![light];
            }
            joined = Some(light);
        }
        match self.press_play(buzzer, button, now) {
            // A buzzer that joins with a press that does not count still shows its light.
            None => joined.into_iter().collect(),
            Some(PressPlay::Answer { elapsed_ms }) => self.record_answer(buzzer, button, elapsed_ms, now),
            // The first press applied wins. Presses come in the receiver's order and the
            // PC clock never re-ranks them (BZ-5), not even against a keyboard press.
            Some(PressPlay::Buzz { mut clock }) => {
                clock.pause(now);
                self.buzzes.push(Buzz { buzzer, button });
                self.phase = Phase::Question(QuestionStep::Buzzed { buzzer, button, clock });
                vec![self.lights_now(), Effect::Sound { cue: Cue::Buzz }]
            }
            // No sound, so the player answering is not drowned out; the light and the projector's buzz bar say it.
            Some(PressPlay::Queue) => {
                self.buzzes.push(Buzz { buzzer, button });
                vec![Effect::Lights { lights: vec![(buzzer, self.light_of(buzzer))] }]
            }
        }
    }

    /// What a press of a registered buzzer does in the running question, if
    /// anything. Decided without changing the show, so `ignores` and `press`
    /// cannot disagree.
    fn press_play(&self, buzzer: BuzzerId, button: Button, now: u64) -> Option<PressPlay> {
        if !self.players.get(&buzzer)?.enabled {
            return None;
        }
        let question = self.question()?;
        let (clock, judging) = match self.phase {
            Phase::Question(QuestionStep::Running { clock }) => (clock, false),
            Phase::Question(QuestionStep::Buzzed { clock, .. }) if self.queues_buzzes() => (clock, true),
            _ => return None,
        };
        if !clock.takes_press_at(now) {
            return None;
        }
        match question.mode {
            AnswerMode::Everyone => {
                let valid = button.answer_index().is_some_and(|i| i < question.answers.len());
                // The first answer counts, unless the quiz lets players change it.
                let takes = match self.responses.get(&buzzer) {
                    None => true,
                    Some(answer) => self.quiz.settings.change_answer && answer.button != button,
                };
                (valid && takes).then(|| PressPlay::Answer { elapsed_ms: clock.elapsed_ms(now) })
            }
            AnswerMode::FastestFinger => {
                let buzzes = self.rules_version < 5 || button.buzzes_in(question);
                let play = if judging { PressPlay::Queue } else { PressPlay::Buzz { clock } };
                (buzzes && !self.sits_out(buzzer) && !self.buzzed_in(buzzer)).then_some(play)
            }
        }
    }

    /// Whether applying `stamped` would leave the show as it is: a press that
    /// does not play, such as a second answer or one after time up. The app
    /// neither journals nor shows such a press, so a burst of them
    /// cannot hold up the show. A press of a new buzzer counts, as it
    /// registers the buzzer, except while the welcome screen holds the
    /// buzzers back.
    pub fn ignores(&self, stamped: &Stamped) -> bool {
        match stamped.command {
            Command::Press { buzzer, button } => {
                self.welcome_holds_buzzers() || (self.players.contains_key(&buzzer) && self.press_play(buzzer, button, stamped.at_ms).is_none())
            }
            _ => false,
        }
    }

    fn record_answer(&mut self, buzzer: BuzzerId, button: Button, elapsed_ms: u64, now: u64) -> Vec<Effect> {
        self.responses.insert(buzzer, Response { button, elapsed_ms });
        let mut effects = vec![Effect::Lights { lights: vec![(buzzer, self.light_of(buzzer))] }];
        if self.closes_as_answered() {
            effects.extend(self.close_answered(now));
        }
        effects
    }

    /// Closes the running question at `now` for having nobody left to
    /// answer it, for the step the quiz's settings then take (`pending_step`).
    /// From rules version 9 a question whose clock the quizmaster paused
    /// holds that step, as `PauseClock` would: it waits for their Next. A
    /// running question's clock stands still only by their pause. A
    /// leaderboard on the projector holds it too (`holds_new_step`).
    fn close_answered(&mut self, now: u64) -> Vec<Effect> {
        let paused = self.rules_version >= 9 && self.clock().is_some_and(|clock| !clock.is_running());
        self.step_held = paused || self.holds_new_step();
        self.auto_step_from = (!self.step_held).then_some(now);
        self.close_question(now)
    }

    /// Ends the running question at `now`, by time up or by the
    /// quizmaster's hand (`CloseQuestion`, and from rules version 10 Next):
    /// once its time is up, a clock left to run out with nobody left to
    /// answer closes it as everyone having answered (`close_answered`),
    /// so one ended in the grace after time up (`PRESS_GRACE_MS`) takes the
    /// step time up would; else as the quizmaster's, which waits for Next.
    fn end_running(&mut self, now: u64) -> Vec<Effect> {
        let expired = self.clock().is_some_and(|clock| clock.expired(now));
        let answered = expired && self.quiz.settings.run_clock_out && self.nobody_left_to_answer();
        if answered { self.close_answered(now) } else { self.close_question(now) }
    }

    /// Whether a step the show would now begin to take by itself waits for
    /// the quizmaster's Next instead: from rules version 9 while the
    /// leaderboard is on the projector, as opening it holds a step already
    /// pending (`ShowLeaderboard`).
    fn holds_new_step(&self) -> bool {
        self.rules_version >= 9 && self.leaderboard_visible
    }

    /// Closes the running question. An everyone-answers question counts
    /// the players switched on now (`counted`) and scores their answers;
    /// a right answer adds its time to the player's answering time. One
    /// whose time is up gives the time's-up cue, after its lights, however
    /// it closes: by time up, or by the quizmaster or a switch in the
    /// grace after it (`PRESS_GRACE_MS`), as it ends timed out
    /// (`QuestionEnd::timed_out`).
    fn close_question(&mut self, now: u64) -> Vec<Effect> {
        let Some(q) = self.question().cloned() else {
            return vec![];
        };
        let timed_out = self.clock().is_some_and(|clock| clock.expired(now));
        self.end_question(QuestionStep::Closed, now);
        if q.mode == AnswerMode::Everyone {
            self.counted = self.enabled_buzzers().collect();
            for buzzer in self.counted.clone() {
                match self.responses.get(&buzzer).copied() {
                    Some(response) => {
                        let points = q.points_for(response.button.answer_index(), response.elapsed_ms);
                        self.credit(buzzer, Some(response), response.is_right(&q), points);
                    }
                    None if self.quiz.settings.no_answer_penalty => self.credit(buzzer, None, false, q.points_for(None, 0)),
                    None => {}
                }
            }
        }
        let mut effects = vec![self.lights_now()];
        if timed_out {
            effects.push(Effect::Sound { cue: Cue::TimeUp });
        }
        effects
    }

    /// Ends the current question at `step`: closed, or won by a fastest
    /// finger judged right. Either way it counts as asked from now on
    /// (`closed_questions`). Ended from play, it is in the show's results
    /// (`asked`) also when it gave nobody anything; the reveal of a closed
    /// question adds it to them no more, so a reset of the scores
    /// (`ResetScores`) between the two leaves it out. A question that ends
    /// at `now` from its clock keeps how the clock stood (`question_end`).
    fn end_question(&mut self, step: QuestionStep, now: u64) {
        let from_play = self.question_in_play();
        if let (Some(clock), Some(q)) = (self.clock(), self.question()) {
            self.question_end = Some(QuestionEnd { timed_out: clock.expired(now), points: q.points_at(clock.elapsed_ms(now)) });
        }
        self.phase = Phase::Question(step);
        self.closed_questions.insert(self.slide);
        if from_play {
            self.asking();
        }
    }

    /// The current question as asked (`asking`), from now on if not yet.
    fn asking(&mut self) -> &mut Asked {
        let slide = self.slide;
        self.asking.get_or_insert_with(|| Asked { slide, marks: BTreeMap::new() })
    }

    /// Gives `buzzer`'s player what the current question scores for
    /// `answer` (none for no answer), `right` or not: `points`, doubled by
    /// their joker (`plays_joker`), and a right answer's time added to their
    /// answering time. Marked in the current question as asked, which
    /// `RestartQuestion` takes back.
    fn credit(&mut self, buzzer: BuzzerId, answer: Option<Response>, right: bool, points: i32) {
        let joker = self.plays_joker(buzzer);
        let points = if joker { points.saturating_mul(2) } else { points };
        let Some(player) = self.players.get_mut(&buzzer) else { return };
        let mark = Mark { answer, right, points, joker };
        player.add_score(points);
        player.total_answer_ms += mark.answer_ms();
        // A player is scored once a question: they answer once, or are locked out once judged.
        self.asking().marks.insert(buzzer, mark);
    }

    fn judge(&mut self, right: bool, now: u64) -> Result<Vec<Effect>, GameError> {
        let Phase::Question(QuestionStep::Buzzed { buzzer, button, clock }) = self.phase else {
            return Err(GameError::NotNow);
        };
        let q = self.question().cloned().ok_or(GameError::NotNow)?;
        let elapsed = clock.elapsed_ms(now);
        let buzz = Some(Response { button, elapsed_ms: elapsed });
        if right {
            self.credit(buzzer, buzz, true, q.points_at(elapsed));
            self.reveal(Some(buzzer), now);
            // The others were locked while the buzz was judged, unless they
            // could still buzz or waited their turn, or showed a buzz judged
            // wrong before, which the reveal locks too (`light_of`); a
            // switched-off player's buzzer showed locked already.
            let others = if self.queues_buzzes() {
                vec![self.lights_now()]
            } else {
                let judged_wrong: Vec<_> = self
                    .locked_out
                    .iter()
                    .filter(|&&lit| lit != buzzer && self.players.get(&lit).is_some_and(|p| p.enabled))
                    .map(|&lit| (lit, self.light_of(lit)))
                    .collect();
                if judged_wrong.is_empty() { vec![] } else { vec![Effect::Lights { lights: judged_wrong }] }
            };
            return Ok(others
                .into_iter()
                .chain([
                    Effect::Lights { lights: vec![(buzzer, self.lit_if_on(buzzer, self.light_of(buzzer)))] },
                    Effect::Sound { cue: Cue::Correct },
                ])
                .collect());
        }
        self.credit(buzzer, buzz, false, -q.penalty);
        self.locked_out.insert(buzzer);
        // The buzz paused the clock before time up (`Clock::takes_press_at`),
        // so time is left for the others.
        if self.queues_buzzes() {
            self.pass_turn(clock, now);
        } else {
            let mut clock = clock;
            clock.go_on_after_buzz(now, self.runs_after_buzz(&clock));
            self.phase = Phase::Question(QuestionStep::Running { clock });
        }
        let mut effects = vec![
            Effect::Lights { lights: vec![(buzzer, self.lit_if_on(buzzer, Light::Wrong))] },
            Effect::Sound { cue: Cue::Wrong },
        ];
        let follow = if self.closes_as_answered() { self.close_answered(now) } else { vec![self.lights_now()] };
        // The others get the lights of the step that follows; the judged
        // buzzer shows wrong, also when the buzz closed the question, until
        // its reveal (`light_of`).
        effects.extend(follow.into_iter().map(|effect| match effect {
            Effect::Lights { mut lights } => {
                lights.retain(|&(lit, _)| lit != buzzer);
                Effect::Lights { lights }
            }
            other => other,
        }));
        Ok(effects)
    }

    /// Passes the question on from the buzz judged now (`queues_buzzes`):
    /// the next buzz waiting is judged with `clock` still stopped, or, once
    /// nobody waits, the clock goes on with the time it had left, unless
    /// the quizmaster had paused it (`runs_after_buzz`). Presses made while
    /// the buzzes were judged were queued, so all of them count.
    fn pass_turn(&mut self, mut clock: Clock, now: u64) {
        self.phase = match self.next_in_turn() {
            Some(next) => Phase::Question(QuestionStep::Buzzed { buzzer: next.buzzer, button: next.button, clock }),
            None => {
                if self.runs_after_buzz(&clock) {
                    clock.resume(now);
                }
                Phase::Question(QuestionStep::Running { clock })
            }
        };
    }

    /// Whether `clock`, stopped by a buzz, runs again once the question goes
    /// on without a buzz to judge: from rules version 9 only if it ran
    /// before the buzz, so the quizmaster's pause stands until their Resume
    /// (`Clock::quizmaster_paused`); before, always.
    fn runs_after_buzz(&self, clock: &Clock) -> bool {
        self.rules_version < 9 || !clock.quizmaster_paused
    }

    /// Shows the question's answer at `now`, which ends it if it had not
    /// closed (a fastest finger judged right), for the step the quiz's
    /// settings then take (`pending_step`), unless the leaderboard holds
    /// it (`holds_new_step`).
    fn reveal(&mut self, winner: Option<BuzzerId>, now: u64) {
        self.end_question(QuestionStep::Revealed { winner }, now);
        self.step_held = self.holds_new_step();
        self.auto_step_from = (!self.step_held).then_some(now);
    }

    fn next(&mut self, now: u64) -> Result<Vec<Effect>, GameError> {
        match self.next_step().ok_or(GameError::NotNow)? {
            NextStep::NextSlide | NextStep::StartQuiz | NextStep::FinalRanking => {
                let following = self.following().ok_or(GameError::NotNow)?;
                Ok(self.show_slide(following, now))
            }
            NextStep::Registration => {
                let held = self.welcome_holds_buzzers();
                self.phase = Phase::Lobby;
                // Teams added while the welcome screen held the buzzers back were dark.
                Ok(if held { vec![self.lights_now()] } else { vec![] })
            }
            NextStep::StartQuestion => Ok(self.start_clock(now)),
            // Before rules version 10 Next ended it as the quizmaster's, also in the grace after time up.
            NextStep::EndQuestion if self.rules_version < 10 => Ok(self.close_question(now)),
            NextStep::EndQuestion => Ok(self.end_running(now)),
            NextStep::ShowAnswer => {
                self.reveal(None, now);
                // Dark after a fastest-finger question nobody won, also
                // the last buzz judged wrong (`judge`).
                Ok(vec![self.lights_now(), Effect::Sound { cue: Cue::Reveal }])
            }
            NextStep::FinalStep { .. } => {
                let Phase::Final { step } = &self.phase else { return Err(GameError::NotNow) };
                let step = step + 1;
                self.phase = Phase::Final { step };
                Ok(self.final_cue(step).map(|cue| Effect::Sound { cue }).into_iter().collect())
            }
        }
    }

    /// Where `GoToFinal` jumps: the final slide, or past the last slide.
    fn final_index(&self) -> usize {
        self.quiz.final_slide().unwrap_or(self.quiz.slides.len())
    }

    fn jump_to(&mut self, index: usize, now: u64) -> Result<Vec<Effect>, GameError> {
        if !self.can_jump() {
            return Err(GameError::NotNow);
        }
        Ok(self.show_slide(index, now))
    }

    /// Goes on to slide `index` as Next or a jump does: a question there
    /// starts its clock at once when it starts as shown (`starts_as_shown`),
    /// or once it was read out when it waits for that (`waits_for_reading`).
    /// Its buzzers still go dark first, in a light change of their own
    /// before the one that turns them ready, so a fastest-finger round
    /// starts every buzzer's timer from a change (`docs/design.md` 2.6).
    fn show_slide(&mut self, index: usize, now: u64) -> Vec<Effect> {
        let mut effects = self.enter_slide(index);
        if self.phase == Phase::Question(QuestionStep::Ready) {
            if self.waits_for_reading() {
                self.awaiting_reading = true;
            } else if self.starts_as_shown() {
                effects.push(Effect::LightBreak);
                effects.extend(self.start_clock(now));
            }
        }
        effects
    }

    /// Whether a question that starts as shown first waits for the Director
    /// to read it out (`QuizSettings::clock_after_reading`), when the show
    /// reads questions out (`read_aloud`).
    pub fn waits_for_reading(&self) -> bool {
        self.starts_as_shown() && self.quiz.settings.clock_after_reading && self.read_aloud() != ReadAloud::Off
    }

    /// What the Director reads out of a question as it comes on: what the
    /// quizmaster switched it to in this show (`Command::SetReadAloud`),
    /// else what the quiz's settings say.
    pub fn read_aloud(&self) -> ReadAloud {
        self.read_aloud.unwrap_or(self.quiz.settings.read_aloud)
    }

    /// Whether the Director reads `part` out: as the quizmaster switched it
    /// in this show (`Command::SetReading`), else as the quiz's settings say.
    pub fn reads(&self, part: ReadPart) -> bool {
        let settings = &self.quiz.settings;
        match part {
            ReadPart::CorrectAnswer => self.read_correct_answer.unwrap_or(settings.read_correct_answer),
            ReadPart::InfoSlides => self.read_info_slides.unwrap_or(settings.read_info_slides),
        }
    }

    /// Whether a question's clock starts as Next or a jump shows it, from
    /// rules version 7, unless the quiz keeps the step of Next that starts
    /// it (`QuizSettings::start_on_next`). A question restarted
    /// (`RestartQuestion`, also after a crash) always waits for Next.
    pub fn starts_as_shown(&self) -> bool {
        self.rules_version >= 7 && !self.quiz.settings.start_on_next
    }

    /// Starts the clock of the question on screen: it takes answers from now.
    fn start_clock(&mut self, now: u64) -> Vec<Effect> {
        self.awaiting_reading = false;
        let limit = self.question().and_then(Question::time_limit_ms);
        self.phase = Phase::Question(QuestionStep::Running { clock: Clock::start(limit, now) });
        vec![self.lights_now(), Effect::Sound { cue: Cue::ClockStart }]
    }

    /// Whether `GoTo`, `GoToFinal`, `StartOver` and `ResetScores` apply: not
    /// while a question is in play.
    fn can_jump(&self) -> bool {
        self.jumps_out_of_a_question() || !self.question_in_play()
    }

    /// Whether `GoToFinal` applies: as `can_jump`, and from rules version 9
    /// not in the final ranking it goes to (`final_index`), which it would
    /// enter again from its start; from an interim final-ranking slide it
    /// still goes on to the final. The show's own step past the last slide
    /// comes from a question.
    fn can_go_to_final(&self) -> bool {
        let in_the_final = matches!(self.phase, Phase::Final { .. }) && self.slide == self.final_index();
        self.can_jump() && !(self.rules_version >= 9 && in_the_final)
    }

    /// Whether `StartOver` applies: as `can_jump`, and from rules version 9
    /// not before the slides, where it would only skip the welcome screen.
    fn can_start_over(&self) -> bool {
        self.can_jump() && !(self.rules_version >= 9 && self.before_slides())
    }

    /// Whether a jump may leave a question in play, as before rules version
    /// 2: the app then restarted a question after a crash with a `GoTo` to it.
    fn jumps_out_of_a_question(&self) -> bool {
        self.rules_version < 2
    }

    fn enter_slide(&mut self, index: usize) -> Vec<Effect> {
        let phase = match self.quiz.slides.get(index).map(|s| &s.content) {
            None => Phase::Final { step: 0 },
            Some(SlideContent::Billboard { .. }) => Phase::Billboard,
            Some(SlideContent::Explanation { .. }) => Phase::Explanation,
            Some(SlideContent::EndOfRound { .. }) => Phase::EndOfRound,
            Some(SlideContent::Final { .. }) => Phase::Final { step: 0 },
            Some(SlideContent::Question(_)) if self.rules_version >= 6 && self.closed_questions.contains(&index) => {
                Phase::Question(QuestionStep::Revealed { winner: None })
            }
            Some(SlideContent::Question(_)) => Phase::Question(QuestionStep::Ready),
        };
        self.enter(index, phase)
    }

    /// Leaves the current slide for slide `index` in `phase`, with nothing
    /// kept of the slide left: its answers, score changes, waiting step,
    /// leaderboard and video plays.
    fn enter(&mut self, index: usize, phase: Phase) -> Vec<Effect> {
        // A joker stays on a question that ended, on one asked again from
        // its start (`RestartQuestion`) and on the one entered, played for
        // it between questions (`joker_slide`); one left before it ended,
        // or played for a question the show then did not go to, is not
        // spent.
        let closed = &self.closed_questions;
        self.jokers.retain(|&(slide, _)| slide == index || closed.contains(&slide));
        // The question left stands as asked; one asked again from its start was taken back.
        self.asked.extend(self.asking.take());
        self.responses.clear();
        self.counted.clear();
        self.locked_out.clear();
        self.buzzes.clear();
        self.joins_next.clear();
        self.question_end = None;
        self.auto_step_from = None;
        self.step_held = false;
        self.leaderboard_visible = false;
        self.video_plays = 0;
        self.awaiting_reading = false;
        if phase == Phase::Question(QuestionStep::Ready) {
            self.askings = self.askings.saturating_add(1);
        }
        self.slide = index;
        self.phase = phase;
        vec![self.lights_now()]
    }
}
