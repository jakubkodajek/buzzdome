//! Simulated shows for tests. A seeded generator writes random quizzes and
//! plays them as a quizmaster, a show thread and up to `MAX_BUZZERS` buzzers
//! would, and `Show::step` checks after every command the rules a live
//! event depends on (`Show::check`). A failure names its seed, so
//! `SOAK_SEED=<seed>` replays exactly that show.
//!
//! The generator gives the core what the app can give it: the quizmaster's
//! buttons (mostly the ones `Game::controls` offers, sometimes any), presses
//! from any buzzer in bursts and late, time up from the show thread, team
//! edits with odd names, score changes, and crashes followed by a resume.
//!
//! Commands are stamped with the sim's show clock, but a press now and then
//! keeps an earlier time, up to `PRESS_GRACE_MS` and half a second more
//! before it (`Show::received_at`): a receiver's press keeps its report time
//! and can reach the show thread after a later command (a pause or resume, a
//! verdict, time up). So the journal holds presses older than commands
//! applied before them, and the core's rules for when a press was received
//! (`Clock::takes_press_at`, the grace after time up, a press received while
//! paused and applied after the resume) are played and replayed too.

use quiz_core::{
    AllAnswered, AnswerMode, Button, Command, CorrectAnswer, Effect, Game, GameError, Light, NextStep, Phase, Question, QuestionStep, Quiz,
    QuizSettings, ReadAloud, ReadPart, ShapeChange, Slide, SlideContent, Stamped, VideoClip, FULL_SHARE, MAX_AFTER_REVEAL_DELAY_S, MAX_ALL_ANSWERED_DELAY_S, MAX_ANSWERS, MAX_EVERYONE_ANSWERS,
    MAX_JOKERS, MAX_POINTS, MAX_TEAMS, MIN_EVERYONE_ANSWERS, PRESS_GRACE_MS, REPLAYS_AS_PLAYED_FROM, RULES_VERSION,
};
use quiz_core::game::same_name;
use std::collections::{BTreeMap, BTreeSet};

/// The most buzzers a show is planned for (specification, BZ-1).
pub const MAX_BUZZERS: u16 = 50;

/// A small seeded generator (SplitMix64), so a failing show replays from its seed.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number in `range` (inclusive).
    pub fn between(&mut self, low: u64, high: u64) -> u64 {
        low + self.next_u64() % (high - low + 1)
    }

    /// An index below `len` (which must not be 0).
    pub fn index(&mut self, len: usize) -> usize {
        (self.next_u64() % len as u64) as usize
    }

    /// True `percent` times in a hundred.
    pub fn chance(&mut self, percent: u64) -> bool {
        self.next_u64() % 100 < percent
    }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.index(items.len())]
    }
}

const BUTTONS: [Button; 5] = [Button::A, Button::B, Button::C, Button::D, Button::Big];

/// Names a quizmaster may type or paste: Czech letters, spaces around,
/// case twins, blanks, and ones past `MAX_NAME_CHARS`.
fn random_name(rng: &mut Rng) -> String {
    const NAMES: [&str; 10] = ["Žluťoučký kůň", "žluťoučký KŮŇ", "Tým 1", "  Sovy  ", "", "   ", "Ostrava", "ŘEŘICHA", "a", "Ďábelské ůčko"];
    match rng.between(0, 9) {
        0 => "Příliš dlouhé jméno ".repeat(rng.between(3, 8) as usize),
        1 => format!("Team {}", rng.between(1, 60)),
        _ => rng.pick(&NAMES).to_string(),
    }
}

/// A random quiz the editor could save: every slide type, both answer
/// modes, 0 to `MAX_ANSWERS` answers, part shares, untimed and timed
/// clocks, rising and falling points, videos, a final slide or none, and
/// every step the show can take once everyone answered.
pub fn random_quiz(rng: &mut Rng) -> Quiz {
    let count = rng.between(1, 14) as usize;
    let mut slides = Vec::with_capacity(count + 1);
    for n in 0..count {
        let id = format!("s{n}");
        let content = match rng.between(0, 9) {
            0 => SlideContent::Billboard { title: format!("Kolo {n}"), text: "Text".into() },
            1 => SlideContent::Explanation { text: "Vysvětlení".into() },
            2 => SlideContent::EndOfRound { title: "Konec kola".into() },
            3 if rng.chance(30) => SlideContent::Final { title: "Finále".into() },
            _ => SlideContent::Question(random_question(rng, n)),
        };
        let mut slide = Slide::new(id, content);
        let plays_video = matches!(slide.content, SlideContent::Billboard { .. } | SlideContent::Explanation { .. } | SlideContent::Question(_));
        if plays_video && rng.chance(15) {
            slide.video = Some(serde_json::from_value::<VideoClip>(serde_json::json!({ "file": "media/clip.mp4", "autoplay": rng.chance(50) })).unwrap());
        }
        slides.push(slide);
    }
    if rng.chance(25) {
        slides.push(Slide::new("final", SlideContent::Final { title: "Výsledky".into() }));
    }
    let mut quiz = Quiz::new("Simulace", slides);
    quiz.settings = QuizSettings {
        start_on_next: rng.chance(30),
        all_answered: *rng.pick(&[AllAnswered::Wait, AllAnswered::Reveal, AllAnswered::NextSlide]),
        all_answered_delay_s: rng.between(0, u64::from(MAX_ALL_ANSWERED_DELAY_S)) as u8,
        next_after_reveal: rng.chance(30),
        next_after_reveal_delay_s: rng.between(0, u64::from(MAX_AFTER_REVEAL_DELAY_S)) as u8,
        run_clock_out: rng.chance(30),
        hide_answer: rng.chance(30),
        change_answer: rng.chance(30),
        one_buzz: rng.chance(30),
        no_answer_penalty: rng.chance(30),
        hide_buzz_points: rng.chance(30),
        answer_chart: rng.chance(30),
        jokers: if rng.chance(50) { rng.between(1, u64::from(MAX_JOKERS)) as u8 } else { 0 },
        // The voice is the Director's alone; only whether the clock waits for it changes the show.
        read_aloud: *rng.pick(&[ReadAloud::Off, ReadAloud::Question]),
        clock_after_reading: rng.chance(50),
        read_correct_answer: rng.chance(50),
        read_info_slides: rng.chance(50),
        ..QuizSettings::default()
    };
    // Now and then the show opens on a welcome screen.
    quiz.welcome.on = rng.chance(30);
    // Its intro video then sometimes plays its own sound in place of the music.
    if quiz.welcome.on && rng.chance(50) {
        quiz.welcome.intro = Some("media/intro.mp4".into());
        quiz.welcome.intro_sound = rng.chance(50);
    }
    if let Err(errors) = quiz.validate() {
        panic!("the generator wrote a quiz the editor would refuse: {errors:?}");
    }
    quiz
}

fn random_question(rng: &mut Rng, n: usize) -> Question {
    let mode = if rng.chance(50) { AnswerMode::Everyone } else { AnswerMode::FastestFinger };
    let answer_count = match mode {
        AnswerMode::Everyone => rng.between(MIN_EVERYONE_ANSWERS as u64, MAX_EVERYONE_ANSWERS as u64) as usize,
        AnswerMode::FastestFinger => rng.between(0, MAX_ANSWERS as u64) as usize,
    };
    let answers: Vec<String> = (0..answer_count).map(|a| format!("Odpověď {a}")).collect();
    let mut correct = Vec::new();
    for answer in 0..answer_count {
        let first = answer == 0 && mode == AnswerMode::Everyone;
        if first || rng.chance(25) {
            let share = if mode == AnswerMode::Everyone && rng.chance(40) { rng.between(1, u64::from(FULL_SHARE)) as u8 } else { FULL_SHARE };
            correct.push(CorrectAnswer { answer, share });
        }
    }
    let points = match rng.between(0, 9) {
        0 => MAX_POINTS,
        1 => -(rng.between(0, 500) as i32),
        _ => rng.between(0, 500) as i32,
    };
    Question {
        text: format!("Otázka {n}?"),
        mode,
        answers,
        correct,
        time_limit_s: match rng.between(0, 9) {
            0 => 0,
            1 => 1,
            _ => rng.between(2, 40) as u32,
        },
        points,
        points_end: rng.chance(40).then(|| rng.between(0, 300) as i32),
        penalty: if rng.chance(50) { rng.between(0, 100) as i32 } else { 0 },
        read_as: String::new(),
    }
}

/// `quiz` as its writer may have saved it while a show of it ran: texts,
/// points, clocks and right answers changed, the slides kept, and now and
/// then its reading (`read_aloud`, `clock_after_reading`, reading the
/// right answer and info slides out), `start_on_next`, the steps taken by
/// themselves (`all_answered`, `next_after_reveal` and their waits), the
/// jokers (which a show from rules version 9 trims, `Game::trim_jokers`)
/// and the rules a question plays by (`one_buzz`, `change_answer`,
/// `no_answer_penalty`, `run_clock_out`) changed too; now and then with a slide more or less,
/// or with slides moved, or one removed and another added, keeping each
/// place's shape, which a show refuses (`Quiz::shape_change`).
pub fn edited_quiz(quiz: &Quiz, rng: &mut Rng) -> Quiz {
    let mut edited = quiz.clone();
    if rng.chance(10) {
        if rng.chance(50) || edited.slides.len() < 2 {
            edited.slides.push(Slide::new(format!("added-{}", edited.slides.len()), SlideContent::Explanation { text: "Přidáno".into() }));
        } else {
            edited.slides.pop();
        }
        return edited;
    }
    if rng.chance(8) && !edited.slides.is_empty() {
        moved_slides(&mut edited, rng);
        return edited;
    }
    for (n, slide) in edited.slides.iter_mut().enumerate() {
        let SlideContent::Question(question) = &mut slide.content else { continue };
        if !rng.chance(40) {
            continue;
        }
        let fresh = random_question(rng, n);
        question.text = format!("{} (upraveno)", question.text);
        (question.time_limit_s, question.points, question.points_end, question.penalty) = (fresh.time_limit_s, fresh.points, fresh.points_end, fresh.penalty);
        if !question.answers.is_empty() && rng.chance(50) {
            let answer = rng.index(question.answers.len());
            question.correct = vec![CorrectAnswer { answer, share: FULL_SHARE }];
        }
    }
    if rng.chance(20) {
        edited.settings.read_aloud = [ReadAloud::Off, ReadAloud::Question, ReadAloud::QuestionAndAnswers][rng.index(3)];
    }
    if rng.chance(20) {
        edited.settings.clock_after_reading = !edited.settings.clock_after_reading;
    }
    if rng.chance(20) {
        edited.settings.start_on_next = !edited.settings.start_on_next;
    }
    // The steps the show takes by itself, which a resume with the edits holds (`resume_show`).
    if rng.chance(20) {
        edited.settings.all_answered = *rng.pick(&[AllAnswered::Wait, AllAnswered::Reveal, AllAnswered::NextSlide]);
        edited.settings.all_answered_delay_s = rng.between(0, u64::from(MAX_ALL_ANSWERED_DELAY_S)) as u8;
    }
    if rng.chance(20) {
        edited.settings.next_after_reveal = !edited.settings.next_after_reveal;
        edited.settings.next_after_reveal_delay_s = rng.between(0, u64::from(MAX_AFTER_REVEAL_DELAY_S)) as u8;
    }
    if rng.chance(20) {
        edited.settings.jokers = rng.between(0, u64::from(MAX_JOKERS)) as u8;
    }
    let settings = &mut edited.settings;
    for switch in [
        &mut settings.one_buzz,
        &mut settings.change_answer,
        &mut settings.no_answer_penalty,
        &mut settings.run_clock_out,
        &mut settings.read_correct_answer,
        &mut settings.read_info_slides,
    ] {
        if rng.chance(10) {
            *switch = !*switch;
        }
    }
    edited
}

/// Moves `quiz`'s slides keeping each place's shape: two slides of the
/// same shape swapped, or else one removed and another of its shape added
/// at the end (always possible with the last slide).
fn moved_slides(quiz: &mut Quiz, rng: &mut Rng) {
    let original = quiz.clone();
    let same_shape = |edited: &Quiz| matches!(original.shape_change(edited), Some(ShapeChange::SlideMoved { .. }));
    let len = quiz.slides.len();
    if rng.chance(50) {
        for _ in 0..8 {
            let (a, b) = (rng.index(len), rng.index(len));
            quiz.slides.swap(a, b);
            if same_shape(quiz) {
                return;
            }
            quiz.slides.swap(a, b);
        }
    }
    let at = if rng.chance(50) { rng.index(len) } else { len - 1 };
    for removed in [at, len - 1] {
        let mut slide = quiz.slides.remove(removed);
        slide.id = format!("replaced-{}", rng.next_u64());
        quiz.slides.push(slide);
        if same_shape(quiz) {
            return;
        }
        *quiz = original.clone();
    }
    unreachable!("the last slide removed and added again under another id keeps every place's shape");
}

/// The step commands the Director's buttons give.
fn step_commands(game: &Game, rng: &mut Rng) -> Vec<Command> {
    let slides = game.quiz().slides.len();
    vec![
        Command::Next,
        Command::JudgeRight,
        Command::JudgeWrong,
        Command::PauseClock,
        Command::ResumeClock,
        Command::CloseQuestion,
        Command::RestartQuestion,
        Command::ReadingDone { slide: game.slide_index() },
        Command::PlayVideo,
        Command::GoToFinal,
        Command::GoTo { slide: rng.index(slides + 2) },
        Command::StartOver,
        Command::ResetScores,
    ]
}

/// How often a quizmaster presses a step button the Director offers:
/// mostly Next and the verdicts, now and then a jump.
fn quizmaster_weight(command: &Command) -> u64 {
    match command {
        Command::Next => 50,
        Command::JudgeRight | Command::JudgeWrong => 20,
        Command::ResumeClock => 12,
        Command::PauseClock => 8,
        Command::CloseQuestion => 6,
        Command::ReadingDone { .. } => 10,
        Command::RestartQuestion | Command::PlayVideo => 4,
        Command::GoTo { .. } => 3,
        _ => 1,
    }
}

/// Whether `Game::controls` offers `command` now (`None`: not a step command).
fn offered(game: &Game, command: &Command) -> Option<bool> {
    let c = game.controls();
    Some(match command {
        Command::Next => c.next,
        Command::JudgeRight | Command::JudgeWrong => c.judge,
        Command::PauseClock => c.pause_clock,
        Command::ResumeClock => c.resume_clock,
        Command::CloseQuestion => c.close_question,
        Command::RestartQuestion => c.restart_question,
        // Not a button: the Director sends it whenever a reading ends, and the show ignores one it does not wait for.
        Command::ReadingDone { slide } => return (c.reading_done && *slide == game.slide_index()).then_some(true),
        Command::PlayVideo => c.play_video,
        Command::GoToFinal => c.go_to_final,
        Command::StartOver => c.start_over,
        Command::ResetScores => c.go_to,
        Command::GoTo { slide } => c.go_to && *slide < game.quiz().slides.len(),
        Command::SetJoker { buzzer, on } => c.set_joker && game.can_set_joker(*buzzer, *on),
        _ => return None,
    })
}

/// How hard a show is played.
#[derive(Debug, Clone, Copy)]
pub struct Plan {
    /// Commands and presses per show.
    pub steps: usize,
    /// Replay the whole journal and compare every this many steps (it costs
    /// the journal's length each time).
    pub replay_every: usize,
}

impl Default for Plan {
    fn default() -> Plan {
        Plan { steps: 400, replay_every: 25 }
    }
}

/// One simulated show: the game, its journal as the app keeps it (only
/// commands the game took), and what `check` compares against.
#[derive(Debug, Clone)]
pub struct Show {
    pub game: Game,
    /// The quiz the show began with, which its journal replays from: the
    /// game's own may since be one saved later (`Command::TakeQuiz`).
    pub begun: Quiz,
    pub journal: Vec<Stamped>,
    /// The show clock, in milliseconds; it never goes back within a run. A
    /// press may be stamped a little before it (`received_at`), so the
    /// journal's times need not rise.
    pub now: u64,
    pub buzzers: u16,
    /// Each player's score when the current question was entered, plus the
    /// quizmaster's own changes since (`AdjustScore`, which are not the
    /// question's), in a wider type so the sum is exact. None once a score
    /// came near the ends of `i32` in this question, where adding saturates
    /// (by design).
    baseline: Option<BTreeMap<u16, i64>>,
    /// Whether every score is still exactly what the show's results add up
    /// to (`check_results`): false once a score or a change by hand came near
    /// the ends of `i32`, where adding saturates, until the scores are reset.
    results_exact: bool,
    /// The light each buzzer shows: the last the show's effects gave it,
    /// or the show's own (`Game::lights`) since it was resumed.
    shown: BTreeMap<u16, Light>,
    /// What the quizmaster last switched reading the right answer and the
    /// info slides out to (`Command::SetReading`), which a quiz taken later
    /// keeps; None while the show reads as its quiz says.
    switched_reading: [Option<bool>; 2],
}

/// The parts the quizmaster switches reading out for, in the order of `Show::switched_reading`.
const READ_PARTS: [ReadPart; 2] = [ReadPart::CorrectAnswer, ReadPart::InfoSlides];

/// A command the show took or refused, for `check` and for the caller.
pub struct Stepped {
    pub stamped: Stamped,
    pub result: Result<Vec<Effect>, GameError>,
}

impl Show {
    pub fn new(quiz: Quiz, buzzers: u16) -> Show {
        Show::under(quiz, buzzers, RULES_VERSION)
    }

    /// A new show run under an older `rules_version`, as a show begun
    /// before an update goes on after it (`Game::replay`).
    pub fn under(quiz: Quiz, buzzers: u16, rules_version: u32) -> Show {
        Show {
            game: Game::replay(quiz.clone(), &[], rules_version),
            begun: quiz,
            journal: Vec::new(),
            now: 1_000,
            buzzers,
            baseline: Some(BTreeMap::new()),
            results_exact: true,
            shown: BTreeMap::new(),
            switched_reading: [None; 2],
        }
    }

    /// Applies `command` at the current time (`apply_at`).
    pub fn apply(&mut self, command: Command) -> Stepped {
        self.apply_at(command, self.now)
    }

    /// Applies `command` stamped `at_ms` as the app does: a press that
    /// changes nothing is neither applied nor journaled (`Game::ignores`),
    /// anything else is applied and journaled if the game takes it. Checks
    /// every rule (`check`) on the way.
    pub fn apply_at(&mut self, command: Command, at_ms: u64) -> Stepped {
        let stamped = Stamped { at_ms, command };
        let before = self.game.clone();
        let ignored = before.ignores(&stamped);
        let result = if ignored { Ok(vec![]) } else { self.game.apply(&stamped) };
        if result.is_ok() && !ignored {
            self.track_baseline(&before, &stamped.command);
            self.journal.push(stamped.clone());
            if let Command::SetReading { part, on } = &stamped.command {
                let switched = READ_PARTS.iter().position(|p| p == part).expect("a part read out");
                self.switched_reading[switched] = Some(*on);
            }
        }
        if let Ok(effects) = &result {
            self.shown.extend(Effect::lights(effects));
        }
        self.check(&before, &stamped, ignored, &result);
        Stepped { stamped, result }
    }

    /// What the show thread does on its tick: time up, or the step the
    /// quiz's settings take once everyone answered, if due.
    pub fn tick(&mut self) {
        if let Some(command) = self.game.due_command(self.now) {
            let stepped = self.apply(command);
            assert!(stepped.result.is_ok(), "a due command was refused: {:?}", stepped.result);
        }
    }

    /// The show as the app rebuilds it after a crash: replayed from the
    /// journal, with a question that was in play restarted and a step
    /// coming by itself held (journaled too).
    pub fn crash_and_resume(&mut self) {
        let replayed = Game::replay(self.begun.clone(), &self.journal, self.game.rules_version());
        assert_eq!(replayed, self.game, "the journal does not rebuild the show the windows saw");
        // A resumed show lights every buzzer as the show has it.
        self.shown = self.game.lights().into_iter().collect();
        // A restarted run's clock may read earlier than the last command (the system clock went back).
        if self.journal.last().is_some() && self.now > 5_000 && self.now.is_multiple_of(3) {
            self.now -= 3_000;
        }
        if let Some(command) = self.game.recovery_command() {
            let stepped = self.apply(command);
            assert!(stepped.result.is_ok(), "the recovery command was refused: {:?}", stepped.result);
            // Not `controls().restart_question`: before rules version 4 a closed question restarts too.
            let in_play = matches!(self.game.phase(), Phase::Question(QuestionStep::Running { .. } | QuestionStep::Buzzed { .. }));
            assert!(!in_play, "a question is still in play after the recovery");
        }
        assert_eq!(self.game.view(self.now).auto_step, None, "a step comes by itself right after the recovery");
    }

    /// Asserts that the whole journal rebuilds the current game.
    pub fn assert_replays(&self) {
        let replayed = Game::replay(self.begun.clone(), &self.journal, self.game.rules_version());
        assert_eq!(replayed, self.game, "replaying the journal gave another show");
    }

    /// The rules every step keeps.
    fn check(&self, before: &Game, stamped: &Stamped, ignored: bool, result: &Result<Vec<Effect>, GameError>) {
        let after = &self.game;
        if ignored || result.is_err() {
            assert_eq!(after, before, "an ignored or refused command changed the show: {stamped:?} -> {result:?}");
        }
        if let Command::Press { .. } = stamped.command {
            assert!(result.is_ok(), "a press must never fail: {result:?}");
            if !ignored {
                assert_ne!(after, before, "a press that was not ignored changed nothing: {stamped:?}");
            }
        }
        if let Some(offered) = offered(before, &stamped.command) {
            assert_eq!(offered, result.is_ok(), "controls offered {offered} but apply gave {result:?} for {:?} in {:?}", stamped.command, before.phase());
        }
        if let Ok(effects) = result {
            for effect in effects {
                if let Effect::Lights { lights } = effect {
                    for (buzzer, _) in lights {
                        assert!(after.players().any(|p| p.buzzer == *buzzer), "a light for buzzer {buzzer}, which is not in the show");
                    }
                }
            }
        }
        // Every buzzer ready in a fastest-finger round that begins showed
        // another light just before: the buzzes are ordered by the buzzers'
        // timers, and an Enjoy 303S buzzer's starts again only when its
        // colour changes (docs/design.md, 2.6). While the round goes on,
        // buzzers turn ready again all together (a round that went on after
        // a wrong buzz, before rules version 8) or none does (a queue of
        // buzzes, `Game::queues_buzzes`), so no timer counts from another
        // moment than the others'. A change can light the buzzers more than
        // once (`Effect::light_frames`): what counts is the light each
        // showed before the last time.
        if after.buzzer_mode().takes_buzzes() {
            let mut was: BTreeMap<_, _> = before.lights().into_iter().collect();
            let frames = result.as_ref().map(|effects| Effect::light_frames(effects)).unwrap_or_default();
            for frame in frames.iter().take(frames.len().saturating_sub(1)) {
                was.extend(frame.iter().copied());
            }
            let ready: Vec<_> = after.lights().into_iter().filter(|&(_, light)| light == Light::Ready).map(|(buzzer, _)| buzzer).collect();
            let fresh: Vec<_> = ready.iter().copied().filter(|buzzer| was.get(buzzer) != Some(&Light::Ready)).collect();
            if !before.buzzer_mode().takes_buzzes() {
                assert_eq!(fresh, ready, "a buzzer was ready already as a round began: {stamped:?}");
            } else if after.rules_version() >= 5 {
                // Before rules version 5 a player who joined in a round played in it at once.
                assert!(fresh.is_empty() || fresh == ready, "buzzers {fresh:?} of {ready:?} turned ready anew in a round: {stamped:?}");
            }
        }
        // Every player's buzzer shows a light, and a switched-off player's
        // shows locked, whatever happened to their press.
        for player in after.players() {
            let shown = self.shown.get(&player.buzzer);
            assert!(shown.is_some(), "buzzer {} joined with no light: {stamped:?}", player.buzzer);
            if !player.enabled {
                assert_eq!(shown, Some(&Light::Locked), "buzzer {} is switched off but lit: {stamped:?}", player.buzzer);
            }
        }
        // Every buzzer shows the light the show has for it now: the lights
        // sent since the show began or resumed add up to `Game::lights`.
        for (buzzer, light) in after.lights() {
            let shown = self.shown.get(&buzzer);
            // The one light that lags on purpose: a buzz judged wrong that
            // closed the question keeps its buzzer wrong until the reveal,
            // though the closed step has it dark (`Game::judge`).
            let wrong_until_reveal = after.phase() == &Phase::Question(QuestionStep::Closed)
                && light == Light::Off
                && shown == Some(&Light::Wrong)
                && after.locked_out().contains(&buzzer);
            if wrong_until_reveal {
                continue;
            }
            assert_eq!(
                shown,
                Some(&light),
                "buzzer {buzzer} shows {shown:?} but the show has {light:?}: {stamped:?}, {:?} -> {:?}",
                before.phase(),
                after.phase()
            );
        }
        // A question begins to wait for its reading only while the show
        // reads: switched off, nothing would ever read it.
        let unread = |game: &Game| game.controls().reading_done && game.read_aloud() == ReadAloud::Off;
        assert!(
            before.controls().reading_done || !after.controls().reading_done || after.read_aloud() != ReadAloud::Off,
            "a question began to wait for a reading the show does not do: {stamped:?}"
        );
        // The one way to wait for a reading the show does not do: a quiz
        // that reads less, taken while the question waits (the quizmaster
        // did not switch reading). The core keeps that wait; the Director
        // ends it (it sends `readingDone` when nothing reads) and Next
        // starts the question. No other command may bring it about.
        let taken = matches!(stamped.command, Command::TakeQuiz { .. }) && result.is_ok();
        assert!(
            !unread(after) || taken || unread(before),
            "a question waits for a reading the show does not do: {stamped:?} in {:?}",
            before.phase()
        );
        // From rules version 9 a clock the quizmaster paused runs again
        // only on their Resume (`Clock::quizmaster_paused`): not after a
        // buzz judged wrong, nor when the judged player is switched off.
        let quizmaster_paused = before.clock().is_some_and(|clock| clock.quizmaster_paused);
        let runs = after.clock().is_some_and(|clock| clock.is_running());
        if after.rules_version() >= 9 && quizmaster_paused && runs && after.slide_index() == before.slide_index() {
            assert_eq!(stamped.command, Command::ResumeClock, "a clock the quizmaster paused runs again without their Resume");
        }
        // From rules version 9 a leaderboard on the projector holds every
        // step the show would take by itself: the one pending as it opened,
        // and one that would begin while it is up.
        if after.rules_version() >= 9 && after.leaderboard_visible() {
            assert_eq!(after.view(self.now).auto_step, None, "a step comes by itself under the leaderboard: {stamped:?}");
        }
        if let (Command::SetReadAloud { read_aloud }, Ok(_)) = (&stamped.command, result) {
            assert_eq!(after.read_aloud(), *read_aloud, "the switch did not take: {stamped:?}");
        }
        if let (Command::SetReading { part, on }, Ok(_)) = (&stamped.command, result) {
            assert_eq!(after.reads(*part), *on, "the switch did not take: {stamped:?}");
        }
        // The quizmaster's switches of reading out stand whatever follows,
        // also a quiz taken since; without one the show reads as its quiz says.
        for (part, switched) in READ_PARTS.iter().zip(self.switched_reading) {
            let settings = &after.quiz().settings;
            let quiz_says = match part {
                ReadPart::CorrectAnswer => settings.read_correct_answer,
                ReadPart::InfoSlides => settings.read_info_slides,
            };
            assert_eq!(after.reads(*part), switched.unwrap_or(quiz_says), "reading {part:?} out after {stamped:?}");
        }
        if let (Command::TakeQuiz { .. }, Ok(_)) = (&stamped.command, result) {
            check_jokers_taken(before, after);
        }
        // From rules version 10 a name is on one buzzer at most: a player
        // added, renamed or paired under another's name takes it from them.
        if after.rules_version() >= 10 {
            let named: Vec<_> = after.players().filter(|p| !p.name.is_empty()).collect();
            for (i, a) in named.iter().enumerate() {
                for b in &named[i + 1..] {
                    assert!(!same_name(&a.name, &b.name), "buzzers {} and {} are both named {:?}: {stamped:?}", a.buzzer, b.buzzer, a.name);
                }
            }
        }
        if result.is_ok() {
            check_ends_alike(before, after, stamped, result);
            check_joker_before_question(before, after, stamped);
        }
        self.check_view(after);
        self.check_scores(after, stamped);
        self.check_results(after, stamped);
    }

    /// Every point a player has is in the show's results: what the questions
    /// asked gave them, by round, and what the quizmaster added by hand; and
    /// their answering time is that of their right answers there.
    fn check_results(&self, game: &Game, stamped: &Stamped) {
        let results = game.show_results();
        serde_json::to_string(&results).expect("the results do not serialize");
        assert_eq!(results.players.len(), game.players().count());
        for player in &results.players {
            let marks = || game.asked().filter_map(|asked| asked.marks.get(&player.buzzer));
            let time: u64 = marks().map(|mark| mark.answer_ms()).sum();
            assert_eq!(time, player.total_answer_ms, "buzzer {}: answering time after {stamped:?}", player.buzzer);
            if self.results_exact {
                let given: i64 = marks().map(|mark| i64::from(mark.points)).sum();
                assert_eq!(given, player.rounds.iter().map(|&points| i64::from(points)).sum::<i64>(), "buzzer {}: rounds", player.buzzer);
                assert_eq!(given + i64::from(player.adjusted), i64::from(player.score), "buzzer {}: score after {stamped:?}", player.buzzer);
            }
        }
    }

    /// What the windows get must describe the game consistently, and serialize.
    fn check_view(&self, game: &Game) {
        let view = game.view(self.now);
        serde_json::to_string(&view).expect("the view does not serialize");
        assert_eq!(view.controls, game.controls());
        let enabled = game.players().filter(|p| p.enabled).count();
        assert_eq!(view.enabled_count, enabled);
        assert!(view.answered_count <= view.enabled_count, "{} answered of {} enabled", view.answered_count, view.enabled_count);
        let step = match game.phase() {
            Phase::Question(step) => Some(step),
            _ => None,
        };
        let over = matches!(step, Some(QuestionStep::Closed | QuestionStep::Revealed { .. }));
        if view.answer_counts.is_some() || view.results.is_some() {
            assert!(over, "answer counts or results before the question closed: {:?}", game.phase());
        }
        match step {
            Some(QuestionStep::Buzzed { buzzer, .. }) => assert_eq!(view.buzzed, Some(*buzzer)),
            _ => assert_eq!(view.buzzed, None),
        }
        for player in &view.players {
            assert_eq!(player.rank.is_some(), player.enabled, "rank of buzzer {}", player.buzzer);
        }
        // The view's places are the game's (`Game::ranking`), best first: the
        // first is 1, a player shares the place above or takes its own in the
        // order (1, 1, 3), and a better place never has a lower score.
        let ranking = game.ranking();
        assert_eq!(ranking.len(), enabled);
        for (i, &(place, player)) in ranking.iter().enumerate() {
            let rank = view.players.iter().find(|p| p.buzzer == player.buzzer).and_then(|p| p.rank);
            assert_eq!(rank, Some(place), "rank of buzzer {}", player.buzzer);
            let Some(&(above_place, above)) = i.checked_sub(1).and_then(|above| ranking.get(above)) else {
                assert_eq!(place, 1, "the best place is not 1");
                continue;
            };
            assert!(place == above_place || place == i + 1, "place {place} after place {above_place} as number {}", i + 1);
            assert!(above.score >= player.score, "place {above_place} scores {} and place {place} scores {}", above.score, player.score);
            assert!(place != above_place || above.score == player.score, "a shared place {place} with scores {} and {}", above.score, player.score);
        }
        if let Some(clock) = game.clock_view(self.now) {
            if let (Some(limit), Some(remaining)) = (clock.limit_ms, clock.remaining_ms) {
                assert!(remaining <= limit && clock.elapsed_ms <= limit);
            }
        }
        if let Some(slide) = game.current_slide() {
            assert!(game.quiz().slides.iter().any(|s| s.id == slide.id));
        }
        // The intro video's sound and the music never play together.
        assert_eq!(view.intro_sound, game.intro_sound());
        if view.intro_sound {
            assert!(view.music.is_none() && game.phase() == &Phase::Welcome, "the intro sounds with {:?} in {:?}", view.music, game.phase());
        }
    }

    /// While a question is on screen, every point a player won or lost in it
    /// is in its score changes (`Game::delta`), which a restart takes back.
    fn check_scores(&self, game: &Game, stamped: &Stamped) {
        let Some(baselines) = &self.baseline else { return };
        if !matches!(game.phase(), Phase::Question(_)) {
            return;
        }
        for player in game.players() {
            let baseline = baselines.get(&player.buzzer).copied().unwrap_or(0);
            let delta = i64::from(game.delta(player.buzzer).unwrap_or(0));
            assert_eq!(
                i64::from(player.score),
                baseline + delta,
                "buzzer {}: score {} is not its score before the question ({baseline}) and the question's change ({delta}) after {stamped:?}",
                player.buzzer,
                player.score
            );
        }
    }

    /// Keeps `baseline` and `results_exact` after `command` changed the show from `before`.
    fn track_baseline(&mut self, before: &Game, command: &Command) {
        // Score changes start afresh where the show entered a slide (`Game::enter`), also a
        // question that closed before, which comes back with its answer shown, and once the
        // scores were reset.
        let jumped = matches!(command, Command::GoTo { .. } | Command::GoToFinal | Command::RestartQuestion | Command::StartOver | Command::ResetScores);
        let entered = jumped || before.before_slides() || before.slide_index() != self.game.slide_index();
        if entered {
            self.baseline = Some(self.game.players().map(|p| (p.buzzer, i64::from(p.score))).collect());
        } else if let (Some(baselines), Command::AdjustScore { buzzer, delta }) = (&mut self.baseline, command) {
            *baselines.entry(*buzzer).or_default() += i64::from(*delta);
        }
        if near_the_limits(&self.game) {
            self.baseline = None;
        }
        if matches!(command, Command::ResetScores | Command::StartOver) {
            self.results_exact = true;
        }
        if near_the_limits(&self.game) || self.game.players().any(|p| p.adjusted.unsigned_abs() > (i32::MAX as u32) / 4) {
            self.results_exact = false;
        }
    }

    /// The next thing that happens in the show, as the app would give it.
    pub fn random_command(&mut self, rng: &mut Rng) -> Command {
        let game = &self.game;
        match rng.between(0, 99) {
            // The quizmaster presses a button the Director shows.
            // At the end the quizmaster may go back to any slide (a replay, a rehearsal).
            0..=34 if show_over(game) => {
                Command::GoTo { slide: rng.index(game.quiz().slides.len()) }
            }
            0..=34 => {
                let offered: Vec<(Command, u64)> = step_commands(game, rng)
                    .into_iter()
                    .filter(|c| offered(game, c) == Some(true))
                    .map(|c| {
                        let weight = quizmaster_weight(&c);
                        (c, weight)
                    })
                    .collect();
                let total: u64 = offered.iter().map(|(_, weight)| weight).sum();
                let mut roll = rng.between(0, total.max(1) - 1);
                for (command, weight) in offered {
                    if roll < weight {
                        return command;
                    }
                    roll -= weight;
                }
                Command::Next
            }
            // A buzzer, mostly one of the show's, now and then any number.
            35..=69 => {
                let buzzer = if rng.chance(97) { rng.between(1, u64::from(self.buzzers)) as u16 } else { rng.next_u64() as u16 };
                Command::Press { buzzer, button: *rng.pick(&BUTTONS) }
            }
            // Any step command, offered or not (a key, a stale window).
            70..=79 => {
                let any = step_commands(game, rng);
                rng.pick(&any).clone()
            }
            // Teams and scores.
            80..=94 => {
                let buzzer = rng.between(1, u64::from(self.buzzers) + 2) as u16;
                match rng.between(0, 8) {
                    0 => Command::AddPlayer { buzzer, name: random_name(rng) },
                    1 => Command::RenamePlayer { buzzer, name: random_name(rng) },
                    2 => Command::PairTeam { buzzer, name: random_name(rng) },
                    3 => {
                        let count = if rng.chance(5) { MAX_TEAMS + 1 } else { rng.between(0, 12) as usize };
                        Command::SetTeams { names: (0..count).map(|n| if rng.chance(70) { format!("Team {n}") } else { random_name(rng) }).collect() }
                    }
                    4 => Command::SetPlayerEnabled { buzzer, enabled: rng.chance(60) },
                    5 | 6 => Command::SetJoker { buzzer, on: rng.chance(70) },
                    _ => {
                        let delta = if rng.chance(3) { *rng.pick(&[i32::MAX, i32::MIN, MAX_POINTS * 10]) } else { rng.between(0, 200) as i32 - 100 };
                        Command::AdjustScore { buzzer, delta }
                    }
                }
            }
            _ => match rng.between(0, 4) {
                0 => Command::ShowLeaderboard { visible: rng.chance(50) },
                // The quizmaster's quick switch of reading out, also while a question waits for its reading.
                3 if rng.chance(50) => Command::SetReadAloud { read_aloud: *rng.pick(&[ReadAloud::Off, ReadAloud::Question, ReadAloud::QuestionAndAnswers]) },
                // Its switches of reading the right answer and info slides out.
                3 => Command::SetReading { part: *rng.pick(&[ReadPart::CorrectAnswer, ReadPart::InfoSlides]), on: rng.chance(50) },
                1 => Command::PlayVideo,
                // A reading that ended late, for any slide.
                2 => Command::ReadingDone { slide: rng.index(game.quiz().slides.len() + 1) },
                // The quiz as saved since the show began, which a resumed show takes (`resume_show`).
                _ => Command::TakeQuiz { quiz: Box::new(edited_quiz(game.quiz(), rng)) },
            },
        }
    }

    /// When `command` was received: now, except for a press, which now and
    /// then keeps a report time from before commands applied already, up to
    /// `PRESS_GRACE_MS` and half a second more before now (a receiver's
    /// press on its way while the quizmaster paused, resumed or judged, or
    /// while time ran out).
    pub fn received_at(&self, command: &Command, rng: &mut Rng) -> u64 {
        if matches!(command, Command::Press { .. }) && rng.chance(30) {
            self.now.saturating_sub(rng.between(0, PRESS_GRACE_MS + 500))
        } else {
            self.now
        }
    }

    /// Moves the show clock on: mostly a moment, sometimes not at all (a
    /// burst in one millisecond), sometimes past any question's time limit,
    /// and now and then into the grace after a running clock's time up,
    /// where presses, Next and End question still find the question open
    /// (`PRESS_GRACE_MS`).
    pub fn random_wait(&mut self, rng: &mut Rng) {
        let remaining = self.game.clock().filter(|clock| clock.is_running()).and_then(|clock| clock.remaining_ms(self.now));
        if let Some(remaining) = remaining {
            if rng.chance(10) {
                self.now += remaining + rng.between(0, PRESS_GRACE_MS - 1);
                return;
            }
        }
        self.now += match rng.between(0, 99) {
            0..=19 => 0,
            20..=89 => rng.between(1, 2_500),
            90..=97 => rng.between(2_500, 45_000),
            _ => rng.between(45_000, 4_000_000),
        };
    }

    /// Plays the show to its end as a quizmaster would: the question in play
    /// is ended, buzzes judged, and Next pressed until the show is over.
    /// Fails if that takes more steps than the quiz could need.
    pub fn finish(&mut self) {
        let bound = (self.game.quiz().slides.len() + 2) * 12 + 20;
        for _ in 0..bound {
            let controls = self.game.controls();
            let command = if controls.judge {
                Command::JudgeRight
            } else if controls.close_question {
                Command::CloseQuestion
            } else if controls.next {
                Command::Next
            } else {
                assert!(!controls.restart_question, "a question in play offers no way on: {:?}", self.game.phase());
                return;
            };
            self.now += 500;
            let stepped = self.apply(command);
            assert!(stepped.result.is_ok(), "an offered command was refused at the end: {:?}", stepped.result);
        }
        panic!("the show did not end within {bound} steps: {:?}", self.game.phase());
    }
}

/// A quiz taken during the show (`Command::TakeQuiz`) keeps the jokers
/// played on questions that ended, and from rules version 9 takes back
/// those on questions not ended only beyond what its settings give a
/// player (`QuizSettings::jokers`), all of them when it gives none.
fn check_jokers_taken(before: &Game, after: &Game) {
    let ended = |game: &Game| game.played_jokers().filter(|&(slide, _)| after.question_ended(slide)).collect::<Vec<_>>();
    assert_eq!(ended(after), ended(before), "a quiz taken changed the jokers on questions that ended");
    if after.rules_version() < 9 {
        assert!(before.played_jokers().eq(after.played_jokers()), "a quiz taken changed the jokers before rules version 9");
        return;
    }
    let allowed = usize::from(after.quiz().settings.jokers);
    let players: BTreeSet<u16> = before.played_jokers().map(|(_, buzzer)| buzzer).collect();
    for buzzer in players {
        let of = |game: &Game| game.played_jokers().filter(|&(_, player)| player == buzzer).collect::<Vec<_>>();
        let (had, has) = (of(before), of(after));
        let unended = has.iter().filter(|&&(slide, _)| !after.question_ended(slide)).count();
        assert!(has.iter().all(|joker| had.contains(joker)), "buzzer {buzzer}: a quiz taken played a joker");
        if had.len() <= allowed {
            assert_eq!(has, had, "buzzer {buzzer}: a quiz taken took back a joker within the count of {allowed}");
        } else {
            assert!(unended == 0 || has.len() <= allowed, "buzzer {buzzer}: {unended} jokers on questions not ended beyond the count of {allowed}");
        }
    }
}

/// From rules version 10 Next and End question end a running question
/// alike, also in the grace after time up (`Game::end_running`).
fn check_ends_alike(before: &Game, after: &Game, stamped: &Stamped, result: &Result<Vec<Effect>, GameError>) {
    let running = matches!(before.phase(), Phase::Question(QuestionStep::Running { .. }));
    let other = match stamped.command {
        Command::Next => Command::CloseQuestion,
        Command::CloseQuestion => Command::Next,
        _ => return,
    };
    if before.rules_version() < 10 || !running {
        return;
    }
    let mut ended_otherwise = before.clone();
    let effects = ended_otherwise.apply(&Stamped { at_ms: stamped.at_ms, command: other.clone() });
    assert_eq!(&effects, result, "{other:?} ended the question otherwise than {:?}", stamped.command);
    assert_eq!(&ended_otherwise, after, "{other:?} left another show than {:?}", stamped.command);
}

/// From rules version 10 a joker can be played on every slide Next leaves
/// for a question that has not ended (SF-8), so on the slide just before
/// it (`Game::joker_slide`), an interim final ranking shown in full too.
fn check_joker_before_question(before: &Game, after: &Game, stamped: &Stamped) {
    let left_for_question = matches!(stamped.command, Command::Next)
        && before.rules_version() >= 10
        && before.controls().next_step.is_some_and(|step| matches!(step, NextStep::NextSlide | NextStep::StartQuiz))
        && matches!(after.phase(), Phase::Question(QuestionStep::Ready | QuestionStep::Running { .. }));
    if left_for_question {
        assert_eq!(before.joker_slide(), Some(after.slide_index()), "no joker could be played before the question, in {:?}", before.phase());
    }
}

/// Nothing is left to do but jump: the show is over.
fn show_over(game: &Game) -> bool {
    let c = game.controls();
    !(c.next || c.judge || c.restart_question)
}

/// A score near the ends of `i32`: adding may saturate there (by design),
/// so a sum of score changes no longer adds up exactly.
fn near_the_limits(game: &Game) -> bool {
    game.players().any(|p| p.score.unsigned_abs() > (i32::MAX as u32) / 4)
}

/// The rules a random show runs under: mostly today's, else any older
/// version whose shows still replay as played (`REPLAYS_AS_PLAYED_FROM`),
/// so the paths kept for them are played too.
pub fn random_rules_version(rng: &mut Rng) -> u32 {
    if rng.chance(60) {
        RULES_VERSION
    } else {
        rng.between(u64::from(REPLAYS_AS_PLAYED_FROM), u64::from(RULES_VERSION)) as u32
    }
}

/// Plays one random show from `seed` under `plan`, checking every rule.
pub fn play(seed: u64, plan: Plan) -> Show {
    let mut rng = Rng::new(seed);
    let quiz = random_quiz(&mut rng);
    let buzzers = if rng.chance(20) { MAX_BUZZERS } else { rng.between(1, u64::from(MAX_BUZZERS)) as u16 };
    let mut show = Show::under(quiz, buzzers, random_rules_version(&mut rng));
    for step in 1..=plan.steps {
        show.random_wait(&mut rng);
        // Time up comes on the show thread's tick, before or after the events of that moment.
        let tick_first = rng.chance(50);
        if tick_first {
            show.tick();
        }
        let burst = if rng.chance(10) { rng.between(2, u64::from(show.buzzers).max(2)) } else { 1 };
        for _ in 0..burst {
            let command = show.random_command(&mut rng);
            let at_ms = show.received_at(&command, &mut rng);
            show.apply_at(command, at_ms);
        }
        if !tick_first {
            show.tick();
        }
        if rng.chance(2) {
            show.crash_and_resume();
        }
        if step % plan.replay_every == 0 {
            show.assert_replays();
        }
    }
    show.assert_replays();
    show.finish();
    show.assert_replays();
    show
}

/// Runs `play` for every seed from `first` on, `count` of them, naming the
/// seed of a show that fails.
pub fn play_many(first: u64, count: u64, plan: Plan) {
    for seed in first..first + count {
        if let Err(panic) = std::panic::catch_unwind(|| play(seed, plan)) {
            eprintln!("simulated show failed; replay it with SOAK_SEED={seed}");
            std::panic::resume_unwind(panic);
        }
    }
}
