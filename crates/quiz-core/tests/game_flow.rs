use quiz_core::{
    AnswerMode, BuzzerMode, Button, Command, CorrectAnswer, Cue, Effect, Game, GameError, Light, Mark, NextStep, Phase, Question, QuestionStep, Quiz,
    Response, ShowPosition, Slide, SlideContent, Stamped, VideoClip, team_names, FULL_SHARE, MAX_NAME_CHARS, MAX_TEAMS, PRESS_GRACE_MS, RULES_VERSION,
};
use quiz_core::game::FINAL_LAST_STEP;
use quiz_core::view::{AnswerResults, AutoStepView, BuzzState, BuzzView};
use quiz_core::{AllAnswered, AutoStep, QuizSettings, ReadAloud, ReadPart, SoundSlot};

/// A question; a fastest-finger one is answered aloud, so the big button
/// buzzes in (`a_fastest_finger_question_with_answers_a_to_d_buzzes_with_them`).
fn question(id: &str, mode: AnswerMode) -> Slide {
    let aloud = mode == AnswerMode::FastestFinger;
    Slide::new(
        id,
        SlideContent::Question(Question {
            text: format!("{id}?"),
            mode,
            answers: if aloud { vec![] } else { vec!["A".into(), "B".into(), "C".into(), "D".into()] },
            correct: if aloud { vec![] } else { vec![CorrectAnswer::full(1)] },
            time_limit_s: 10,
            points: 100,
            points_end: Some(50),
            penalty: 20,
            read_as: String::new(),
        }),
    )
}

/// A quiz of `slides` whose questions start their clock with Next
/// (`stepped`), as most tests step through a question's start.
fn quiz(slides: Vec<Slide>) -> Quiz {
    Quiz { settings: stepped(), ..Quiz::new("Test", slides) }
}

/// The default settings but for a question's clock, which waits for Next
/// (`QuizSettings::start_on_next`); `a_question_starts_its_clock_as_it_is_shown`
/// tests the default.
fn stepped() -> QuizSettings {
    QuizSettings { start_on_next: true, ..QuizSettings::default() }
}

/// Applies commands and keeps the journal, like the app does.
struct Show {
    game: Game,
    journal: Vec<Stamped>,
}

impl Show {
    fn new(slides: Vec<Slide>) -> Show {
        Show { game: Game::new(quiz(slides)), journal: Vec::new() }
    }

    /// A show begun under `rules_version`, to test the rules it keeps.
    fn under(rules_version: u32, slides: Vec<Slide>) -> Show {
        Show { game: Game::replay(quiz(slides), &[], rules_version), journal: Vec::new() }
    }

    fn run(&mut self, at_ms: u64, command: Command) -> Result<Vec<Effect>, GameError> {
        let stamped = Stamped { at_ms, command };
        let effects = self.game.apply(&stamped)?;
        self.journal.push(stamped);
        Ok(effects)
    }

    fn press(&mut self, at_ms: u64, buzzer: u16, button: Button) -> Vec<Effect> {
        self.run(at_ms, Command::Press { buzzer, button }).unwrap()
    }

    fn score(&self, buzzer: u16) -> i32 {
        self.game.players().find(|p| p.buzzer == buzzer).unwrap().score
    }
}

fn step(game: &Game) -> QuestionStep {
    match game.phase() {
        Phase::Question(step) => step.clone(),
        other => panic!("not in a question: {other:?}"),
    }
}

#[test]
fn lobby_registers_buzzers_on_any_press() {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone)]);
    show.press(0, 3, Button::Big);
    show.press(0, 1, Button::A);
    show.press(0, 3, Button::C);
    let buzzers: Vec<u16> = show.game.players().map(|p| p.buzzer).collect();
    assert_eq!(buzzers, vec![1, 3]);
    assert_eq!(show.game.phase(), &Phase::Lobby);
}

#[test]
fn a_buzzer_joins_late_once_the_slides_began_and_only_while_unknown() {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone)]);
    assert!(!show.game.joins_late(3), "registering in the lobby is not late");
    show.press(0, 3, Button::Big);
    show.run(1_000, Command::Next).unwrap();
    assert!(show.game.joins_late(40), "an unknown buzzer once the slides began");
    assert!(!show.game.joins_late(3), "a team already playing");
    show.press(1_500, 40, Button::A);
    assert!(!show.game.joins_late(40), "joined now, so known");
    assert_eq!(show.game.players().map(|p| p.buzzer).collect::<Vec<_>>(), [3, 40]);
}

#[test]
fn the_position_counts_a_question_among_the_questions_and_another_slide_among_the_slides() {
    let mut show = Show::new(vec![
        billboard("intro"),
        question("q1", AnswerMode::Everyone),
        Slide::new("why", SlideContent::Explanation { text: "Because.".into() }),
        question("q2", AnswerMode::FastestFinger),
        billboard("thanks"),
    ]);
    assert_eq!(show.game.position(), ShowPosition::BeforeSlides);
    show.run(0, Command::Next).unwrap();
    assert_eq!(show.game.position(), ShowPosition::Slide { number: 1, count: 5 });
    show.run(0, Command::GoTo { slide: 3 }).unwrap();
    assert_eq!(show.game.position(), ShowPosition::Question { number: 2, count: 2 });
    show.run(0, Command::GoTo { slide: 2 }).unwrap();
    assert_eq!(show.game.position(), ShowPosition::Slide { number: 3, count: 5 });
    // Without a final slide, the final ranking follows the last slide.
    show.run(0, Command::GoToFinal).unwrap();
    assert_eq!(show.game.position(), ShowPosition::FinalRanking);
}

#[test]
fn a_quiz_with_a_welcome_screen_opens_on_it_and_next_goes_on_to_the_lobby() {
    let mut with_welcome = quiz(vec![question("q1", AnswerMode::Everyone), question("q2", AnswerMode::Everyone)]);
    with_welcome.welcome.on = true;
    let mut show = Show { game: Game::new(with_welcome.clone()), journal: Vec::new() };
    let game = &show.game;
    assert_eq!(game.phase(), &Phase::Welcome);
    assert!(game.before_slides() && game.current_slide().is_none() && game.previous().is_none());
    assert_eq!((game.following(), game.music(), game.stage(0)), (Some(0), Some(SoundSlot::LobbyMusic), quiz_core::Stage::Lobby));
    assert!(game.controls().next && game.controls().go_to && !game.controls().judge);

    // The buzzers are held back: a press registers nobody, lights nothing and is not journaled.
    assert!(show.game.welcome_holds_buzzers() && show.game.view(0).buzzers_held, "the Director tells the quizmaster so");
    assert_eq!(show.game.buzzer_mode(), BuzzerMode::Off);
    let early = Stamped { at_ms: 1_000, command: Command::Press { buzzer: 4, button: Button::Big } };
    assert!(show.game.ignores(&early), "the app neither journals nor shows it");
    assert_eq!(show.press(1_000, 4, Button::Big), vec![]);
    assert_eq!(show.game.players().count(), 0);
    show.journal.clear();
    let step = show.game.step_no();
    show.run(2_000, Command::Next).unwrap();
    assert_eq!(show.game.phase(), &Phase::Lobby);
    assert_ne!(show.game.step_no(), step, "a window's command for the welcome screen no longer applies");
    // Next opened the registration: the same press registers now, lit ready.
    assert!(!show.game.welcome_holds_buzzers() && !show.game.view(0).buzzers_held);
    assert_eq!(show.game.buzzer_mode(), BuzzerMode::Register);
    assert_eq!(show.press(2_500, 4, Button::Big), vec![Effect::Lights { lights: vec![(4, Light::Ready)] }]);
    assert_eq!(show.game.players().map(|p| p.buzzer).collect::<Vec<_>>(), [4]);
    show.run(3_000, Command::Next).unwrap();
    assert_eq!((show.game.phase(), show.game.slide_index()), (&Phase::Question(QuestionStep::Ready), 0));

    // A resumed show replays to where it was; starting over goes to the lobby, past the welcome screen.
    assert_eq!(Game::replay(with_welcome.clone(), &show.journal, RULES_VERSION), show.game);
    show.run(4_000, Command::StartOver).unwrap();
    assert_eq!(show.game.phase(), &Phase::Lobby);

    // The welcome screen jumps to a slide, as the lobby does.
    let mut show = Show { game: Game::new(with_welcome), journal: Vec::new() };
    show.run(0, Command::GoTo { slide: 1 }).unwrap();
    assert_eq!((show.game.phase(), show.game.slide_index()), (&Phase::Question(QuestionStep::Ready), 1));
}

#[test]
fn a_team_added_on_the_welcome_screen_lights_ready_as_next_opens_the_registration() {
    let mut with_welcome = quiz(vec![question("q1", AnswerMode::Everyone)]);
    with_welcome.welcome.on = true;
    let mut show = Show { game: Game::new(with_welcome), journal: Vec::new() };
    // Added by the quizmaster while the buzzers are held back: dark for now.
    let added = show.run(500, Command::AddPlayer { buzzer: 3, name: "Ann".into() }).unwrap();
    assert_eq!(added, [Effect::Lights { lights: vec![(3, Light::Off)] }]);
    assert_eq!(show.run(1_000, Command::Next).unwrap(), [Effect::Lights { lights: vec![(3, Light::Ready)] }]);
}

#[test]
fn a_show_begun_before_rules_version_9_registers_buzzers_pressed_on_its_welcome_screen() {
    let mut with_welcome = quiz(vec![question("q1", AnswerMode::Everyone)]);
    with_welcome.welcome.on = true;
    let mut show = Show { game: Game::replay(with_welcome.clone(), &[], 8), journal: Vec::new() };
    assert!(!show.game.welcome_holds_buzzers() && !show.game.view(0).buzzers_held);
    assert_eq!(show.game.buzzer_mode(), BuzzerMode::Register);
    assert_eq!(show.press(1_000, 4, Button::Big), vec![Effect::Lights { lights: vec![(4, Light::Ready)] }]);
    show.run(2_000, Command::Next).unwrap();
    assert_eq!(show.game.players().map(|p| p.buzzer).collect::<Vec<_>>(), [4]);
    // It resumes as it was played.
    assert_eq!(Game::replay(with_welcome.clone(), &show.journal, 8), show.game);
    // The same journal under today's rules would have nobody registered.
    assert_eq!(Game::replay(with_welcome, &show.journal, RULES_VERSION).players().count(), 0);
}

#[test]
fn a_welcome_video_with_its_own_sound_plays_instead_of_the_welcome_music() {
    let mut with_welcome = quiz(vec![question("q1", AnswerMode::Everyone)]);
    with_welcome.welcome.on = true;
    with_welcome.welcome.intro_sound = true;
    // A picture has no sound: the music plays.
    with_welcome.welcome.intro = Some("media/hall.jpg".into());
    assert_eq!(Game::new(with_welcome.clone()).music(), Some(SoundSlot::LobbyMusic));
    with_welcome.welcome.intro = Some("media/loop.MP4".into());
    let mut show = Show { game: Game::new(with_welcome.clone()), journal: Vec::new() };
    assert_eq!(show.game.music(), None, "the video's sound plays");
    // The registration has its music again.
    show.run(1_000, Command::Next).unwrap();
    assert_eq!(show.game.music(), Some(SoundSlot::LobbyMusic));
    // A video kept muted leaves the music on.
    with_welcome.welcome.intro_sound = false;
    assert_eq!(Game::new(with_welcome).music(), Some(SoundSlot::LobbyMusic));
}

#[test]
fn the_intro_videos_sound_makes_way_for_the_leaderboards_music_and_ends_with_the_welcome_screen() {
    let mut with_welcome = quiz(vec![question("q1", AnswerMode::Everyone)]);
    with_welcome.welcome.on = true;
    with_welcome.welcome.intro_sound = true;
    with_welcome.welcome.intro = Some("media/loop.mp4".into());
    let mut show = Show { game: Game::new(with_welcome.clone()), journal: Vec::new() };
    let sound = |show: &Show| (show.game.view(0).intro_sound, show.game.intro_sound(), show.game.music());
    assert_eq!(sound(&show), (true, true, None), "the video's sound plays in place of the music");
    show.run(500, Command::ShowLeaderboard { visible: true }).unwrap();
    assert_eq!(sound(&show), (false, false, Some(SoundSlot::BetweenMusic)), "never both");
    show.run(600, Command::ShowLeaderboard { visible: false }).unwrap();
    assert_eq!(sound(&show), (true, true, None));
    show.run(1_000, Command::Next).unwrap();
    assert_eq!(sound(&show), (false, false, Some(SoundSlot::LobbyMusic)), "the registration has its music");
    // A picture has no sound, and a video kept muted leaves the music on.
    let mut picture = with_welcome.clone();
    picture.welcome.intro = Some("media/hall.jpg".into());
    let mut muted = with_welcome;
    muted.welcome.intro_sound = false;
    for quiz in [picture, muted] {
        let game = Game::new(quiz);
        assert_eq!((game.view(0).intro_sound, game.intro_sound(), game.music()), (false, false, Some(SoundSlot::LobbyMusic)));
    }
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

fn teams(game: &Game) -> Vec<(String, Option<u16>)> {
    game.view(0).teams.into_iter().map(|team| (team.name, team.buzzer)).collect()
}

#[test]
fn team_names_are_kept_once_each_without_blanks_and_cut_to_length() {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone)]);
    let long = "x".repeat(MAX_NAME_CHARS + 5);
    show.run(0, Command::SetTeams { names: names(&["  Hawks ", "", "Owls", "hawks", "   ", &long]) }).unwrap();
    assert_eq!(show.game.teams(), names(&["Hawks", "Owls", &"x".repeat(MAX_NAME_CHARS)]).as_slice());

    let too_many: Vec<String> = (0..=MAX_TEAMS).map(|i| format!("Team {i}")).collect();
    assert_eq!(show.run(0, Command::SetTeams { names: too_many }), Err(GameError::TooManyTeams));
    assert_eq!(show.game.teams().len(), 3, "a refused list leaves the old one");
}

#[test]
fn a_list_of_names_counts_teams_not_lines_and_stops_reading_at_the_limit() {
    // Repeats and blanks beyond the limit are not teams.
    let mut lines: Vec<String> = (0..MAX_TEAMS).map(|i| format!("Team {i}")).collect();
    lines.extend(["team 0".to_string(), String::new(), "  ".to_string()]);
    assert_eq!(team_names(lines.iter().map(String::as_str)).map(|teams| teams.len()), Ok(MAX_TEAMS));
    // A wrong file of many lines is refused at the first name too many.
    let lines: Vec<String> = (0..MAX_TEAMS * 100).map(|i| format!("Team {i}")).collect();
    let mut counted = 0;
    let names = lines.iter().map(String::as_str).inspect(|_| counted += 1);
    assert_eq!(team_names(names), Err(GameError::TooManyTeams));
    assert_eq!(counted, MAX_TEAMS + 1);
}

#[test]
fn pairing_gives_a_buzzer_the_team_name_and_moves_it_from_another() {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone)]);
    show.run(0, Command::SetTeams { names: names(&["Hawks", "Owls"]) }).unwrap();
    show.press(0, 3, Button::Big);
    show.press(0, 5, Button::Big);
    assert_eq!(teams(&show.game), vec![("Hawks".into(), None), ("Owls".into(), None)]);

    show.run(0, Command::PairTeam { buzzer: 3, name: "Hawks".into() }).unwrap();
    assert_eq!(teams(&show.game), vec![("Hawks".into(), Some(3)), ("Owls".into(), None)]);

    // Dragging buzzer 5 onto Hawks takes the name from buzzer 3.
    show.run(0, Command::PairTeam { buzzer: 5, name: "hawks ".into() }).unwrap();
    assert_eq!(teams(&show.game), vec![("Hawks".into(), Some(5)), ("Owls".into(), None)]);
    let name_of = |game: &Game, buzzer| game.players().find(|p| p.buzzer == buzzer).map(|p| p.name.clone());
    assert_eq!(name_of(&show.game, 3).as_deref(), Some(""));

    // Moving buzzer 5 to Owls frees Hawks; renaming a player unpairs it too.
    show.run(0, Command::PairTeam { buzzer: 5, name: "Owls".into() }).unwrap();
    assert_eq!(teams(&show.game), vec![("Hawks".into(), None), ("Owls".into(), Some(5))]);
    show.run(0, Command::RenamePlayer { buzzer: 5, name: String::new() }).unwrap();
    assert_eq!(teams(&show.game), vec![("Hawks".into(), None), ("Owls".into(), None)]);

    assert_eq!(show.run(0, Command::PairTeam { buzzer: 9, name: "Owls".into() }), Err(GameError::UnknownBuzzer(9)));
    // Pairing also works later in the show, for a team that came late.
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::PairTeam { buzzer: 3, name: "Owls".into() }).unwrap();
    assert_eq!(Game::replay(show.game.quiz().clone(), &show.journal, RULES_VERSION).view(0).teams, show.game.view(0).teams);
}

#[test]
fn renaming_a_player_to_a_name_another_has_takes_it_from_them() {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone)]);
    show.run(0, Command::SetTeams { names: names(&["Hawks", "Owls"]) }).unwrap();
    show.press(0, 3, Button::Big);
    show.press(0, 5, Button::Big);
    show.run(0, Command::PairTeam { buzzer: 3, name: "Hawks".into() }).unwrap();

    // Typing a paired team's name in the table pairs the team with this buzzer, as dragging does.
    show.run(0, Command::RenamePlayer { buzzer: 5, name: " HAWKS".into() }).unwrap();
    assert_eq!(teams(&show.game), vec![("Hawks".into(), Some(5)), ("Owls".into(), None)]);
    let names_now: Vec<String> = show.game.players().map(|p| p.name.clone()).collect();
    assert_eq!(names_now.iter().filter(|n| n.eq_ignore_ascii_case("hawks")).count(), 1, "{names_now:?}");
    // The same for a name that is no team.
    show.run(0, Command::RenamePlayer { buzzer: 3, name: "Eagles".into() }).unwrap();
    show.run(0, Command::RenamePlayer { buzzer: 5, name: "eagles".into() }).unwrap();
    assert_eq!(show.game.players().filter(|p| p.name.eq_ignore_ascii_case("eagles")).count(), 1);
    let replayed = Game::replay(show.game.quiz().clone(), &show.journal, RULES_VERSION);
    assert!(replayed.players().map(|p| &p.name).eq(show.game.players().map(|p| &p.name)));
}

/// Buzzer 1 paired with the team Owls, then buzzer 2 added by hand under
/// the same name, typed another way, in a show begun under `rules_version`.
fn added_under_a_name_another_has(rules_version: u32) -> Show {
    let mut show = Show::under(rules_version, vec![question("q1", AnswerMode::Everyone)]);
    show.run(0, Command::SetTeams { names: names(&["Owls"]) }).unwrap();
    show.press(0, 1, Button::Big);
    show.run(0, Command::PairTeam { buzzer: 1, name: "Owls".into() }).unwrap();
    show.run(0, Command::AddPlayer { buzzer: 2, name: " owls".into() }).unwrap();
    show
}

#[test]
fn adding_a_player_with_a_name_another_has_takes_it_from_them() {
    let show = added_under_a_name_another_has(RULES_VERSION);
    let names_now: Vec<(u16, String)> = show.game.players().map(|p| (p.buzzer, p.name.clone())).collect();
    assert_eq!(names_now, vec![(1, String::new()), (2, "owls".into())], "a name is never on two buzzers");
    assert_eq!(teams(&show.game), vec![("Owls".into(), Some(2))]);
    assert_eq!(Game::replay(show.game.quiz().clone(), &show.journal, RULES_VERSION), show.game);

    // A show begun before rules version 10 replays with the name on both, as it was played.
    let older = added_under_a_name_another_has(9);
    assert_eq!(older.game.players().filter(|p| p.name.eq_ignore_ascii_case("owls")).count(), 2);
}

#[test]
fn everyone_answers_scores_by_speed_and_closes_when_all_answered() {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone)]);
    for b in 1..=3 {
        show.press(0, b, Button::Big);
    }
    show.run(1_000, Command::Next).unwrap(); // to q1, Ready
    show.run(2_000, Command::Next).unwrap(); // clock starts at 2.0 s

    show.press(2_000, 1, Button::B); // right at 0 s: 100 points
    show.press(7_000, 2, Button::B); // right at 5 s: 75 points
    show.press(7_500, 2, Button::A); // a second answer does not count
    assert_eq!(step(&show.game), QuestionStep::Running { clock: *show.game.clock().unwrap() });

    show.press(8_000, 3, Button::C); // wrong: -20, and everyone has answered
    assert_eq!(step(&show.game), QuestionStep::Closed);
    assert_eq!((show.score(1), show.score(2), show.score(3)), (100, 75, -20));

    let effects = show.run(9_000, Command::Next).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Revealed { winner: None });
    assert!(effects.contains(&Effect::Lights {
        lights: vec![(1, Light::Correct), (2, Light::Correct), (3, Light::Wrong)]
    }));

    show.run(10_000, Command::Next).unwrap();
    assert_eq!(show.game.phase(), &Phase::Final { step: 0 });
}

#[test]
fn several_correct_answers_each_score_their_share() {
    let mut slide = question("q1", AnswerMode::Everyone);
    if let SlideContent::Question(q) = &mut slide.content {
        q.correct = vec![CorrectAnswer::full(1), CorrectAnswer { answer: 3, share: 50 }];
        q.points_end = None;
    }
    let mut show = Show::new(vec![slide]);
    for b in 1..=3 {
        show.press(0, b, Button::Big);
    }
    show.run(1_000, Command::Next).unwrap();
    show.run(2_000, Command::Next).unwrap();
    show.press(3_000, 1, Button::B); // fully right: 100
    show.press(3_000, 2, Button::D); // half right: 50
    show.press(3_000, 3, Button::A); // wrong: -20
    assert_eq!((show.score(1), show.score(2), show.score(3)), (100, 50, -20));
    let view = show.game.view(3_000);
    assert_eq!(view.answer_shares, [None, Some(FULL_SHARE), None, Some(50)]);
    assert_eq!(view.results, Some(AnswerResults { right: 2, wrong: 1, none: 0 }));
    let effects = show.run(4_000, Command::Next).unwrap();
    assert!(effects.contains(&Effect::Lights {
        lights: vec![(1, Light::Correct), (2, Light::Correct), (3, Light::Wrong)]
    }));
}

#[test]
fn everyone_answers_closes_on_time_up() {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone)]);
    show.press(0, 1, Button::Big);
    show.press(0, 2, Button::Big);
    show.run(0, Command::Next).unwrap();
    show.run(1_000, Command::Next).unwrap();
    show.press(2_000, 1, Button::B);

    // Time is up at 11 000; the question stays open for presses still on their way.
    assert_eq!(show.game.due_command(11_000 + PRESS_GRACE_MS - 1), None);
    assert_eq!(show.game.due_command(11_000 + PRESS_GRACE_MS), Some(Command::CloseQuestion));
    let effects = show.run(11_000 + PRESS_GRACE_MS, Command::CloseQuestion).unwrap();
    assert!(effects.contains(&Effect::Sound { cue: Cue::TimeUp }));
    assert_eq!(step(&show.game), QuestionStep::Closed);
    assert_eq!((show.score(1), show.score(2)), (95, 0));
}

/// The time's-up cues among `effects`.
fn time_up_cues(effects: &[Effect]) -> usize {
    effects.iter().filter(|&effect| *effect == Effect::Sound { cue: Cue::TimeUp }).count()
}

/// Two players, team 1 answered, in an everyone-answers question whose
/// 10 s run from 1 000 to 11 000.
fn ten_seconds_from_1_000() -> Show {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone)]);
    show.press(0, 1, Button::Big);
    show.press(0, 2, Button::Big);
    show.run(0, Command::Next).unwrap();
    show.run(1_000, Command::Next).unwrap();
    show.press(2_000, 1, Button::B);
    show
}

#[test]
fn a_question_ended_in_the_grace_after_time_up_is_timed_out_and_gets_its_cue() {
    // The quizmaster ends it 100 ms after zero, before the show thread would.
    let mut show = ten_seconds_from_1_000();
    assert_eq!(show.game.due_command(11_100), None);
    let effects = show.run(11_100, Command::Next).unwrap();
    assert!(show.game.question_end().unwrap().timed_out);
    assert_eq!(time_up_cues(&effects), 1);
    // So does switching off the last team left to answer.
    let mut show = ten_seconds_from_1_000();
    let effects = show.run(11_100, Command::SetPlayerEnabled { buzzer: 2, enabled: false }).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Closed);
    assert!(show.game.question_end().unwrap().timed_out);
    assert_eq!(time_up_cues(&effects), 1);
}

#[test]
fn a_question_ended_before_time_up_gets_no_time_up_cue_and_time_up_gives_it_once() {
    let mut show = ten_seconds_from_1_000();
    let effects = show.run(10_900, Command::Next).unwrap();
    assert!(!show.game.question_end().unwrap().timed_out);
    assert_eq!(time_up_cues(&effects), 0);
    // Time up from the show thread: one cue, after the lights.
    let mut show = ten_seconds_from_1_000();
    let due = show.game.due_command(11_000 + PRESS_GRACE_MS).unwrap();
    let effects = show.run(11_000 + PRESS_GRACE_MS, due).unwrap();
    assert_eq!(time_up_cues(&effects), 1);
    assert_eq!(effects.last(), Some(&Effect::Sound { cue: Cue::TimeUp }));
}

#[test]
fn a_press_counts_by_when_it_was_received() {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone)]);
    for buzzer in [1, 2, 3] {
        show.press(0, buzzer, Button::Big);
    }
    show.run(0, Command::Next).unwrap();
    show.run(1_000, Command::Next).unwrap();
    // Applied after time up (11 000) but received before it: counts.
    show.press(10_900, 1, Button::B);
    // Received after time up: too late, though the question is still open.
    show.press(11_100, 2, Button::B);
    show.run(11_000 + PRESS_GRACE_MS, Command::CloseQuestion).unwrap();
    assert_eq!(show.game.responses().keys().copied().collect::<Vec<_>>(), vec![1]);
    assert_eq!((show.score(1), show.score(2)), (50, 0));
}

#[test]
fn a_pause_in_the_grace_after_time_up_keeps_the_grace() {
    // Pressed at 0:00, the pause has nothing left to hold: the clock stands at
    // zero and only waits for presses still on their way.
    let mut show = ten_seconds_from_1_000();
    assert!(show.run(11_050, Command::PauseClock).unwrap().is_empty());
    assert_eq!(show.game.due_command(11_060), None, "the rest of the grace stays");
    assert_eq!(show.game.due_command(11_000 + PRESS_GRACE_MS), Some(Command::CloseQuestion));
    // Received before time up, applied after the pause: counts.
    show.press(10_990, 2, Button::B);
    assert_eq!(show.game.responses().keys().copied().collect::<Vec<_>>(), vec![1, 2]);
    // Before rules version 9 the pause stopped the clock at zero.
    let mut show = Show::under(8, vec![question("q1", AnswerMode::Everyone)]);
    show.press(0, 1, Button::Big);
    show.run(0, Command::Next).unwrap();
    show.run(1_000, Command::Next).unwrap();
    show.run(11_050, Command::PauseClock).unwrap();
    assert_eq!(show.game.due_command(11_060), Some(Command::CloseQuestion));
}

#[test]
fn a_late_buzz_does_not_stop_a_fastest_finger_clock() {
    let mut show = Show::new(vec![question("q1", AnswerMode::FastestFinger)]);
    show.press(0, 1, Button::Big);
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    show.press(10_001, 1, Button::Big);
    assert!(matches!(step(&show.game), QuestionStep::Running { .. }));
}

#[test]
fn a_buzz_received_while_another_team_answers_did_not_count_before_rules_version_8() {
    let mut show = Show::under(7, vec![question("q1", AnswerMode::FastestFinger)]);
    show.press(0, 1, Button::Big);
    show.press(0, 2, Button::Big);
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    show.press(1_000, 1, Button::Big);
    show.run(2_000, Command::JudgeWrong).unwrap();
    // Received at 1 500, while buzzer 1 held the clock, applied only now.
    show.press(1_500, 2, Button::Big);
    assert!(matches!(step(&show.game), QuestionStep::Running { .. }));
    show.press(2_100, 2, Button::Big);
    assert!(matches!(step(&show.game), QuestionStep::Buzzed { buzzer: 2, .. }));
}

#[test]
fn a_buzzer_judged_wrong_turns_locked_when_another_is_judged_right_before_rules_version_8() {
    let mut show = Show::under(7, vec![question("q1", AnswerMode::FastestFinger)]);
    let mut shown = std::collections::BTreeMap::new();
    for buzzer in 1..=3 {
        shown.extend(Effect::lights(&show.press(0, buzzer, Button::Big)));
    }
    shown.extend(Effect::lights(&show.run(0, Command::Next).unwrap()));
    shown.extend(Effect::lights(&show.run(0, Command::Next).unwrap()));
    shown.extend(Effect::lights(&show.press(1_000, 1, Button::Big)));
    shown.extend(Effect::lights(&show.run(2_000, Command::JudgeWrong).unwrap()));
    shown.extend(Effect::lights(&show.press(3_000, 2, Button::Big)));
    assert_eq!(shown.get(&1), Some(&Light::Wrong), "wrong while the question runs");
    shown.extend(Effect::lights(&show.run(4_000, Command::JudgeRight).unwrap()));
    assert_eq!(show.game.lights(), [(1, Light::Locked), (2, Light::Correct), (3, Light::Locked)]);
    assert_eq!(shown.into_iter().collect::<Vec<_>>(), show.game.lights(), "the buzzers show the show's lights");
}

/// A fastest-finger question running from 1 000 with players 1 to `players`.
fn fastest_finger_running(players: u16, settings: QuizSettings) -> Show {
    let mut show = show_with_settings(vec![question("q1", AnswerMode::FastestFinger)], settings);
    for buzzer in 1..=players {
        show.press(0, buzzer, Button::Big);
    }
    show.run(0, Command::Next).unwrap();
    show.run(1_000, Command::Next).unwrap();
    show
}

/// The current question's buzzes as the windows see them: buzzer and state.
fn buzz_states(game: &Game) -> Vec<(u16, BuzzState)> {
    game.view(0).buzzes.iter().map(|&BuzzView { buzzer, state, .. }| (buzzer, state)).collect()
}

#[test]
fn every_buzz_waits_its_turn_and_the_clock_goes_on_only_once_nobody_waits() {
    use BuzzState::{Answering, Right, Waiting, Wrong};
    let mut show = fastest_finger_running(7, stepped());
    // Team 2 buzzes 3 s into the clock: it stops.
    show.press(4_000, 2, Button::Big);
    let paused = show.game.clock().copied().unwrap();
    assert!(!paused.is_running());
    // Teams 4 and 7 buzz while team 2 answers: they wait their turn, lit as waiting, and nobody hears it.
    assert_eq!(show.press(5_000, 4, Button::Big), [Effect::Lights { lights: vec![(4, Light::Waiting)] }]);
    show.press(5_500, 7, Button::Big);
    assert_eq!(buzz_states(&show.game), [(2, Answering), (4, Waiting), (7, Waiting)]);
    let lights = show.game.lights();
    assert_eq!(lights[1], (2, Light::First));
    assert_eq!((lights[3], lights[6], lights[0]), ((4, Light::Waiting), (7, Light::Waiting), (1, Light::Ready)), "team 1 can still buzz in");
    assert!(show.game.ignores(&Stamped { at_ms: 5_600, command: Command::Press { buzzer: 4, button: Button::Big } }), "one buzz a team");

    // Wrong: team 4 answers, the clock still stopped, and the quizmaster cannot start it.
    let effects = show.run(9_000, Command::JudgeWrong).unwrap();
    assert!(matches!(step(&show.game), QuestionStep::Buzzed { buzzer: 4, .. }));
    assert_eq!(Effect::lights(&effects).into_iter().filter(|&(b, _)| b == 2 || b == 4).collect::<Vec<_>>(), [(2, Light::Wrong), (4, Light::First)]);
    assert!(effects.contains(&Effect::Sound { cue: Cue::Wrong }) && !effects.contains(&Effect::Sound { cue: Cue::Buzz }));
    assert_eq!(show.game.clock(), Some(&paused));
    let controls = show.game.controls();
    assert!(controls.judge && !controls.resume_clock && !controls.next && !controls.close_question);
    // Team 5 buzzes late: it joins the end of the queue.
    show.press(10_000, 5, Button::Big);
    assert_eq!(buzz_states(&show.game), [(2, Wrong), (4, Answering), (7, Waiting), (5, Waiting)]);

    for (at, next) in [(11_000, Some(7)), (12_000, Some(5)), (13_000, None)] {
        show.run(at, Command::JudgeWrong).unwrap();
        match next {
            Some(next) => assert!(matches!(step(&show.game), QuestionStep::Buzzed { buzzer, .. } if buzzer == next)),
            None => assert!(matches!(step(&show.game), QuestionStep::Running { .. })),
        }
    }
    // Nobody waits: the clock goes on with the 7 s it had left.
    let clock = show.game.clock().unwrap();
    assert!(clock.is_running());
    assert_eq!(clock.remaining_ms(13_000), Some(7_000));
    assert_eq!([2, 4, 7, 5].map(|b| show.score(b)), [-20; 4]);
    assert_eq!(show.game.lights()[0], (1, Light::Ready), "untouched, so its timer still counts from the question's start");
    assert!([2, 4, 7, 5].iter().all(|&b| show.game.lights()[usize::from(b) - 1] == (b, Light::Wrong)), "judged wrong, red until the question ends");
    assert!(show.game.ignores(&Stamped { at_ms: 13_500, command: Command::Press { buzzer: 7, button: Button::Big } }));

    // Team 1 buzzes in what was left and is right: it scores at its own time, 4 s into the clock.
    show.press(14_000, 1, Button::Big);
    let effects = show.run(15_000, Command::JudgeRight).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Revealed { winner: Some(1) });
    assert_eq!(show.score(1), 80);
    assert!(Effect::lights(&effects).iter().all(|&(b, light)| light == if b == 1 { Light::Correct } else { Light::Locked }), "{effects:?}");
    assert_eq!(buzz_states(&show.game), [(2, Wrong), (4, Wrong), (7, Wrong), (5, Wrong), (1, Right)]);
    assert_eq!(Game::replay(show.game.quiz().clone(), &show.journal, RULES_VERSION), show.game);
}

#[test]
fn a_team_waiting_its_turn_scores_at_the_time_the_clock_stopped() {
    let mut show = fastest_finger_running(3, stepped());
    show.press(3_000, 1, Button::Big);
    show.press(20_000, 2, Button::Big);
    show.run(30_000, Command::JudgeWrong).unwrap();
    show.run(40_000, Command::JudgeRight).unwrap();
    // 2 s into a falling scale of 100 to 50 points over 10 s.
    assert_eq!((show.score(1), show.score(2)), (-20, 90));
    assert_eq!(step(&show.game), QuestionStep::Revealed { winner: Some(2) });
}

#[test]
fn a_buzz_received_while_another_team_answers_waits_its_turn() {
    let mut show = fastest_finger_running(3, stepped());
    show.press(2_000, 1, Button::Big);
    show.run(3_000, Command::JudgeWrong).unwrap();
    // Received at 2 500, while buzzer 1 answered, applied only now: it counts.
    show.press(2_500, 2, Button::Big);
    assert!(matches!(step(&show.game), QuestionStep::Buzzed { buzzer: 2, .. }));
}

#[test]
fn a_team_switched_off_while_it_waits_its_turn_is_passed_over() {
    let mut show = fastest_finger_running(3, stepped());
    show.press(2_000, 1, Button::Big);
    show.press(2_100, 2, Button::Big);
    show.press(2_200, 3, Button::Big);
    show.run(2_500, Command::SetPlayerEnabled { buzzer: 2, enabled: false }).unwrap();
    assert_eq!(buzz_states(&show.game), [(1, BuzzState::Answering), (3, BuzzState::Waiting)]);
    show.run(3_000, Command::JudgeWrong).unwrap();
    assert!(matches!(step(&show.game), QuestionStep::Buzzed { buzzer: 3, .. }));
    // Switched on again, it plays from the next question (`Game::joins_next`).
    show.run(3_500, Command::SetPlayerEnabled { buzzer: 2, enabled: true }).unwrap();
    show.run(4_000, Command::JudgeWrong).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Closed, "nobody left to answer");
    assert_eq!(show.score(2), 0);
}

#[test]
fn a_team_switched_off_while_it_answers_passes_the_question_on_unscored() {
    let mut show = fastest_finger_running(3, stepped());
    show.press(2_000, 1, Button::Big);
    show.press(2_100, 2, Button::Big);
    show.run(2_500, Command::SetPlayerEnabled { buzzer: 1, enabled: false }).unwrap();
    assert!(matches!(step(&show.game), QuestionStep::Buzzed { buzzer: 2, .. }));
    assert_eq!(buzz_states(&show.game), [(2, BuzzState::Answering)]);
    assert_eq!(show.game.lights()[..2], [(1, Light::Locked), (2, Light::First)]);
    // Nobody waits once buzzer 2 is switched off too: the clock goes on, and buzzer 3 can still buzz.
    show.run(3_000, Command::SetPlayerEnabled { buzzer: 2, enabled: false }).unwrap();
    assert!(matches!(step(&show.game), QuestionStep::Running { clock } if clock.running_since_ms.is_some()));
    show.press(3_500, 3, Button::Big);
    assert!(matches!(step(&show.game), QuestionStep::Buzzed { buzzer: 3, .. }));
    // Switched off last, nobody is left to answer.
    show.run(4_000, Command::SetPlayerEnabled { buzzer: 3, enabled: false }).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Closed);
    assert_eq!((show.score(1), show.score(2), show.score(3)), (0, 0, 0));
}

#[test]
fn a_team_switched_off_while_it_answers_is_still_judged_before_rules_version_8() {
    let mut show = Show::under(7, vec![question("q1", AnswerMode::FastestFinger)]);
    show.press(0, 1, Button::Big);
    show.press(0, 2, Button::Big);
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    show.press(1_000, 1, Button::Big);
    show.run(1_500, Command::SetPlayerEnabled { buzzer: 1, enabled: false }).unwrap();
    assert!(matches!(step(&show.game), QuestionStep::Buzzed { buzzer: 1, .. }));
}

#[test]
fn one_buzz_queues_no_other_buzz_and_ends_the_question() {
    let mut show = fastest_finger_running(3, QuizSettings { one_buzz: true, ..stepped() });
    show.press(2_000, 1, Button::Big);
    // The one buzz is judged with the others locked, so a later press does not queue.
    assert_eq!(show.game.lights()[1], (2, Light::Locked));
    show.press(2_100, 2, Button::Big);
    assert_eq!(buzz_states(&show.game), [(1, BuzzState::Answering)]);
    show.run(3_000, Command::JudgeWrong).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Closed);
    assert_eq!((show.score(1), show.score(2)), (-20, 0));
    assert_eq!(buzz_states(&show.game), [(1, BuzzState::Wrong)]);
}

#[test]
fn the_buzzer_lights_of_a_queue_never_restart_the_round() {
    // A buzzer that can still buzz in never changes its light while the
    // round lasts, so its timer counts from the question's start
    // (docs/design.md 2.6) and every buzz is ordered by the buzzers.
    let mut show = fastest_finger_running(3, stepped());
    let commands = [
        Command::Press { buzzer: 1, button: Button::Big },
        Command::Press { buzzer: 2, button: Button::Big },
        Command::JudgeWrong,
        Command::JudgeWrong,
    ];
    for (i, command) in commands.into_iter().enumerate() {
        let effects = show.run(2_000 + i as u64 * 1_000, command).unwrap();
        // Told ready again changes nothing: the protocols send only changes, and the 303S keeps a timer through a repeated colour.
        assert!(Effect::lights(&effects).iter().all(|&(b, light)| b != 3 || light == Light::Ready), "buzzer 3 lit otherwise: {effects:?}");
        assert_eq!(show.game.lights()[2], (3, Light::Ready));
    }
}

#[test]
fn the_first_buzz_applied_wins_though_a_later_one_was_received_earlier() {
    let mut show = Show::new(vec![question("q1", AnswerMode::FastestFinger)]);
    show.press(0, 1, Button::Big);
    show.press(0, 2, Button::Big);
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    // A keyboard press received at 1 000 that waited while a buzzer press received at 1 010 was applied.
    show.press(1_010, 1, Button::Big);
    show.press(1_000, 2, Button::Big);
    assert!(matches!(step(&show.game), QuestionStep::Buzzed { buzzer: 1, .. }));
}

#[test]
fn a_press_made_while_the_clock_was_paused_counts_however_late_it_is_applied() {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone), question("q2", AnswerMode::FastestFinger)]);
    show.press(0, 1, Button::Big);
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    show.run(4_000, Command::PauseClock).unwrap();
    show.run(6_000, Command::ResumeClock).unwrap();
    // Received at 5 000 while paused, applied after the resume: counts at the paused time.
    show.press(5_000, 1, Button::B);
    assert_eq!(show.game.responses().get(&1).map(|r| r.elapsed_ms), Some(4_000));

    show.run(7_000, Command::Next).unwrap();
    show.run(7_000, Command::Next).unwrap();
    show.run(8_000, Command::Next).unwrap();
    show.run(9_000, Command::PauseClock).unwrap();
    show.run(12_000, Command::ResumeClock).unwrap();
    show.press(10_000, 1, Button::Big);
    match step(&show.game) {
        QuestionStep::Buzzed { buzzer: 1, clock, .. } => assert_eq!(clock.elapsed_ms(20_000), 1_000),
        other => panic!("the buzz did not count: {other:?}"),
    }
}

#[test]
fn paused_clock_does_not_run_out() {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone)]);
    show.press(0, 1, Button::Big);
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    show.run(4_000, Command::PauseClock).unwrap();
    assert_eq!(show.game.due_command(60_000), None);
    show.run(60_000, Command::ResumeClock).unwrap();
    assert_eq!(show.game.clock().unwrap().remaining_ms(61_000), Some(5_000));
}

#[test]
fn the_show_holds_while_a_player_answers_the_clock_is_paused_or_the_question_is_over() {
    let intro = Slide::new("next", SlideContent::Billboard { title: "Next".into(), text: String::new() });
    let mut show = Show::new(vec![question("q1", AnswerMode::FastestFinger), intro]);
    show.press(0, 1, Button::Big);
    show.press(0, 2, Button::Big);
    let mut holds = vec![show.game.on_hold()];
    let mut run = |show: &mut Show, at_ms: u64, command: Command| {
        show.run(at_ms, command).unwrap();
        holds.push(show.game.on_hold());
    };
    run(&mut show, 0, Command::Next); // ready
    run(&mut show, 0, Command::Next); // running
    run(&mut show, 1_000, Command::PauseClock);
    run(&mut show, 2_000, Command::ResumeClock);
    run(&mut show, 3_000, Command::Press { buzzer: 1, button: Button::Big });
    run(&mut show, 4_000, Command::JudgeWrong); // running again
    run(&mut show, 5_000, Command::CloseQuestion);
    run(&mut show, 6_000, Command::Next); // revealed
    run(&mut show, 7_000, Command::Next); // the billboard
    assert_eq!(holds, [false, false, false, true, false, true, false, true, true, false]);
}

#[test]
fn fastest_finger_wrong_locked_out_and_resumed_then_right_ended_before_rules_version_8() {
    let mut show = Show::under(7, vec![question("q1", AnswerMode::FastestFinger)]);
    for b in 1..=3 {
        show.press(0, b, Button::Big);
    }
    show.run(0, Command::Next).unwrap();
    show.run(1_000, Command::Next).unwrap();

    let effects = show.press(3_000, 2, Button::Big);
    assert!(matches!(step(&show.game), QuestionStep::Buzzed { buzzer: 2, .. }));
    assert!(effects.contains(&Effect::Lights {
        lights: vec![(1, Light::Locked), (2, Light::First), (3, Light::Locked)]
    }));
    // Others cannot buzz while a player is answering.
    show.press(3_100, 3, Button::Big);
    assert!(matches!(step(&show.game), QuestionStep::Buzzed { buzzer: 2, .. }));

    show.run(20_000, Command::JudgeWrong).unwrap();
    assert_eq!(show.score(2), -20);
    assert!(matches!(step(&show.game), QuestionStep::Running { .. }));
    // The clock was paused while judging: 2 s used, 8 s left.
    assert_eq!(show.game.clock().unwrap().remaining_ms(20_000), Some(8_000));

    show.press(20_500, 2, Button::Big); // locked out
    assert!(matches!(step(&show.game), QuestionStep::Running { .. }));
    show.press(21_000, 3, Button::Big);
    show.run(25_000, Command::JudgeRight).unwrap();
    // Buzzed after 3 s of clock: 100 - 50 * 3/10 = 85.
    assert_eq!(show.score(3), 85);
    assert_eq!(step(&show.game), QuestionStep::Revealed { winner: Some(3) });
}

/// A fastest-finger question of three players begun under `rules_version`,
/// its clock running from 1 000, paused by the quizmaster at 3 000 (2 s
/// used, 8 s left) and buzzed by team 1 at 4 000.
fn paused_then_buzzed(rules_version: u32, settings: QuizSettings) -> Show {
    let quiz = Quiz { settings, ..quiz(vec![question("q1", AnswerMode::FastestFinger)]) };
    let mut show = Show { game: Game::replay(quiz, &[], rules_version), journal: Vec::new() };
    for buzzer in 1..=3 {
        show.press(0, buzzer, Button::Big);
    }
    show.run(0, Command::Next).unwrap();
    show.run(1_000, Command::Next).unwrap();
    show.run(3_000, Command::PauseClock).unwrap();
    show.press(4_000, 1, Button::Big);
    assert!(matches!(step(&show.game), QuestionStep::Buzzed { buzzer: 1, .. }), "a buzz counts while paused");
    show
}

/// The question runs on with its clock still paused at 8 s left, whatever
/// the time, and waits for the quizmaster's Resume, which runs it.
fn assert_still_paused(show: &mut Show, now: u64) {
    assert!(matches!(step(&show.game), QuestionStep::Running { .. }), "{:?}", show.game.phase());
    let clock = *show.game.clock().unwrap();
    assert!(!clock.is_running(), "the quizmaster's pause was lifted");
    assert_eq!((clock.remaining_ms(now), clock.remaining_ms(now + 600_000)), (Some(8_000), Some(8_000)));
    assert_eq!(show.game.due_command(now + 600_000), None, "no time up while paused");
    let controls = show.game.controls();
    assert!(controls.resume_clock && !controls.pause_clock);
    show.run(now + 1_000, Command::ResumeClock).unwrap();
    assert!(show.game.clock().unwrap().is_running());
    assert_eq!(show.game.clock().unwrap().remaining_ms(now + 3_000), Some(6_000));
}

#[test]
fn the_quizmasters_pause_survives_a_buzz_judged_wrong() {
    let mut show = paused_then_buzzed(RULES_VERSION, stepped());
    show.run(5_000, Command::JudgeWrong).unwrap();
    assert_still_paused(&mut show, 5_000);
}

#[test]
fn the_quizmasters_pause_survives_a_buzz_judged_wrong_where_buzzes_do_not_queue() {
    // One buzz a team, the clock left to run out: the question goes on after the wrong buzz.
    let settings = QuizSettings { one_buzz: true, run_clock_out: true, ..stepped() };
    let mut show = paused_then_buzzed(RULES_VERSION, settings);
    assert!(!show.game.queues_buzzes());
    show.run(5_000, Command::JudgeWrong).unwrap();
    assert_still_paused(&mut show, 5_000);
}

#[test]
fn the_quizmasters_pause_survives_switching_off_the_team_being_judged() {
    let mut show = paused_then_buzzed(RULES_VERSION, stepped());
    show.run(5_000, Command::SetPlayerEnabled { buzzer: 1, enabled: false }).unwrap();
    assert_still_paused(&mut show, 5_000);
}

#[test]
fn a_clock_that_ran_before_the_buzz_goes_on_after_it_is_judged_wrong() {
    let mut show = fastest_finger_running(3, stepped());
    show.press(4_000, 1, Button::Big);
    show.run(5_000, Command::JudgeWrong).unwrap();
    let clock = *show.game.clock().unwrap();
    assert!(clock.is_running());
    assert_eq!(clock.remaining_ms(6_000), Some(6_000), "3 s used before the buzz, 1 s after");
}

#[test]
fn a_show_begun_before_rules_version_9_runs_a_paused_clock_on_after_a_wrong_buzz_or_a_switch() {
    // Under 8 the wrong buzz and the switch pass the turn on; under 7 the clock goes on after the buzz.
    let after_wrong = |rules_version| {
        let mut show = paused_then_buzzed(rules_version, stepped());
        show.run(5_000, Command::JudgeWrong).unwrap();
        show
    };
    let after_switch = |rules_version| {
        let mut show = paused_then_buzzed(rules_version, stepped());
        show.run(5_000, Command::SetPlayerEnabled { buzzer: 1, enabled: false }).unwrap();
        show
    };
    for show in [after_wrong(8), after_wrong(7), after_switch(8)] {
        let clock = *show.game.clock().unwrap();
        assert!(clock.is_running(), "rules {}", show.game.rules_version());
        assert_eq!(clock.remaining_ms(6_000), Some(7_000));
        // The journal resumes as it was played.
        assert_eq!(Game::replay(quiz(vec![question("q1", AnswerMode::FastestFinger)]), &show.journal, show.game.rules_version()), show.game);
    }
}

#[test]
fn a_fastest_finger_reveal_names_the_winner_whatever_the_points() {
    let mut slide = question("q1", AnswerMode::FastestFinger);
    if let SlideContent::Question(q) = &mut slide.content {
        q.points = 0;
        q.points_end = None;
    }
    let mut show = Show::new(vec![slide]);
    show.press(0, 1, Button::Big);
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    show.press(1_000, 1, Button::Big);
    show.run(2_000, Command::JudgeRight).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Revealed { winner: Some(1) });
    assert_eq!(show.score(1), 0);
}

#[test]
fn fastest_finger_closes_when_everyone_is_locked_out() {
    let mut show = Show::new(vec![question("q1", AnswerMode::FastestFinger)]);
    show.press(0, 1, Button::Big);
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    show.press(1_000, 1, Button::Big);
    show.run(2_000, Command::JudgeWrong).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Closed);
}

#[test]
fn the_buzzer_mode_follows_the_steps_of_a_show() {
    let mut show = Show::new(vec![
        question("q1", AnswerMode::FastestFinger),
        question("q2", AnswerMode::Everyone),
        question("q3", AnswerMode::FastestFinger),
    ]);
    let mode = |show: &Show| show.game.buzzer_mode();
    assert_eq!(mode(&show), BuzzerMode::Register);
    for b in 1..=3 {
        show.press(0, b, Button::Big);
    }
    show.run(0, Command::Next).unwrap();
    assert_eq!(mode(&show), BuzzerMode::Off);
    show.run(1_000, Command::Next).unwrap();
    assert_eq!(mode(&show), BuzzerMode::FastestFinger);
    show.press(2_000, 1, Button::Big);
    assert_eq!(mode(&show), BuzzerMode::Buzzed);
    show.run(3_000, Command::JudgeWrong).unwrap();
    assert_eq!(mode(&show), BuzzerMode::FastestFinger);
    // A second wrong answer goes through a buzz again, so the round goes
    // on once more.
    show.press(4_000, 2, Button::Big);
    assert_eq!(mode(&show), BuzzerMode::Buzzed);
    show.run(5_000, Command::JudgeWrong).unwrap();
    assert_eq!(mode(&show), BuzzerMode::FastestFinger);
    show.press(6_000, 3, Button::Big);
    show.run(7_000, Command::JudgeRight).unwrap();
    assert_eq!(mode(&show), BuzzerMode::Results);

    show.run(8_000, Command::Next).unwrap();
    assert_eq!(mode(&show), BuzzerMode::Off);
    show.run(9_000, Command::Next).unwrap();
    assert_eq!(mode(&show), BuzzerMode::Answers);
    show.press(10_000, 1, Button::B);
    assert_eq!(mode(&show), BuzzerMode::Answers);
    // A restart begins the question again from its start, with a new round.
    show.run(11_000, Command::RestartQuestion).unwrap();
    assert_eq!(mode(&show), BuzzerMode::Off);
    show.run(12_000, Command::Next).unwrap();
    assert_eq!(mode(&show), BuzzerMode::Answers);
    show.run(13_000, Command::Next).unwrap();
    assert_eq!(mode(&show), BuzzerMode::Off);
    show.run(14_000, Command::Next).unwrap();
    assert_eq!(mode(&show), BuzzerMode::Results);

    // A fastest-finger question nobody won shows no result.
    show.run(15_000, Command::Next).unwrap();
    show.run(16_000, Command::Next).unwrap();
    show.run(17_000, Command::Next).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Closed);
    show.run(18_000, Command::Next).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Revealed { winner: None });
    assert_eq!(mode(&show), BuzzerMode::Off);
}

#[test]
fn the_lights_of_a_show_are_every_players_with_switched_off_ones_locked() {
    let mut show = Show::new(vec![question("q1", AnswerMode::FastestFinger)]);
    for b in 1..=3 {
        show.press(0, b, Button::Big);
    }
    assert_eq!(show.game.lights(), [(1, Light::Ready), (2, Light::Ready), (3, Light::Ready)]);
    show.run(0, Command::SetPlayerEnabled { buzzer: 3, enabled: false }).unwrap();
    show.run(0, Command::Next).unwrap();
    show.run(1_000, Command::Next).unwrap();
    show.press(2_000, 1, Button::Big);
    // Buzzer 2 can still buzz in, to wait its turn (`Game::queues_buzzes`).
    assert_eq!(show.game.lights(), [(1, Light::First), (2, Light::Ready), (3, Light::Locked)]);
}

#[test]
fn every_buzzer_is_dark_before_a_question_runs() {
    let mut show = Show::new(vec![question("q1", AnswerMode::FastestFinger)]);
    for b in 1..=2 {
        show.press(0, b, Button::Big);
    }
    assert_eq!(show.game.lights(), [(1, Light::Ready), (2, Light::Ready)], "registered in the lobby");
    show.run(0, Command::Next).unwrap();
    assert_eq!(show.game.lights(), [(1, Light::Off), (2, Light::Off)], "the question on screen");
    show.run(1_000, Command::Next).unwrap();
    assert_eq!(show.game.lights(), [(1, Light::Ready), (2, Light::Ready)]);
    show.run(2_000, Command::RestartQuestion).unwrap();
    assert_eq!(show.game.lights(), [(1, Light::Off), (2, Light::Off)], "restarted");
}

#[test]
fn each_asking_of_a_question_is_counted_also_one_that_starts_as_shown_and_a_restart() {
    // Default settings: the clock starts as the question is shown, so the
    // windows never see it ready; the count still grows (BF150).
    let mut show = Show { game: Game::new(Quiz::new("Test", vec![question("q1", AnswerMode::Everyone), question("q2", AnswerMode::Everyone)])), journal: Vec::new() };
    show.press(0, 1, Button::Big);
    show.press(0, 2, Button::Big);
    assert_eq!(show.game.view(0).askings, 0, "the lobby");
    show.run(1_000, Command::Next).unwrap();
    assert!(matches!(show.game.phase(), Phase::Question(QuestionStep::Running { .. })), "started as shown");
    assert_eq!(show.game.view(1_000).askings, 1);
    show.press(2_000, 1, Button::B);
    assert_eq!(show.game.view(2_000).askings, 1, "answering is the same asking");
    show.run(3_000, Command::RestartQuestion).unwrap();
    assert_eq!(show.game.view(3_000).askings, 2, "asked again from its start");
    show.run(4_000, Command::Next).unwrap();
    assert_eq!(show.game.view(4_000).askings, 2, "its clock starting is the same asking");
    // A replayed show counts the same.
    assert_eq!(Game::replay(show.game.quiz().clone(), &show.journal, RULES_VERSION).view(4_000).askings, 2);
}

#[test]
fn judging_needs_a_buzz_and_next_waits_for_the_verdict() {
    let mut show = Show::new(vec![question("q1", AnswerMode::FastestFinger)]);
    show.press(0, 1, Button::Big);
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    assert_eq!(show.run(1, Command::JudgeRight), Err(GameError::NotNow));
    show.press(1_000, 1, Button::Big);
    assert_eq!(show.run(1_001, Command::Next), Err(GameError::NotNow));
}

/// Asserts that `Game::controls` says yes exactly to the step commands
/// `apply` takes, so the Director never offers one the show refuses.
fn assert_controls_match_apply(game: &Game, at_ms: u64) {
    let controls = game.controls();
    let offered = [
        (controls.next, Command::Next),
        (controls.judge, Command::JudgeRight),
        (controls.judge, Command::JudgeWrong),
        (controls.pause_clock, Command::PauseClock),
        (controls.resume_clock, Command::ResumeClock),
        (controls.close_question, Command::CloseQuestion),
        (controls.play_video, Command::PlayVideo),
        (controls.go_to, Command::GoTo { slide: 0 }),
        (controls.go_to_final, Command::GoToFinal),
        (controls.start_over, Command::StartOver),
        (controls.go_to, Command::ResetScores),
        (controls.restart_question, Command::RestartQuestion),
    ];
    for (allowed, command) in offered {
        let taken = game.clone().apply(&Stamped { at_ms, command: command.clone() }).is_ok();
        assert_eq!(allowed, taken, "{command:?} in {:?}", game.phase());
    }
}

#[test]
fn next_step_names_what_next_does() {
    let mut show = Show::new(vec![billboard("intro"), question("q1", AnswerMode::Everyone), billboard("thanks")]);
    show.press(0, 1, Button::Big);
    let step = |show: &Show| show.game.controls().next_step;
    assert_eq!(step(&show), Some(NextStep::StartQuiz), "lobby");
    show.run(0, Command::Next).unwrap();
    assert_eq!(step(&show), Some(NextStep::NextSlide), "intro");
    show.run(0, Command::Next).unwrap();
    assert_eq!(step(&show), Some(NextStep::StartQuestion), "q1 ready");
    show.run(0, Command::Next).unwrap();
    assert_eq!(step(&show), Some(NextStep::EndQuestion), "q1 running");
    show.run(1_000, Command::Next).unwrap();
    assert_eq!(step(&show), Some(NextStep::ShowAnswer), "q1 closed");
    show.run(2_000, Command::Next).unwrap();
    assert_eq!(step(&show), Some(NextStep::NextSlide), "q1 revealed");
    show.run(3_000, Command::Next).unwrap();
    assert_eq!(step(&show), Some(NextStep::FinalRanking), "the last slide, before the final ranking");
    while show.game.controls().next {
        show.run(4_000, Command::Next).unwrap();
    }
    assert_eq!(step(&show), None, "the end of the show");
}

/// Gives Next and checks that it did what the Director's button said it
/// would (`Controls::next_step`); returns what that was.
fn next_as_named(show: &mut Show, at_ms: u64) -> NextStep {
    let named = show.game.controls().next_step.expect("Next is offered");
    let (slide, before) = (show.game.current_slide().map(|s| s.id.clone()), show.game.phase().clone());
    show.run(at_ms, Command::Next).unwrap();
    let after = show.game.phase();
    let did = match named {
        NextStep::Registration => before == Phase::Welcome && *after == Phase::Lobby,
        NextStep::StartQuestion => matches!(after, Phase::Question(QuestionStep::Running { .. })),
        NextStep::EndQuestion => *after == Phase::Question(QuestionStep::Closed),
        NextStep::ShowAnswer => matches!(after, Phase::Question(QuestionStep::Revealed { .. })),
        NextStep::FinalStep { .. } => matches!((&before, after), (Phase::Final { step }, Phase::Final { step: next }) if *next == step + 1),
        NextStep::StartQuiz => before == Phase::Lobby && show.game.slide_index() == 0 && *after != Phase::Lobby,
        NextStep::FinalRanking => matches!(after, Phase::Final { step: 0 }) && show.game.slide_index() == show.game.quiz().slides.len(),
        NextStep::NextSlide => show.game.current_slide().map(|s| s.id.clone()) != slide,
    };
    assert!(did, "{named:?} from {before:?} went to {after:?}");
    named
}

#[test]
fn next_does_what_its_button_names_on_the_welcome_screen_in_the_final_ranking_and_while_a_question_is_read() {
    let mut quiz = quiz(vec![question("q1", AnswerMode::Everyone), final_slide("final")]);
    quiz.welcome.on = true;
    quiz.settings.read_aloud = ReadAloud::Question;
    quiz.settings.clock_after_reading = true;
    quiz.settings.start_on_next = false;
    let mut show = Show { game: Game::new(quiz), journal: Vec::new() };
    show.press(0, 1, Button::Big);
    let mut at_ms = 0;
    let mut next = |show: &mut Show| {
        at_ms += 1_000;
        next_as_named(show, at_ms)
    };
    assert_eq!(next(&mut show), NextStep::Registration, "the welcome screen");
    assert_eq!(next(&mut show), NextStep::StartQuiz, "the lobby");
    // The question waits for its reading; Next starts its clock as well.
    assert!(show.game.controls().reading_done);
    assert_eq!(next(&mut show), NextStep::StartQuestion, "q1 waiting for its reading");
    assert_eq!(next(&mut show), NextStep::EndQuestion, "q1 running");
    assert_eq!(next(&mut show), NextStep::ShowAnswer, "q1 closed");
    assert_eq!(next(&mut show), NextStep::NextSlide, "q1 revealed");
    for place in [Some(3), Some(2), Some(1), None] {
        assert_eq!(next(&mut show), NextStep::FinalStep { place }, "the final ranking reveals {place:?}");
    }
    assert_eq!(show.game.controls().next_step, None, "the last slide's last step ends the show");
    assert!(!show.game.controls().next);
    assert_eq!(show.run(at_ms, Command::Next), Err(GameError::NotNow));

    // A quiz of no slides (a warning): its lobby's Next opens the final ranking.
    let mut show = Show::new(Vec::new());
    assert_eq!(next_as_named(&mut show, 1_000), NextStep::FinalRanking, "the lobby of a quiz of no slides");

    // While a buzz waits to be judged Next is not offered, and refused.
    let mut show = Show::new(vec![question("q1", AnswerMode::FastestFinger)]);
    show.press(0, 1, Button::Big);
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    show.press(1_000, 1, Button::Big);
    assert_eq!(show.game.controls().next_step, None, "buzzed");
    assert_eq!(show.run(1_001, Command::Next), Err(GameError::NotNow));
}

#[test]
fn a_closed_question_keeps_whether_its_time_ran_out_and_the_points_its_clock_stopped_at() {
    let end = |show: &Show| show.game.view(60_000).question_end.map(|end| (end.timed_out, end.points));
    // Ended by Next at 4 s of 10: the points fall from 100 to 50.
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone), billboard("after")]);
    show.press(0, 1, Button::Big);
    show.run(0, Command::Next).unwrap();
    assert_eq!(end(&show), None, "ready");
    show.run(0, Command::Next).unwrap();
    assert_eq!(end(&show), None, "running: the clock says it");
    show.run(4_000, Command::Next).unwrap();
    assert_eq!(end(&show), Some((false, 80)), "closed");
    show.run(5_000, Command::Next).unwrap();
    assert_eq!(end(&show), Some((false, 80)), "its answer shown");
    show.run(6_000, Command::Next).unwrap();
    assert_eq!(end(&show), None, "the next slide");
    // Going back shows the answer again, but its clock is gone.
    show.run(7_000, Command::GoTo { slide: 0 }).unwrap();
    assert_eq!(end(&show), None, "came back to it");

    // Closed as its time ran out.
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone)]);
    show.press(0, 1, Button::Big);
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    show.run(10_000, Command::CloseQuestion).unwrap();
    assert_eq!(end(&show), Some((true, 50)));
    assert_eq!(Game::replay(show.game.quiz().clone(), &show.journal, RULES_VERSION).question_end(), show.game.question_end(), "a resumed show keeps it");

    // A fastest finger judged right: the points the winner scored.
    let mut show = Show::new(vec![question("q1", AnswerMode::FastestFinger)]);
    show.press(0, 1, Button::Big);
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    show.press(3_000, 1, Button::Big);
    show.run(5_000, Command::JudgeRight).unwrap();
    let won = show.game.view(5_000).players.iter().find(|p| p.buzzer == 1).and_then(|p| p.delta);
    assert_eq!(end(&show).map(|(_, points)| points), won);
    assert_eq!(end(&show), Some((false, 85)));
}

#[test]
fn controls_offer_exactly_the_commands_each_step_takes() {
    let mut show = Show::new(vec![
        Slide::new("intro", SlideContent::Billboard { title: "Round 1".into(), text: String::new() }),
        with_video(question("q1", AnswerMode::FastestFinger)),
        Slide::new("why", SlideContent::Explanation { text: "Because.".into() }),
        Slide::new("end", SlideContent::EndOfRound { title: "End".into() }),
        final_slide("final"),
        billboard("thanks"),
    ]);
    show.press(0, 1, Button::Big);
    show.press(0, 2, Button::Big);
    let buzz = |buzzer| Command::Press { buzzer, button: Button::Big };
    let script = [
        Command::Next,        // intro
        Command::Next,        // q1 ready
        Command::Next,        // running
        Command::PauseClock,  // paused
        Command::ResumeClock, // running
        buzz(1),              // buzzed
        Command::JudgeWrong,  // running again, 1 locked out
        buzz(2),              // buzzed
        Command::JudgeRight,  // revealed
        Command::Next,        // explanation
        Command::Next,        // end of round
        Command::Next,        // final slide
    ];
    let mut at_ms = 0;
    assert_controls_match_apply(&show.game, at_ms);
    for command in script {
        at_ms += 1_000;
        show.run(at_ms, command).unwrap();
        assert_controls_match_apply(&show.game, at_ms);
    }
    while show.game.controls().next {
        show.run(at_ms, Command::Next).unwrap();
        assert_controls_match_apply(&show.game, at_ms);
    }
    assert_eq!(show.game.current_slide().map(|s| s.id.as_str()), Some("thanks"));

    // A question closed by its clock, then revealed.
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone)]);
    show.press(0, 1, Button::Big);
    for (at_ms, command) in [(0, Command::Next), (0, Command::Next), (11_000, Command::CloseQuestion), (12_000, Command::Next)] {
        show.run(at_ms, command).unwrap();
        assert_controls_match_apply(&show.game, at_ms);
    }
}

/// Checks that `ignores` says of every press, of known buzzers and a new one,
/// exactly whether applying it leaves the show as it is.
fn assert_ignores_match_apply(game: &Game, at_ms: u64) {
    for buzzer in 1..=4 {
        for button in [Button::A, Button::B, Button::C, Button::D, Button::Big] {
            let stamped = Stamped { at_ms, command: Command::Press { buzzer, button } };
            let mut applied = game.clone();
            applied.apply(&stamped).unwrap();
            assert_eq!(game.ignores(&stamped), applied == *game, "{stamped:?} in {:?}", game.phase());
        }
    }
}

#[test]
fn a_press_is_ignored_exactly_when_it_changes_nothing() {
    // Fastest finger: before the clock, running, paused, buzzed, locked out, revealed.
    let mut show = Show::new(vec![question("q1", AnswerMode::FastestFinger), question("q2", AnswerMode::Everyone)]);
    for buzzer in 1..=3 {
        show.press(0, buzzer, Button::Big);
    }
    show.run(0, Command::SetPlayerEnabled { buzzer: 3, enabled: false }).unwrap();
    let buzz = |buzzer| Command::Press { buzzer, button: Button::Big };
    let script = [
        (0, Command::Next),            // q1 ready
        (1_000, Command::Next),        // running
        (2_000, Command::PauseClock),  // paused
        (3_000, Command::ResumeClock), // running
        (4_000, buzz(1)),              // buzzed
        (5_000, Command::JudgeWrong),  // running again, 1 locked out
        (6_000, buzz(2)),              // buzzed
        (7_000, Command::JudgeRight),  // revealed
        (8_000, Command::Next),        // q2 ready
        (9_000, Command::Next),        // running
        (10_000, Command::Press { buzzer: 1, button: Button::B }), // 1 answered
    ];
    assert_ignores_match_apply(&show.game, 0);
    for (at_ms, command) in script {
        show.run(at_ms, command).unwrap();
        assert_ignores_match_apply(&show.game, at_ms);
    }
    // Before the question started, after time up and once it is closed.
    assert_ignores_match_apply(&show.game, 8_500);
    assert_ignores_match_apply(&show.game, 19_000 + PRESS_GRACE_MS);
    show.run(20_000, Command::CloseQuestion).unwrap();
    assert_ignores_match_apply(&show.game, 20_000);
    assert!(show.game.ignores(&Stamped { at_ms: 20_000, command: buzz(1) }));
    assert!(!show.game.ignores(&Stamped { at_ms: 20_000, command: Command::Next }), "only presses are ignored");
}

fn with_video(mut slide: Slide) -> Slide {
    slide.video = Some(VideoClip::new("media/clip.mp4"));
    slide
}

#[test]
fn the_quizmaster_starts_a_slide_video_as_often_as_needed_until_the_slide_changes() {
    let end = with_video(Slide::new("end", SlideContent::EndOfRound { title: "End".into() }));
    let mut show = Show::new(vec![with_video(question("q1", AnswerMode::Everyone)), billboard("plain"), end]);
    show.press(0, 1, Button::Big);
    assert_eq!(show.run(0, Command::PlayVideo), Err(GameError::NotNow), "nothing is shown in the lobby");
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::PlayVideo).unwrap();
    show.run(0, Command::Next).unwrap(); // running
    show.run(0, Command::PlayVideo).unwrap();
    assert_eq!(show.game.view(0).video_plays, 2);
    show.press(1_000, 1, Button::B); // closes the question: everyone answered
    show.run(0, Command::PlayVideo).unwrap();
    assert_eq!(Game::replay(show.game.quiz().clone(), &show.journal, RULES_VERSION), show.game);

    show.run(0, Command::Next).unwrap(); // revealed
    show.run(0, Command::Next).unwrap(); // a slide without a video
    assert_eq!(show.game.view(0).video_plays, 0);
    assert_eq!(show.run(0, Command::PlayVideo), Err(GameError::NotNow));
    // A ranking has no room for a video, whatever the file says.
    show.run(0, Command::Next).unwrap();
    assert_eq!(show.run(0, Command::PlayVideo), Err(GameError::NotNow));
}

#[test]
fn scores_stop_at_the_limits_instead_of_wrapping() {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone)]);
    show.run(0, Command::AddPlayer { buzzer: 1, name: String::new() }).unwrap();
    show.run(0, Command::AdjustScore { buzzer: 1, delta: i32::MAX }).unwrap();
    show.run(0, Command::AdjustScore { buzzer: 1, delta: 1 }).unwrap();
    assert_eq!(show.score(1), i32::MAX);
    show.run(0, Command::AdjustScore { buzzer: 1, delta: i32::MIN }).unwrap();
    show.run(0, Command::AdjustScore { buzzer: 1, delta: i32::MIN }).unwrap();
    assert_eq!(show.score(1), i32::MIN);
}

/// A question that scores the same however late the answer.
fn flat(mut slide: Slide) -> Slide {
    if let SlideContent::Question(q) = &mut slide.content {
        q.points_end = None;
    }
    slide
}

#[test]
fn ranking_breaks_ties_on_the_time_of_right_answers_and_equal_players_share_a_place() {
    let mut show = Show::new(vec![flat(question("q1", AnswerMode::Everyone))]);
    for buzzer in 1..=5 {
        show.press(0, buzzer, Button::Big);
    }
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    show.press(3_000, 1, Button::B); // right after 3 s: 100
    show.press(1_000, 2, Button::B); // right after 1 s: 100
    show.press(500, 3, Button::A); // wrong: -20, and its time does not count
    show.run(4_000, Command::CloseQuestion).unwrap();
    let answering: Vec<u64> = show.game.players().map(|p| p.total_answer_ms).collect();
    assert_eq!(answering, [3_000, 1_000, 0, 0, 0]);

    let ranking: Vec<(usize, u16)> = show.game.ranking().into_iter().map(|(place, p)| (place, p.buzzer)).collect();
    // 4 and 5 neither scored nor answered right: they share third place, and nobody is fourth.
    assert_eq!(ranking, [(1, 2), (2, 1), (3, 4), (3, 5), (5, 3)]);
    let ranks: Vec<(u16, Option<usize>)> = show.game.view(4_000).players.iter().map(|p| (p.buzzer, p.rank)).collect();
    assert_eq!(ranks, [(2, Some(1)), (1, Some(2)), (4, Some(3)), (5, Some(3)), (3, Some(5))]);
}

#[test]
fn replaying_the_journal_rebuilds_the_same_game() {
    let mut show = Show::new(vec![with_video(question("q1", AnswerMode::Everyone)), question("q2", AnswerMode::FastestFinger)]);
    for b in 1..=4 {
        show.press(0, b, Button::Big);
    }
    show.run(0, Command::Next).unwrap();
    show.run(100, Command::Next).unwrap();
    show.run(500, Command::PlayVideo).unwrap();
    show.press(1_000, 1, Button::B);
    show.press(2_000, 2, Button::A);
    let _ = show.run(3_000, Command::JudgeRight); // rejected, not journaled
    show.run(11_000, Command::CloseQuestion).unwrap();
    show.run(12_000, Command::Next).unwrap();
    show.run(13_000, Command::Next).unwrap();
    show.run(14_000, Command::Next).unwrap();
    show.press(15_000, 4, Button::Big);

    let replayed = Game::replay(show.game.quiz().clone(), &show.journal, RULES_VERSION);
    assert_eq!(replayed, show.game);
}

#[test]
fn recovery_restarts_a_question_that_was_running() {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone)]);
    show.press(0, 1, Button::Big);
    show.press(0, 2, Button::Big);
    show.run(0, Command::Next).unwrap();
    assert_eq!(show.game.recovery_command(), None);
    show.run(0, Command::Next).unwrap();
    show.press(1_000, 1, Button::B);

    let mut crashed = Game::replay(show.game.quiz().clone(), &show.journal, RULES_VERSION);
    let command = crashed.recovery_command().expect("a running question needs recovery");
    assert_eq!(command, Command::RestartQuestion);
    crashed.apply(&Stamped { at_ms: 99_000, command }).unwrap();
    assert_eq!(step(&crashed), QuestionStep::Ready);
    assert!(crashed.responses().is_empty());
    assert_eq!(crashed.recovery_command(), None);
}

#[test]
fn a_journal_begun_under_rules_version_1_replays_its_restart_by_go_to() {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone)]);
    show.press(0, 1, Button::Big);
    show.press(0, 2, Button::Big);
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    show.press(1_000, 1, Button::B);
    // Version 1 restarted the question after a crash with a jump to it.
    let mut journal = show.journal.clone();
    journal.push(Stamped { at_ms: 60_000, command: Command::GoTo { slide: 0 } });
    journal.push(Stamped { at_ms: 61_000, command: Command::Next });

    let replayed = Game::replay(show.game.quiz().clone(), &journal, 1);
    assert!(matches!(step(&replayed), QuestionStep::Running { .. }), "{:?}", replayed.phase());
    assert!(replayed.responses().is_empty(), "the question started again");
    // Today's rules refuse that jump, so the Next would close the question instead.
    let today = Game::replay(show.game.quiz().clone(), &journal, RULES_VERSION);
    assert_eq!(step(&today), QuestionStep::Closed);
    // Resumed, the show goes on under version 1, so the jump and the Next do as they did then.
    let mut resumed = Game::replay(show.game.quiz().clone(), &show.journal, 1);
    assert!(resumed.controls().go_to, "version 1 jumps out of a question in play");
    for stamped in &journal[show.journal.len()..] {
        resumed.apply(stamped).unwrap();
    }
    assert_eq!(resumed, replayed);
}

#[test]
fn a_wrong_answer_before_a_crash_is_charged_once_after_it() {
    let mut show = Show::new(vec![question("q1", AnswerMode::FastestFinger)]);
    show.press(0, 1, Button::Big);
    show.press(0, 2, Button::Big);
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    show.press(1_000, 1, Button::Big);
    show.run(1_500, Command::JudgeWrong).unwrap();
    assert_eq!(show.score(1), -20);

    // The app stops; the resumed show restarts the question, penalty and all.
    let mut resumed = Show { game: Game::replay(show.game.quiz().clone(), &show.journal, RULES_VERSION), journal: show.journal.clone() };
    let restart = resumed.game.recovery_command().expect("the question was in play");
    resumed.run(60_000, restart).unwrap();
    assert_eq!(resumed.score(1), 0);
    assert!(resumed.game.view(60_000).players.iter().all(|p| p.delta.is_none()), "no score change shown from before");
    resumed.run(61_000, Command::Next).unwrap();
    resumed.press(62_000, 1, Button::Big);
    resumed.run(62_500, Command::JudgeWrong).unwrap();
    assert_eq!(resumed.score(1), -20);
    assert_eq!(Game::replay(resumed.game.quiz().clone(), &resumed.journal, RULES_VERSION), resumed.game);
}

/// An everyone-answers question with a manual score change, two answers and
/// time run out: closed, its results on the projector.
fn closed_on_time_up() -> Show {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone)]);
    for buzzer in 1..=3 {
        show.press(0, buzzer, Button::Big);
    }
    show.run(0, Command::AdjustScore { buzzer: 1, delta: 5 }).unwrap();
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    show.press(2_000, 1, Button::B);
    show.press(4_000, 2, Button::A);
    let due = show.game.due_command(10_000 + PRESS_GRACE_MS).unwrap();
    show.run(10_000 + PRESS_GRACE_MS, due).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Closed);
    assert_eq!((show.score(1), show.score(2)), (5 + 90, -20));
    assert!(show.game.view(10_000 + PRESS_GRACE_MS).results.is_some(), "the results are on screen");
    show
}

#[test]
fn a_closed_question_does_not_restart_as_its_results_are_on_screen() {
    let mut show = closed_on_time_up();
    assert!(!show.game.controls().restart_question);
    assert_eq!(show.run(11_000, Command::RestartQuestion), Err(GameError::NotNow));
    show.run(12_000, Command::Next).unwrap();
    assert_eq!(show.run(13_000, Command::RestartQuestion), Err(GameError::NotNow), "nor once revealed");
}

#[test]
fn a_journal_begun_under_rules_version_3_restarts_a_closed_question_as_then() {
    let show = closed_on_time_up();
    let mut journal = show.journal.clone();
    journal.push(Stamped { at_ms: 11_000, command: Command::RestartQuestion });

    let replayed = Game::replay(show.game.quiz().clone(), &journal, 3);
    assert_eq!(step(&replayed), QuestionStep::Ready);
    let scores: Vec<i32> = replayed.players().map(|p| p.score).collect();
    assert_eq!(scores, [5, 0, 0], "a manual change stays");
    let answering: Vec<u64> = replayed.players().map(|p| p.total_answer_ms).collect();
    assert_eq!(answering, [0, 0, 0], "the answering times go with the answers");
    assert!(replayed.view(11_000).players.iter().all(|p| p.delta.is_none()));

    let today = Game::replay(show.game.quiz().clone(), &journal, RULES_VERSION);
    assert_eq!(step(&today), QuestionStep::Closed, "a restart refused today was never journaled");
}

#[test]
fn a_fastest_finger_question_closed_by_wrong_answers_or_time_up_restarts_only_under_older_rules() {
    for by_time in [false, true] {
        let mut show = Show::new(vec![question("q1", AnswerMode::FastestFinger)]);
        show.press(0, 1, Button::Big);
        show.press(0, 2, Button::Big);
        show.run(0, Command::Next).unwrap();
        show.run(0, Command::Next).unwrap();
        show.press(1_000, 1, Button::Big);
        show.run(2_000, Command::JudgeWrong).unwrap();
        if by_time {
            let due = show.game.due_command(11_000 + PRESS_GRACE_MS).unwrap();
            show.run(11_000 + PRESS_GRACE_MS, due).unwrap();
        } else {
            show.press(3_000, 2, Button::Big);
            show.run(4_000, Command::JudgeWrong).unwrap();
        }
        assert_eq!(step(&show.game), QuestionStep::Closed, "closed by time: {by_time}");
        assert_eq!(show.run(20_000, Command::RestartQuestion), Err(GameError::NotNow));

        let mut journal = show.journal.clone();
        journal.push(Stamped { at_ms: 20_000, command: Command::RestartQuestion });
        let replayed = Game::replay(show.game.quiz().clone(), &journal, 3);
        assert_eq!(step(&replayed), QuestionStep::Ready, "closed by time: {by_time}");
        assert!(replayed.players().all(|p| p.score == 0), "the penalties are taken back");
    }
}

#[test]
fn a_restart_takes_back_the_penalty_of_a_player_switched_off_since() {
    let mut show = Show::new(vec![question("q1", AnswerMode::FastestFinger)]);
    for buzzer in 1..=3 {
        show.press(0, buzzer, Button::Big);
    }
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    show.press(1_000, 1, Button::Big);
    show.run(2_000, Command::JudgeWrong).unwrap();
    show.run(3_000, Command::SetPlayerEnabled { buzzer: 1, enabled: false }).unwrap();
    assert_eq!(show.score(1), -20);
    show.run(4_000, Command::RestartQuestion).unwrap();
    assert_eq!(show.score(1), 0);
    assert_eq!(step(&show.game), QuestionStep::Ready);
    assert_eq!(Game::replay(show.game.quiz().clone(), &show.journal, RULES_VERSION), show.game);
}

#[test]
fn a_question_in_play_cannot_be_jumped_away_from() {
    let mut show = Show::new(vec![question("q1", AnswerMode::FastestFinger), question("q2", AnswerMode::Everyone)]);
    show.press(0, 1, Button::Big);
    show.run(0, Command::Next).unwrap();
    assert!(show.game.controls().go_to, "a question not started yet can be left");
    assert_eq!(show.run(0, Command::RestartQuestion), Err(GameError::NotNow));
    show.run(0, Command::Next).unwrap();
    for buzzed in [false, true] {
        if buzzed {
            show.press(1_000, 1, Button::Big);
        }
        assert!(!show.game.controls().go_to);
        assert_eq!(show.run(2_000, Command::GoTo { slide: 1 }), Err(GameError::NotNow));
        assert_eq!(show.run(2_000, Command::GoToFinal), Err(GameError::NotNow));
    }
    show.run(3_000, Command::JudgeRight).unwrap();
    assert!(show.game.controls().go_to);
    show.run(4_000, Command::GoTo { slide: 1 }).unwrap();
}

#[test]
fn final_scores_reveal_step_by_step() {
    let mut show = Show::new(vec![]);
    show.run(0, Command::Next).unwrap();
    for expected in 1..=4 {
        show.run(0, Command::Next).unwrap();
        assert_eq!(show.game.phase(), &Phase::Final { step: expected });
    }
    assert_eq!(show.run(0, Command::Next), Err(GameError::NotNow));
}

#[test]
fn the_final_ranking_sounds_each_place_a_player_holds_and_then_the_winner() {
    let sound = |cue| vec![Effect::Sound { cue }];
    // Second place is shared by two players, so third is held by nobody.
    let mut show = Show::new(vec![]);
    for buzzer in 1..=3 {
        show.press(0, buzzer, Button::Big);
    }
    show.run(0, Command::AdjustScore { buzzer: 1, delta: 50 }).unwrap();
    show.run(0, Command::Next).unwrap();
    assert_eq!(show.game.phase(), &Phase::Final { step: 0 });
    let steps: Vec<Vec<Effect>> = (1..=FINAL_LAST_STEP).map(|_| show.run(0, Command::Next).unwrap()).collect();
    assert_eq!(steps, [vec![], sound(Cue::Place), sound(Cue::Winner), vec![]]);
    // With nobody switched on, no place is held and nothing sounds.
    let mut empty = Show::new(vec![]);
    empty.run(0, Command::Next).unwrap();
    assert!((1..=FINAL_LAST_STEP).all(|_| empty.run(0, Command::Next).unwrap().is_empty()));
}

#[test]
fn the_leaderboard_sounds_when_it_opens_only() {
    let mut show = Show::new(vec![billboard("intro")]);
    show.run(0, Command::Next).unwrap();
    let open = Command::ShowLeaderboard { visible: true };
    assert_eq!(show.run(0, open.clone()).unwrap(), [Effect::Sound { cue: Cue::Leaderboard }]);
    assert_eq!(show.run(0, open).unwrap(), [], "already open");
    assert_eq!(show.run(0, Command::ShowLeaderboard { visible: false }).unwrap(), []);
}

#[test]
fn the_music_follows_the_shows_moment() {
    let mut show = Show::new(vec![billboard("intro"), question("q", AnswerMode::FastestFinger), question("e", AnswerMode::Everyone)]);
    let music = |show: &Show| show.game.view(0).music;
    assert_eq!(music(&show), Some(SoundSlot::LobbyMusic));
    show.press(0, 1, Button::Big);
    show.run(0, Command::Next).unwrap();
    assert_eq!(music(&show), Some(SoundSlot::BetweenMusic));
    show.run(0, Command::Next).unwrap();
    assert_eq!(music(&show), None, "a question on screen waits in silence");
    show.run(0, Command::Next).unwrap();
    assert_eq!(music(&show), Some(SoundSlot::ClockMusic));
    show.run(10, Command::PauseClock).unwrap();
    assert_eq!(music(&show), None, "the music pauses with the clock");
    show.run(20, Command::ResumeClock).unwrap();
    show.press(30, 1, Button::Big);
    assert_eq!(music(&show), None, "a buzz is judged in silence");
    show.run(40, Command::ShowLeaderboard { visible: true }).unwrap();
    assert_eq!(music(&show), Some(SoundSlot::BetweenMusic));
    show.run(50, Command::ShowLeaderboard { visible: false }).unwrap();
    show.run(60, Command::JudgeRight).unwrap();
    assert_eq!(music(&show), Some(SoundSlot::BetweenMusic), "back once the answer is shown");
    show.run(70, Command::Next).unwrap();
    show.run(80, Command::Next).unwrap();
    show.run(90, Command::CloseQuestion).unwrap();
    assert_eq!(music(&show), None, "the answers are in, not shown");
    show.run(100, Command::GoToFinal).unwrap();
    assert_eq!(music(&show), Some(SoundSlot::BuildUpMusic));
    for _ in 0..3 {
        show.run(110, Command::Next).unwrap();
    }
    assert_eq!(show.game.phase(), &Phase::Final { step: 3 });
    assert_eq!(music(&show), Some(SoundSlot::WinnerMusic));
}

#[test]
fn start_over_is_refused_before_the_slides_and_go_to_final_in_the_final() {
    let mut with_welcome = quiz(vec![question("q1", AnswerMode::Everyone), final_slide("end")]);
    with_welcome.welcome.on = true;
    let taken = |game: &Game, command: Command| game.clone().apply(&Stamped { at_ms: 1_000, command });
    let mut show = Show { game: Game::new(with_welcome.clone()), journal: Vec::new() };
    // On the welcome screen and in the lobby nothing is there to start over.
    for phase in [Phase::Welcome, Phase::Lobby] {
        assert_eq!(show.game.phase(), &phase);
        let controls = show.game.controls();
        assert!(!controls.start_over && controls.go_to && controls.go_to_final, "{phase:?}");
        assert_eq!(taken(&show.game, Command::StartOver), Err(GameError::NotNow), "{phase:?}");
        for command in [Command::GoTo { slide: 0 }, Command::GoToFinal, Command::ResetScores] {
            assert!(taken(&show.game, command.clone()).is_ok(), "{command:?} in {phase:?}");
        }
        show.run(500, Command::Next).unwrap();
    }
    // In the final, Go to final would only enter it again from its start.
    show.run(2_000, Command::GoToFinal).unwrap();
    show.run(2_500, Command::Next).unwrap();
    assert_eq!(show.game.phase(), &Phase::Final { step: 1 });
    let refuses_go_to_final = |game: &Game| {
        let controls = game.controls();
        assert!(!controls.go_to_final && controls.start_over && controls.go_to, "{:?}", game.phase());
        assert_eq!(taken(game, Command::GoToFinal), Err(GameError::NotNow));
        assert!(taken(game, Command::StartOver).is_ok() && taken(game, Command::GoTo { slide: 0 }).is_ok());
    };
    refuses_go_to_final(&show.game);
    // Past the last slide of a quiz without a final slide, too.
    let mut without = Show::new(vec![question("q1", AnswerMode::Everyone)]);
    without.run(0, Command::GoToFinal).unwrap();
    assert_eq!(without.game.phase(), &Phase::Final { step: 0 });
    refuses_go_to_final(&without.game);

    // A show begun before rules version 9 takes both as it did.
    let mut old = Show { game: Game::replay(with_welcome, &[], 8), journal: Vec::new() };
    for _ in 0..2 {
        let controls = old.game.controls();
        assert!(controls.start_over && controls.go_to_final, "{:?}", old.game.phase());
        assert!(taken(&old.game, Command::StartOver).is_ok() && taken(&old.game, Command::GoToFinal).is_ok());
        old.run(500, Command::Next).unwrap();
    }
    old.run(2_000, Command::GoToFinal).unwrap();
    let controls = old.game.controls();
    assert!(controls.go_to_final && controls.start_over);
    old.run(2_500, Command::Next).unwrap();
    assert_eq!(old.run(3_000, Command::GoToFinal).map(|_| old.game.phase().clone()), Ok(Phase::Final { step: 0 }));
}

#[test]
fn go_to_final_jumps_from_an_interim_final_ranking_to_the_real_one() {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone), final_slide("interim"), question("q2", AnswerMode::Everyone), final_slide("end")]);
    show.run(0, Command::GoTo { slide: 1 }).unwrap();
    assert_eq!(show.game.phase(), &Phase::Final { step: 0 });
    assert!(show.game.controls().go_to_final, "the final ranking it goes to is another slide");
    show.run(1_000, Command::GoToFinal).unwrap();
    assert_eq!((show.game.slide_index(), show.game.phase()), (3, &Phase::Final { step: 0 }));
    // On the real final it would only enter it again.
    assert!(!show.game.controls().go_to_final);
    assert_eq!(show.run(2_000, Command::GoToFinal), Err(GameError::NotNow));
}

#[test]
fn the_show_goes_on_to_the_final_ranking_by_itself_past_the_last_slide() {
    // The step the show takes by itself is a Go to final from a question, never refused.
    let mut show = running(show_with(vec![question("q1", AnswerMode::Everyone)], AllAnswered::NextSlide, 0));
    show.press(3_000, 1, Button::B);
    show.press(3_000, 2, Button::B);
    assert_eq!(show.game.due_command(3_000), Some(Command::GoToFinal));
    assert!(matches!(show.game.phase(), Phase::Question(_)) && show.game.controls().go_to_final);
    run_due(&mut show, 3_000);
    assert_eq!(show.game.phase(), &Phase::Final { step: 0 });
}

fn final_slide(id: &str) -> Slide {
    Slide::new(id, SlideContent::Final { title: "Winners".into() })
}

fn billboard(id: &str) -> Slide {
    Slide::new(id, SlideContent::Billboard { title: id.into(), text: String::new() })
}

#[test]
fn a_final_slide_shows_the_ranking_where_it_stands_and_the_show_ends_with_the_last_slide() {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone), final_slide("final"), billboard("thanks")]);
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::GoTo { slide: 1 }).unwrap();
    assert_eq!(show.game.phase(), &Phase::Final { step: 0 });
    // The final slide is on screen, so its sound and background play.
    assert_eq!(show.game.current_slide().map(|s| s.id.as_str()), Some("final"));
    assert_eq!(show.game.view(0).next_slide, Some(2));
    for expected in 1..=4 {
        show.run(0, Command::Next).unwrap();
        assert_eq!(show.game.phase(), &Phase::Final { step: expected });
    }
    show.run(0, Command::Next).unwrap();
    assert_eq!(show.game.current_slide().map(|s| s.id.as_str()), Some("thanks"));
    // No second ranking after the last slide: the quiz has its own.
    assert!(!show.game.controls().next);
    assert_eq!(show.run(0, Command::Next), Err(GameError::NotNow));
    assert_eq!(show.game.view(0).next_slide, None);

    show.run(0, Command::GoToFinal).unwrap();
    assert_eq!(show.game.current_slide().map(|s| s.id.as_str()), Some("final"));
    assert_eq!(show.game.phase(), &Phase::Final { step: 0 });
}

#[test]
fn a_final_slide_at_the_end_ends_the_show_after_the_full_ranking() {
    let mut show = Show::new(vec![billboard("intro"), final_slide("final")]);
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    assert_eq!(show.game.current_slide().map(|s| s.id.as_str()), Some("final"));
    while show.game.controls().next {
        show.run(0, Command::Next).unwrap();
    }
    assert_eq!(show.game.phase(), &Phase::Final { step: FINAL_LAST_STEP });
    assert_eq!(show.game.current_slide().map(|s| s.id.as_str()), Some("final"));
}

#[test]
fn an_explanation_follows_the_revealed_question_and_scores_nothing() {
    let explanation = Slide::new("e1", SlideContent::Explanation { text: "Because.".into() });
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone), explanation]);
    show.press(0, 1, Button::Big);
    show.run(0, Command::Next).unwrap(); // q1 ready
    show.run(10, Command::Next).unwrap(); // clock runs
    show.press(20, 1, Button::B); // right; the only player, so the question closes
    show.run(30, Command::Next).unwrap(); // reveal
    show.run(40, Command::Next).unwrap(); // explanation
    assert_eq!(show.game.phase(), &Phase::Explanation);
    let score = show.score(1);
    assert!(show.press(50, 1, Button::A).is_empty());
    assert_eq!(show.score(1), score);
    show.run(60, Command::Next).unwrap();
    assert_eq!(show.game.phase(), &Phase::Final { step: 0 });
}

#[test]
fn go_to_final_skips_the_remaining_slides() {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone), question("q2", AnswerMode::Everyone)]);
    show.run(0, Command::Next).unwrap();
    show.run(20, Command::GoToFinal).unwrap();
    assert_eq!(show.game.phase(), &Phase::Final { step: 0 });
    assert!(show.game.current_slide().is_none());
}

#[test]
fn clock_view_carries_the_falling_points() {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone)]);
    show.press(0, 1, Button::Big);
    show.run(1_000, Command::Next).unwrap(); // to q1, Ready
    assert_eq!(show.game.clock_view(1_000), None);
    show.run(2_000, Command::Next).unwrap(); // clock starts at 2.0 s, 10 s limit

    let clock = show.game.clock_view(7_000).unwrap();
    assert_eq!(clock.elapsed_ms, 5_000);
    assert_eq!(clock.remaining_ms, Some(5_000));
    assert!(clock.running);
    // 100 falling to 50 over 10 s: halfway is 75.
    assert_eq!(clock.points, 75);
    assert_eq!(show.game.view(7_000).clock, Some(clock));
}

#[test]
fn view_marks_each_answer_right_or_wrong() {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone)]);
    for b in 1..=3 {
        show.press(0, b, Button::Big);
    }
    show.run(1_000, Command::Next).unwrap();
    show.run(2_000, Command::Next).unwrap();
    show.press(3_000, 1, Button::B); // correct is index 1
    show.press(3_500, 2, Button::D);

    let view = show.game.view(4_000);
    let correct = |buzzer: u16| view.players.iter().find(|p| p.buzzer == buzzer).unwrap().answer_correct;
    assert_eq!(correct(1), Some(true));
    assert_eq!(correct(2), Some(false));
    assert_eq!(correct(3), None);
}

#[test]
fn view_counts_results_of_the_players_the_question_counted() {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone)]);
    for b in 1..=3 {
        show.press(0, b, Button::Big);
    }
    show.run(1_000, Command::Next).unwrap();
    show.run(2_000, Command::Next).unwrap();
    show.press(3_000, 1, Button::B); // right
    show.press(3_500, 2, Button::D); // wrong, then switched off
    show.run(4_000, Command::SetPlayerEnabled { buzzer: 2, enabled: false }).unwrap();
    assert_eq!(show.game.view(4_000).results, None);
    show.run(5_000, Command::CloseQuestion).unwrap();
    let view = show.game.view(5_000);
    assert_eq!(view.results, Some(AnswerResults { right: 1, wrong: 0, none: 1 }));
    assert_eq!(view.answered_count, 1);
}

#[test]
fn switching_off_the_last_player_to_answer_closes_the_question_and_later_switches_change_nothing() {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone)]);
    for buzzer in 1..=3 {
        show.press(0, buzzer, Button::Big);
    }
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    show.press(1_000, 1, Button::B); // right
    show.press(2_000, 2, Button::A); // wrong
    let effects = show.run(3_000, Command::SetPlayerEnabled { buzzer: 3, enabled: false }).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Closed, "nobody is left to answer");
    assert_eq!(effects, [Effect::Lights { lights: vec![(3, Light::Locked)] }, Effect::Lights { lights: vec![(1, Light::Off), (2, Light::Off)] }]);
    assert_eq!((show.score(1), show.score(2), show.score(3)), (95, -20, 0));

    // Who counts was settled when the question closed.
    show.run(4_000, Command::SetPlayerEnabled { buzzer: 1, enabled: false }).unwrap();
    let effects = show.run(4_000, Command::SetPlayerEnabled { buzzer: 3, enabled: true }).unwrap();
    assert_eq!(effects, [Effect::Lights { lights: vec![(3, Light::Off)] }]);
    let view = show.game.view(4_000);
    assert_eq!(view.results, Some(AnswerResults { right: 1, wrong: 1, none: 0 }));
    assert_eq!(view.answer_counts, Some(vec![1, 1, 0, 0]));
    show.run(5_000, Command::SetPlayerEnabled { buzzer: 1, enabled: true }).unwrap();
    let effects = show.run(6_000, Command::Next).unwrap();
    assert!(effects.contains(&Effect::Lights { lights: vec![(1, Light::Correct), (2, Light::Wrong), (3, Light::Off)] }));
    assert_eq!(show.game.counted().iter().copied().collect::<Vec<_>>(), [1, 2]);
    assert_eq!(Game::replay(show.game.quiz().clone(), &show.journal, RULES_VERSION), show.game);
}

#[test]
fn a_player_switched_on_mid_question_joins_at_the_next_and_one_switched_off_cannot_buzz() {
    let mut show = Show::new(vec![question("q1", AnswerMode::FastestFinger), question("q2", AnswerMode::FastestFinger)]);
    for buzzer in 1..=3 {
        show.press(0, buzzer, Button::Big);
    }
    show.run(0, Command::SetPlayerEnabled { buzzer: 3, enabled: false }).unwrap();
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    assert!(show.press(500, 3, Button::Big).is_empty(), "switched off");
    // The others' buzzer timers count from the start, so 3 joins at the next question.
    let effects = show.run(600, Command::SetPlayerEnabled { buzzer: 3, enabled: true }).unwrap();
    assert_eq!(effects, [Effect::Lights { lights: vec![(3, Light::Locked)] }]);
    assert!(show.press(700, 3, Button::Big).is_empty(), "joins at the next question");

    show.press(1_000, 1, Button::Big);
    let effects = show.run(2_000, Command::JudgeWrong).unwrap();
    assert_eq!(show.score(1), -20);
    assert!(effects.contains(&Effect::Lights { lights: vec![(2, Light::Ready), (3, Light::Locked)] }));
    show.run(2_500, Command::SetPlayerEnabled { buzzer: 1, enabled: false }).unwrap();
    show.run(2_500, Command::SetPlayerEnabled { buzzer: 1, enabled: true }).unwrap();
    assert!(show.press(3_000, 1, Button::Big).is_empty(), "still locked out");
    // Only 2 is left; switching it off leaves nobody to buzz.
    let effects = show.run(5_000, Command::SetPlayerEnabled { buzzer: 2, enabled: false }).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Closed);
    assert_eq!(effects[1], Effect::Lights { lights: vec![(1, Light::Off), (3, Light::Off)] });
    let answering: Vec<u64> = show.game.players().map(|p| p.total_answer_ms).collect();
    assert_eq!(answering, [0, 0, 0], "wrong answers add no answering time");
    assert_eq!(show.game.view(5_000).answer_counts, None, "fastest finger counts no answers");

    show.run(6_000, Command::Next).unwrap();
    show.run(6_000, Command::Next).unwrap();
    show.run(6_000, Command::Next).unwrap();
    show.press(7_000, 3, Button::Big);
    assert!(matches!(step(&show.game), QuestionStep::Buzzed { buzzer: 3, .. }), "in from the next question");
}

#[test]
fn enabling_players_who_are_on_leaves_them_in_the_fastest_finger_question() {
    let mut show = Show::new(vec![question("q1", AnswerMode::FastestFinger)]);
    for buzzer in 1..=2 {
        show.press(0, buzzer, Button::Big);
    }
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    // The Teams tab sends Enable for every selected row.
    for buzzer in 1..=2 {
        let effects = show.run(500, Command::SetPlayerEnabled { buzzer, enabled: true }).unwrap();
        assert_eq!(effects, [Effect::Lights { lights: vec![(buzzer, Light::Ready)] }]);
    }
    assert!(matches!(step(&show.game), QuestionStep::Running { .. }), "still open");
    assert!(show.game.view(500).players.iter().all(|p| !p.joins_next && !p.locked_out));
    show.press(1_000, 2, Button::Big);
    assert!(matches!(step(&show.game), QuestionStep::Buzzed { buzzer: 2, .. }));
}

#[test]
fn a_buzzer_new_to_the_show_mid_fastest_finger_plays_from_the_next_question() {
    let mut show = Show::new(vec![question("q1", AnswerMode::FastestFinger), question("q2", AnswerMode::Everyone)]);
    show.press(0, 1, Button::Big);
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    // A press registers a buzzer whenever it comes, an added player too.
    assert_eq!(show.press(500, 2, Button::Big), [Effect::Lights { lights: vec![(2, Light::Locked)] }]);
    assert_eq!(show.run(500, Command::AddPlayer { buzzer: 3, name: "Late".into() }).unwrap(), [Effect::Lights { lights: vec![(3, Light::Locked)] }]);
    assert!(show.press(700, 3, Button::Big).is_empty(), "plays from the next question");
    let view = show.game.view(700);
    let joining: Vec<u16> = view.players.iter().filter(|p| p.joins_next).map(|p| p.buzzer).collect();
    assert_eq!(joining, [2, 3]);
    assert!(view.players.iter().all(|p| !p.locked_out), "not marked as answered wrong");
    assert!(matches!(step(&show.game), QuestionStep::Running { .. }), "1 is left to buzz");

    // In the next question, everyone answers; a buzzer new to it answers at once.
    show.run(1_000, Command::CloseQuestion).unwrap();
    show.run(1_000, Command::Next).unwrap();
    show.run(1_000, Command::Next).unwrap();
    show.run(1_000, Command::Next).unwrap();
    assert!(show.game.view(1_000).players.iter().all(|p| !p.joins_next));
    show.press(1_500, 4, Button::B);
    assert_eq!(show.game.responses().get(&4).map(|r| r.button), Some(Button::B));
    assert_eq!(Game::replay(show.game.quiz().clone(), &show.journal, RULES_VERSION), show.game);
}

#[test]
fn a_player_switched_on_mid_question_could_buzz_at_once_under_older_rules() {
    let mut show = Show::new(vec![question("q1", AnswerMode::FastestFinger)]);
    for buzzer in 1..=2 {
        show.press(0, buzzer, Button::Big);
    }
    show.run(0, Command::SetPlayerEnabled { buzzer: 2, enabled: false }).unwrap();
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    show.run(600, Command::SetPlayerEnabled { buzzer: 2, enabled: true }).unwrap();
    show.journal.push(Stamped { at_ms: 1_000, command: Command::Press { buzzer: 2, button: Button::Big } });
    let replayed = Game::replay(show.game.quiz().clone(), &show.journal, 4);
    assert!(matches!(step(&replayed), QuestionStep::Buzzed { buzzer: 2, .. }));
}

/// A fastest-finger question with `answers` answers.
fn fastest_finger_with(answers: usize) -> Slide {
    let mut slide = question("ff", AnswerMode::FastestFinger);
    let SlideContent::Question(q) = &mut slide.content else { unreachable!() };
    q.answers = (0..answers).map(|i| format!("answer {i}")).collect();
    q.correct = vec![CorrectAnswer::full(0)];
    slide
}

/// Which of A, B, C, D and the big button buzz in on `slide`, as their
/// answer letters, `*` for the big one.
fn buzz_buttons(slide: Slide, rules_version: u32) -> String {
    let buttons = [(Button::A, 'A'), (Button::B, 'B'), (Button::C, 'C'), (Button::D, 'D'), (Button::Big, '*')];
    buttons
        .into_iter()
        .filter(|&(button, _)| {
            let mut show = Show::new(vec![slide.clone()]);
            show.press(0, 1, Button::Big);
            show.run(0, Command::Next).unwrap();
            show.run(0, Command::Next).unwrap();
            show.journal.push(Stamped { at_ms: 1_000, command: Command::Press { buzzer: 1, button } });
            let game = Game::replay(show.game.quiz().clone(), &show.journal, rules_version);
            matches!(step(&game), QuestionStep::Buzzed { buzzer: 1, button: buzzed, .. } if buzzed == button)
        })
        .map(|(_, letter)| letter)
        .collect()
}

#[test]
fn a_fastest_finger_question_with_answers_a_to_d_buzzes_with_them() {
    assert_eq!(buzz_buttons(fastest_finger_with(4), RULES_VERSION), "ABCD");
    assert_eq!(buzz_buttons(fastest_finger_with(3), RULES_VERSION), "ABC", "no answer D");
    assert_eq!(buzz_buttons(fastest_finger_with(1), RULES_VERSION), "A");
    // Answered aloud, or with E and F read out: the big button.
    assert_eq!(buzz_buttons(fastest_finger_with(0), RULES_VERSION), "*");
    assert_eq!(buzz_buttons(fastest_finger_with(5), RULES_VERSION), "*");
    assert_eq!(buzz_buttons(fastest_finger_with(6), RULES_VERSION), "*");
    // Before rules version 5 any button buzzed.
    assert_eq!(buzz_buttons(fastest_finger_with(4), 4), "ABCD*");
    assert_eq!(buzz_buttons(fastest_finger_with(0), 4), "ABCD*");
}

#[test]
fn a_button_that_does_not_buzz_in_is_ignored_and_the_buzz_keeps_its_answer() {
    let mut show = Show::new(vec![fastest_finger_with(4)]);
    show.press(0, 1, Button::Big);
    show.press(0, 2, Button::A);
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    let big = Stamped { at_ms: 1_000, command: Command::Press { buzzer: 1, button: Button::Big } };
    assert!(show.game.ignores(&big), "neither journaled nor shown");
    show.press(1_100, 2, Button::C);
    assert!(matches!(step(&show.game), QuestionStep::Buzzed { buzzer: 2, button: Button::C, .. }));
    assert_eq!(show.game.buzzer_mode(), BuzzerMode::Buzzed);
}

#[test]
fn the_lights_of_a_wrong_judgement_merge_into_one_per_buzzer() {
    let mut show = Show::new(vec![question("q1", AnswerMode::FastestFinger)]);
    show.press(0, 1, Button::Big);
    show.press(0, 2, Button::Big);
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    show.press(1_000, 1, Button::Big);
    let effects = show.run(2_000, Command::JudgeWrong).unwrap();
    assert_eq!(Effect::lights(&effects), [(1, Light::Wrong), (2, Light::Ready)]);
    // The last wrong answer closes the question: the others go dark.
    show.press(3_000, 2, Button::Big);
    let effects = show.run(4_000, Command::JudgeWrong).unwrap();
    assert_eq!(Effect::lights(&effects), [(1, Light::Off), (2, Light::Wrong)]);
    assert!(Effect::lights(&[Effect::Sound { cue: Cue::Wrong }]).is_empty());
}

#[test]
fn the_last_wrong_buzz_closes_the_question_and_darkens_the_other_lights() {
    let mut show = Show::new(vec![question("q1", AnswerMode::FastestFinger)]);
    show.press(0, 1, Button::Big);
    show.press(0, 2, Button::Big);
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    show.press(1_000, 1, Button::Big);
    show.run(2_000, Command::JudgeWrong).unwrap();
    show.press(3_000, 2, Button::Big);
    let effects = show.run(4_000, Command::JudgeWrong).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Closed);
    assert_eq!(
        effects,
        [
            Effect::Lights { lights: vec![(2, Light::Wrong)] },
            Effect::Sound { cue: Cue::Wrong },
            Effect::Lights { lights: vec![(1, Light::Off)] },
        ]
    );
    // The reveal darkens it too, as nobody won.
    let effects = show.run(5_000, Command::Next).unwrap();
    assert_eq!(effects, [Effect::Lights { lights: vec![(1, Light::Off), (2, Light::Off)] }, Effect::Sound { cue: Cue::Reveal }]);
}

#[test]
fn a_wrong_buzz_shows_wrong_until_its_question_is_revealed() {
    let mut show = Show::new(vec![question("q1", AnswerMode::FastestFinger)]);
    for buzzer in 1..=3 {
        show.press(0, buzzer, Button::Big);
    }
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    show.press(1_000, 1, Button::Big);
    let effects = show.run(2_000, Command::JudgeWrong).unwrap();
    assert_eq!(
        effects,
        [
            Effect::Lights { lights: vec![(1, Light::Wrong)] },
            Effect::Sound { cue: Cue::Wrong },
            Effect::Lights { lights: vec![(2, Light::Ready), (3, Light::Ready)] },
        ]
    );
    let effects = show.press(3_000, 2, Button::Big);
    assert!(effects.contains(&Effect::Lights { lights: vec![(1, Light::Wrong), (2, Light::First), (3, Light::Ready)] }), "{effects:?}");
    // Team 3 waits its turn behind team 2, which answers right: the winner is lit, the others out.
    show.press(3_500, 3, Button::Big);
    assert_eq!(show.game.lights(), [(1, Light::Wrong), (2, Light::First), (3, Light::Waiting)]);
    show.run(4_000, Command::JudgeRight).unwrap();
    assert_eq!(show.game.lights(), [(1, Light::Locked), (2, Light::Correct), (3, Light::Locked)]);
}

#[test]
fn a_journal_begun_under_rules_version_2_replays_switching_a_player_off_as_then() {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone)]);
    show.press(0, 1, Button::Big);
    show.press(0, 2, Button::Big);
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    show.press(1_000, 1, Button::B);
    let mut journal = show.journal.clone();
    journal.push(Stamped { at_ms: 2_000, command: Command::SetPlayerEnabled { buzzer: 2, enabled: false } });
    // Version 2 left the question open, so the quizmaster closed it with Next.
    journal.push(Stamped { at_ms: 3_000, command: Command::Next });

    let replayed = Game::replay(show.game.quiz().clone(), &journal, 2);
    assert_eq!(step(&replayed), QuestionStep::Closed);
    let today = Game::replay(show.game.quiz().clone(), &journal, RULES_VERSION);
    assert_eq!(step(&today), QuestionStep::Revealed { winner: None }, "today the switch closes it");
    // Resumed, the show goes on under version 2, so the switch and the Next do as they did then.
    let mut resumed = Game::replay(show.game.quiz().clone(), &show.journal, 2);
    for stamped in &journal[show.journal.len()..] {
        resumed.apply(stamped).unwrap();
    }
    assert_eq!(resumed, replayed);
}

#[test]
fn recovery_restarts_a_question_whose_buzz_waited_for_judgement() {
    let mut show = Show::new(vec![question("q1", AnswerMode::FastestFinger)]);
    show.press(0, 1, Button::Big);
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    show.press(1_000, 1, Button::Big);
    let mut crashed = Game::replay(show.game.quiz().clone(), &show.journal, RULES_VERSION);
    let command = crashed.recovery_command().expect("a buzz waiting for judgement needs recovery");
    crashed.apply(&Stamped { at_ms: 60_000, command }).unwrap();
    assert_eq!(step(&crashed), QuestionStep::Ready);
    assert_eq!(crashed.players().map(|p| p.score).collect::<Vec<_>>(), [0]);
}

#[test]
fn an_untimed_question_never_runs_out_and_scores_its_full_points() {
    let mut slide = question("q1", AnswerMode::Everyone);
    if let SlideContent::Question(q) = &mut slide.content {
        q.time_limit_s = 0;
    }
    let mut show = Show::new(vec![slide]);
    show.press(0, 1, Button::Big);
    show.press(0, 2, Button::Big);
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    let late = 3_600_000;
    assert_eq!(show.game.due_command(late), None);
    let clock = show.game.clock_view(late).unwrap();
    assert_eq!((clock.remaining_ms, clock.elapsed_ms, clock.points), (None, late, 100));
    show.press(late, 1, Button::B);
    show.run(late + 1, Command::Next).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Closed);
    assert_eq!((show.score(1), show.score(2)), (100, 0));
}

#[test]
fn a_jump_past_the_last_slide_and_a_second_player_on_one_buzzer_are_refused() {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone)]);
    assert_eq!(show.run(0, Command::GoTo { slide: 1 }), Err(GameError::NoSuchSlide(1)));
    show.run(0, Command::AddPlayer { buzzer: 1, name: "Ann".into() }).unwrap();
    assert_eq!(show.run(0, Command::AddPlayer { buzzer: 1, name: "Bob".into() }), Err(GameError::DuplicateBuzzer(1)));
    assert_eq!(show.game.players().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Ann"]);
}

#[test]
fn a_name_is_the_same_however_its_accents_are_encoded() {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone)]);
    show.press(0, 1, Button::Big);
    show.press(0, 2, Button::Big);
    // As pasted from a macOS file name: "e" and an accent rather than "é".
    let decomposed = "Z\u{30c}lut\u{30c}ouc\u{30c}ky\u{301}";
    show.run(0, Command::SetTeams { names: names(&["Žluťoučký", decomposed, "Kůň"]) }).unwrap();
    assert_eq!(show.game.teams(), ["Žluťoučký", "Kůň"]);
    show.run(0, Command::PairTeam { buzzer: 1, name: decomposed.into() }).unwrap();
    assert_eq!(teams(&show.game), [("Žluťoučký".to_string(), Some(1)), ("Kůň".to_string(), None)]);
    assert_eq!(show.game.players().next().unwrap().name, "Žluťoučký", "kept composed");
    show.run(0, Command::RenamePlayer { buzzer: 2, name: "žluťoučký".into() }).unwrap();
    let players: Vec<&str> = show.game.players().map(|p| p.name.as_str()).collect();
    assert_eq!(players, ["", "žluťoučký"], "the name moved to the other buzzer");
}

/// A show of `slides` whose quiz takes `all_answered` after `delay_s`.
fn show_with(slides: Vec<Slide>, all_answered: AllAnswered, delay_s: u8) -> Show {
    show_with_settings(slides, QuizSettings { all_answered, all_answered_delay_s: delay_s, ..stepped() })
}

/// A show of `slides` whose quiz has `settings`.
fn show_with_settings(slides: Vec<Slide>, settings: QuizSettings) -> Show {
    let quiz = Quiz { settings, ..quiz(slides) };
    Show { game: Game::new(quiz), journal: Vec::new() }
}

/// Two players, and the first slide's question running from 2 s.
fn running(mut show: Show) -> Show {
    show.press(0, 1, Button::Big);
    show.press(0, 2, Button::Big);
    show.run(1_000, Command::Next).unwrap();
    show.run(2_000, Command::Next).unwrap();
    show
}

/// Applies the command due at `now`, as the app's show thread does.
fn run_due(show: &mut Show, now: u64) {
    let due = show.game.due_command(now).expect("a command is due");
    show.run(now, due).unwrap();
}

#[test]
fn by_default_a_question_everyone_answered_waits_for_next() {
    let mut show = running(Show::new(vec![question("q1", AnswerMode::Everyone)]));
    show.press(3_000, 1, Button::B);
    show.press(4_000, 2, Button::A);
    assert_eq!(step(&show.game), QuestionStep::Closed);
    assert_eq!(show.game.due_command(60_000), None);
    assert_eq!(show.game.view(60_000).auto_step, None);
    assert!(!show.game.controls().pause_clock);
}

#[test]
fn once_everyone_answered_the_answer_is_shown_after_the_wait() {
    let mut show = running(show_with(vec![question("q1", AnswerMode::Everyone)], AllAnswered::Reveal, 3));
    show.press(3_000, 1, Button::B);
    assert_eq!(show.game.due_command(3_500), None, "one player has yet to answer");
    show.press(4_000, 2, Button::A);
    assert_eq!(step(&show.game), QuestionStep::Closed);
    assert_eq!(show.game.view(5_000).auto_step, Some(AutoStepView { action: AutoStep::Reveal, in_ms: 2_000, total_ms: 3_000 }));
    assert!(show.game.controls().pause_clock, "the quizmaster can hold it");
    assert_eq!(show.game.due_command(6_999), None);
    assert_eq!(show.game.due_command(7_000), Some(Command::Next));
    run_due(&mut show, 7_000);
    assert_eq!(step(&show.game), QuestionStep::Revealed { winner: None });
    assert_eq!(show.game.due_command(60_000), None, "the next slide waits for the quizmaster");
    assert_eq!(show.game.view(60_000).auto_step, None);

    // The step is journaled, so the show replays to the same place.
    let replayed = Game::replay(show.game.quiz().clone(), &show.journal, RULES_VERSION);
    assert_eq!(replayed.phase(), show.game.phase());
}

#[test]
fn once_everyone_answered_the_show_goes_on_without_the_answer() {
    let slides = vec![question("q1", AnswerMode::Everyone), question("q2", AnswerMode::Everyone)];
    let mut show = running(show_with(slides, AllAnswered::NextSlide, 0));
    show.press(3_000, 1, Button::B);
    show.press(4_000, 2, Button::A);
    let scores = (show.score(1), show.score(2));
    assert_eq!(show.game.due_command(4_000), Some(Command::GoTo { slide: 1 }), "no wait");
    run_due(&mut show, 4_000);
    assert_eq!((show.game.slide_index(), step(&show.game)), (1, QuestionStep::Ready));
    assert_eq!((show.score(1), show.score(2)), scores, "the question was scored when it closed");

    // From the last slide, on to the final ranking as Next goes.
    show.run(5_000, Command::Next).unwrap();
    show.press(6_000, 1, Button::B);
    show.press(6_000, 2, Button::B);
    assert_eq!(show.game.due_command(6_000), Some(Command::GoToFinal));
    run_due(&mut show, 6_000);
    assert_eq!(show.game.phase(), &Phase::Final { step: 0 });
}

/// Two players in `show`'s running question: team 1 answers at 3 000, the
/// quizmaster pauses the clock at 3 500 (if `paused`), and team 2 answers
/// last at 4 000, which closes the question.
fn everyone_answered_while(mut show: Show, paused: bool) -> Show {
    show.press(3_000, 1, Button::B);
    if paused {
        show.run(3_500, Command::PauseClock).unwrap();
    }
    show.press(4_000, 2, Button::A);
    assert_eq!(step(&show.game), QuestionStep::Closed);
    show
}

#[test]
fn a_question_the_quizmaster_paused_waits_for_next_once_everyone_answered() {
    for all_answered in [AllAnswered::Reveal, AllAnswered::NextSlide] {
        let slides = vec![question("q1", AnswerMode::Everyone), question("q2", AnswerMode::Everyone)];
        let mut show = everyone_answered_while(running(show_with(slides, all_answered, 3)), true);
        assert_eq!(show.game.due_command(4_000 + 3_000 + 1), None, "{all_answered:?} came by itself");
        assert_eq!(show.game.due_command(600_000), None);
        assert_eq!(show.game.view(5_000).auto_step, None);
        // Next still takes the step.
        assert_eq!(show.game.controls().next_step, Some(NextStep::ShowAnswer));
        show.run(8_000, Command::Next).unwrap();
        assert_eq!((show.game.slide_index(), step(&show.game)), (0, QuestionStep::Revealed { winner: None }));
    }
}

#[test]
fn a_question_switched_off_to_nobody_left_while_paused_waits_for_next() {
    let mut show = running(show_with(vec![question("q1", AnswerMode::Everyone)], AllAnswered::Reveal, 3));
    show.press(3_000, 1, Button::B);
    show.run(3_500, Command::PauseClock).unwrap();
    show.run(4_000, Command::SetPlayerEnabled { buzzer: 2, enabled: false }).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Closed);
    assert_eq!(show.game.due_command(600_000), None);
}

#[test]
fn a_question_everyone_answered_without_a_pause_takes_its_step_after_the_wait() {
    for all_answered in [AllAnswered::Reveal, AllAnswered::NextSlide] {
        let slides = vec![question("q1", AnswerMode::Everyone), question("q2", AnswerMode::Everyone)];
        let show = everyone_answered_while(running(show_with(slides, all_answered, 3)), false);
        assert!(show.game.due_command(7_000).is_some(), "{all_answered:?}");
    }
}

#[test]
fn a_show_begun_before_rules_version_9_takes_the_all_answered_step_of_a_paused_question() {
    let slides = vec![question("q1", AnswerMode::Everyone), question("q2", AnswerMode::Everyone)];
    let settings = QuizSettings { all_answered: AllAnswered::NextSlide, all_answered_delay_s: 3, ..stepped() };
    let quiz = Quiz { settings, ..quiz(slides) };
    let older = Show { game: Game::replay(quiz.clone(), &[], 8), journal: Vec::new() };
    let show = everyone_answered_while(running(older), true);
    assert_eq!(show.game.due_command(7_000), Some(Command::GoTo { slide: 1 }));
    assert_eq!(Game::replay(quiz, &show.journal, 8), show.game);
}

#[test]
fn the_quizmaster_can_step_in_or_hold_the_step_while_it_waits() {
    let answered = |show: &mut Show| {
        show.press(3_000, 1, Button::B);
        show.press(4_000, 2, Button::A);
    };
    // Next first: the answer shows now, and nothing more happens by itself.
    let mut show = running(show_with(vec![question("q1", AnswerMode::Everyone)], AllAnswered::NextSlide, 5));
    answered(&mut show);
    show.run(5_000, Command::Next).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Revealed { winner: None });
    assert_eq!(show.game.due_command(60_000), None);

    // Held: the question waits for Next, as without the setting.
    let mut show = running(show_with(vec![question("q1", AnswerMode::Everyone)], AllAnswered::Reveal, 5));
    answered(&mut show);
    show.run(5_000, Command::PauseClock).unwrap();
    assert_eq!(show.game.due_command(60_000), None);
    assert_eq!(show.game.view(5_000).auto_step, None);
    assert!(!show.game.controls().pause_clock);
    assert_eq!(show.run(6_000, Command::PauseClock), Err(GameError::NotNow), "held once");
    let replayed = Game::replay(show.game.quiz().clone(), &show.journal, RULES_VERSION);
    assert_eq!(replayed.due_command(60_000), None, "the hold is journaled");
}

#[test]
fn a_question_closed_by_time_up_or_by_the_quizmaster_waits_for_next() {
    let mut show = running(show_with(vec![question("q1", AnswerMode::Everyone)], AllAnswered::Reveal, 0));
    show.press(3_000, 1, Button::B);
    run_due(&mut show, 12_000 + PRESS_GRACE_MS);
    assert_eq!(step(&show.game), QuestionStep::Closed);
    assert_eq!(show.game.due_command(60_000), None);

    let mut show = running(show_with(vec![question("q1", AnswerMode::Everyone)], AllAnswered::Reveal, 0));
    show.run(3_000, Command::CloseQuestion).unwrap();
    assert_eq!(show.game.due_command(60_000), None);
}

#[test]
fn everyone_answered_counts_also_when_the_last_one_is_switched_off_or_all_buzzed_wrong() {
    let mut show = running(show_with(vec![question("q1", AnswerMode::Everyone)], AllAnswered::Reveal, 1));
    show.press(3_000, 1, Button::B);
    show.run(4_000, Command::SetPlayerEnabled { buzzer: 2, enabled: false }).unwrap();
    assert_eq!(show.game.due_command(5_000), Some(Command::Next));

    let mut show = running(show_with(vec![question("q1", AnswerMode::FastestFinger)], AllAnswered::Reveal, 1));
    for (at, buzzer) in [(3_000, 1), (4_000, 2)] {
        show.press(at, buzzer, Button::Big);
        show.run(at + 500, Command::JudgeWrong).unwrap();
    }
    assert_eq!(step(&show.game), QuestionStep::Closed);
    assert_eq!(show.game.due_command(5_499), None);
    assert_eq!(show.game.due_command(5_500), Some(Command::Next));
}

/// `show` with every player having answered the running question by 4 s.
fn everyone_answered(mut show: Show) -> Show {
    show.press(3_000, 1, Button::B);
    show.press(4_000, 2, Button::A);
    show
}

#[test]
fn the_leaderboard_or_the_video_holds_the_step() {
    // The quizmaster opened the leaderboard: the step waits for their Next.
    let slides = vec![question("q1", AnswerMode::Everyone), question("q2", AnswerMode::Everyone)];
    let mut show = everyone_answered(running(show_with(slides, AllAnswered::NextSlide, 3)));
    show.run(5_000, Command::ShowLeaderboard { visible: true }).unwrap();
    assert_eq!(show.game.due_command(60_000), None);
    assert_eq!(show.game.view(5_000).auto_step, None);
    show.run(6_000, Command::ShowLeaderboard { visible: false }).unwrap();
    assert_eq!(show.game.due_command(60_000), None, "held until Next");

    // Hiding a leaderboard is no step of the quizmaster's.
    let mut show = everyone_answered(running(show_with(vec![question("q1", AnswerMode::Everyone)], AllAnswered::Reveal, 3)));
    show.run(5_000, Command::ShowLeaderboard { visible: false }).unwrap();
    assert_eq!(show.game.due_command(7_000), Some(Command::Next));

    // The quizmaster played the question's video again.
    let mut show = everyone_answered(running(show_with(vec![with_video(question("q1", AnswerMode::Everyone))], AllAnswered::Reveal, 3)));
    show.run(5_000, Command::PlayVideo).unwrap();
    assert_eq!(show.game.due_command(60_000), None);
    let replayed = Game::replay(show.game.quiz().clone(), &show.journal, RULES_VERSION);
    assert_eq!(replayed.due_command(60_000), None, "the hold replays");
}

/// A show of `slides` whose quiz has the `stepped` settings but for
/// `change`, begun under `rules_version`.
fn show_setting_under(rules_version: u32, slides: Vec<Slide>, change: impl FnOnce(&mut QuizSettings)) -> Show {
    let mut settings = stepped();
    change(&mut settings);
    let quiz = Quiz { settings, ..quiz(slides) };
    Show { game: Game::replay(quiz, &[], rules_version), journal: Vec::new() }
}

#[test]
fn a_leaderboard_already_open_holds_the_step_that_would_start() {
    let two = || vec![question("q1", AnswerMode::Everyone), question("q2", AnswerMode::Everyone)];
    let all_answered = |s: &mut QuizSettings| {
        s.all_answered = AllAnswered::NextSlide;
        s.all_answered_delay_s = 3;
    };

    // Opened while the question runs, it holds the step everyone answering takes.
    let mut show = running(show_setting(two(), all_answered));
    show.run(2_500, Command::ShowLeaderboard { visible: true }).unwrap();
    let mut show = everyone_answered(show);
    assert_eq!(step(&show.game), QuestionStep::Closed);
    assert_eq!(show.game.due_command(60_000), None);
    assert_eq!(show.game.view(5_000).auto_step, None);
    show.run(6_000, Command::ShowLeaderboard { visible: false }).unwrap();
    assert_eq!(show.game.due_command(60_000), None, "held until Next");
    let replayed = Game::replay(show.game.quiz().clone(), &show.journal, RULES_VERSION);
    assert_eq!((replayed.due_command(60_000), replayed.recovery_command()), (None, None), "the hold replays");

    // Opened on the closed question, it holds the step after the answer shown.
    let mut show = everyone_answered(running(show_setting(two(), |s| s.next_after_reveal = true)));
    show.run(4_500, Command::ShowLeaderboard { visible: true }).unwrap();
    show.run(5_000, Command::Next).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Revealed { winner: None });
    assert_eq!(show.game.due_command(60_000), None);

    // A show begun under rules version 8 goes on as it did.
    let mut show = running(show_setting_under(8, two(), all_answered));
    show.run(2_500, Command::ShowLeaderboard { visible: true }).unwrap();
    let show = everyone_answered(show);
    assert_eq!(show.game.due_command(7_000), Some(Command::GoTo { slide: 1 }));
}

#[test]
fn the_view_tells_a_held_step_from_a_step_that_was_never_due() {
    let one = || vec![question("q1", AnswerMode::Everyone)];
    // Counting down, it is due and not held; held by the quizmaster, it is.
    let mut show = everyone_answered(running(show_with(one(), AllAnswered::Reveal, 3)));
    assert!(!show.game.view(4_500).step_held);
    show.run(4_500, Command::PauseClock).unwrap();
    assert!(show.game.view(4_500).step_held);
    // Held at its start, by the quizmaster's pause or the leaderboard.
    assert!(everyone_answered_while(running(show_with(one(), AllAnswered::Reveal, 3)), true).game.view(4_500).step_held);
    let mut show = running(show_with(one(), AllAnswered::Reveal, 3));
    show.run(2_500, Command::ShowLeaderboard { visible: true }).unwrap();
    assert!(everyone_answered(show).game.view(4_500).step_held);
    // A question closed by time up, or a pause in the grace after it, had no step due.
    let mut show = running(show_with(one(), AllAnswered::Reveal, 3));
    let up = 2_000 + 10_000;
    show.run(up + 50, Command::PauseClock).unwrap();
    run_due(&mut show, up + PRESS_GRACE_MS);
    assert_eq!(step(&show.game), QuestionStep::Closed);
    assert!(!show.game.view(up + PRESS_GRACE_MS).step_held);
    // Nor did one the quizmaster ended.
    let mut show = running(show_with(one(), AllAnswered::Reveal, 3));
    show.run(3_000, Command::PauseClock).unwrap();
    show.run(3_500, Command::CloseQuestion).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Closed);
    assert!(!show.game.view(3_500).step_held);
}

#[test]
fn a_show_that_stopped_during_the_wait_holds_the_step_when_it_resumes() {
    let show = everyone_answered(running(show_with(vec![question("q1", AnswerMode::Everyone)], AllAnswered::Reveal, 3)));
    let mut crashed = Game::replay(show.game.quiz().clone(), &show.journal, RULES_VERSION);
    assert_eq!(crashed.due_command(60_000), Some(Command::Next), "overdue by the time the show is back");
    let command = crashed.recovery_command().expect("a pending step needs recovery");
    assert_eq!(command, Command::PauseClock);
    crashed.apply(&Stamped { at_ms: 60_000, command }).unwrap();
    assert_eq!(step(&crashed), QuestionStep::Closed);
    assert_eq!(crashed.due_command(60_000), None, "waits for the quizmaster's Next");
    assert_eq!(crashed.recovery_command(), None);
}

#[test]
fn enabling_players_who_are_on_starts_no_step() {
    let slides = vec![question("q1", AnswerMode::FastestFinger), question("q2", AnswerMode::Everyone)];
    let mut show = running(show_with(slides, AllAnswered::NextSlide, 0));
    for buzzer in 1..=2 {
        show.run(3_000, Command::SetPlayerEnabled { buzzer, enabled: true }).unwrap();
    }
    assert!(matches!(step(&show.game), QuestionStep::Running { .. }), "still open");
    assert_eq!(show.game.due_command(3_000), None);
    assert_eq!(show.game.view(3_000).auto_step, None);
}

/// Runs `command` and tells whether the show took a new step (`Game::step_no`).
fn takes_step(show: &mut Show, at_ms: u64, command: Command) -> bool {
    let before = show.game.step_no();
    show.run(at_ms, command).unwrap();
    show.game.step_no() != before
}

#[test]
fn the_show_counts_its_steps_as_the_quizmaster_sees_them() {
    let mut show = Show::new(vec![question("q1", AnswerMode::FastestFinger), question("q2", AnswerMode::Everyone)]);
    let press = |buzzer, button| Command::Press { buzzer, button };
    let steps = [
        (press(1, Button::Big), false), // registers in the lobby
        (press(2, Button::Big), false),
        (Command::Next, true), // the question
        (Command::Next, true), // its clock
        (Command::PauseClock, false),
        (Command::ResumeClock, false),
        (Command::ShowLeaderboard { visible: true }, false),
        (press(1, Button::Big), true), // buzzed in
        (Command::JudgeWrong, true),   // the clock runs on
        (press(2, Button::Big), true), // another buzzer buzzed in
        (Command::JudgeRight, true),
        (Command::Next, true), // the next question
        (Command::Next, true),
        (press(1, Button::B), false), // one player is still to answer
        (press(2, Button::A), true),  // closed: everyone answered
    ];
    for (n, (command, new_step)) in steps.into_iter().enumerate() {
        assert_eq!(takes_step(&mut show, 1_000 * n as u64, command.clone()), new_step, "{command:?}");
    }
    let replayed = Game::replay(show.game.quiz().clone(), &show.journal, RULES_VERSION);
    assert_eq!(replayed.step_no(), show.game.step_no());
}

#[test]
fn the_stage_follows_the_show_for_the_lights() {
    use quiz_core::{Stage, LAST_SECONDS_MS};
    let mut show = Show::new(vec![question("q1", AnswerMode::FastestFinger), final_slide("end")]);
    show.press(0, 1, Button::Big);
    assert_eq!(show.game.stage(0), Stage::Lobby);
    show.run(0, Command::Next).unwrap();
    assert_eq!(show.game.stage(0), Stage::QuestionReady);
    show.run(1_000, Command::Next).unwrap();
    assert_eq!(show.game.stage(1_000), Stage::Answering);
    // 10 s to answer: the last seconds start 5 s before time up, paused or not.
    assert_eq!(show.game.stage(11_000 - LAST_SECONDS_MS - 1), Stage::Answering);
    assert_eq!(show.game.stage(11_000 - LAST_SECONDS_MS), Stage::LastSeconds);
    show.press(7_000, 1, Button::Big);
    assert_eq!(show.game.stage(7_000), Stage::Buzzed);
    show.run(8_000, Command::JudgeRight).unwrap();
    assert_eq!(show.game.stage(8_000), Stage::Revealed);
    // The leaderboard covers the slide under it.
    show.run(9_000, Command::ShowLeaderboard { visible: true }).unwrap();
    assert_eq!(show.game.stage(9_000), Stage::Leaderboard);
    show.run(9_500, Command::ShowLeaderboard { visible: false }).unwrap();
    show.run(10_000, Command::Next).unwrap();
    let mut stages = vec![show.game.stage(10_000)];
    for _ in 0..FINAL_LAST_STEP {
        show.run(10_000, Command::Next).unwrap();
        stages.push(show.game.stage(10_000));
    }
    // Drum roll, third and second place build up; the winner shows from first place on.
    assert_eq!(stages, [Stage::FinalBuildUp, Stage::FinalBuildUp, Stage::FinalBuildUp, Stage::Winner, Stage::Winner]);
}

#[test]
fn a_closed_question_waits_on_its_own_stage_until_the_answer_shows() {
    use quiz_core::Stage;
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone)]);
    show.press(0, 1, Button::Big);
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    show.press(1_000, 1, Button::B);
    assert_eq!(show.game.stage(1_000), Stage::Closed);
    show.run(2_000, Command::Next).unwrap();
    assert_eq!(show.game.stage(2_000), Stage::Revealed);
}

#[test]
fn going_back_to_a_scored_question_shows_its_answer_and_never_asks_it_again() {
    let slides = vec![question("q1", AnswerMode::Everyone), question("q2", AnswerMode::Everyone)];
    let mut show = everyone_answered(running(Show::new(slides)));
    show.run(5_000, Command::Next).unwrap();
    show.run(6_000, Command::Next).unwrap();
    let scores = (show.score(1), show.score(2));
    assert_eq!(scores, (95, -20));

    // Back, as the remote's back arrow: q1 shows its answer and takes none.
    assert_eq!(show.game.previous(), Some(0));
    let effects = show.run(7_000, Command::GoTo { slide: 0 }).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Revealed { winner: None });
    assert_eq!(effects, [Effect::Lights { lights: vec![(1, Light::Off), (2, Light::Off)] }]);
    assert_eq!(show.game.buzzer_mode(), BuzzerMode::Off);
    assert!(show.game.ignores(&Stamped { at_ms: 8_000, command: Command::Press { buzzer: 2, button: Button::B } }));
    let view = show.game.view(8_000);
    assert_eq!((view.results, view.answer_counts), (None, None), "this show's results of it are gone");
    assert!(!view.controls.restart_question);

    // Forward leaves it, its scores as they were.
    show.run(9_000, Command::Next).unwrap();
    assert_eq!((show.game.slide_index(), step(&show.game)), (1, QuestionStep::Ready));
    assert_eq!((show.score(1), show.score(2)), scores);

    // A question skipped before it closed is asked when the show comes back to it.
    show.run(10_000, Command::GoTo { slide: 0 }).unwrap();
    show.run(11_000, Command::GoTo { slide: 1 }).unwrap();
    show.run(12_000, Command::GoTo { slide: 0 }).unwrap();
    show.run(13_000, Command::Next).unwrap();
    show.run(14_000, Command::GoTo { slide: 1 }).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Ready, "q2 never closed");

    // A show begun under rules version 5 asks it again on Back and Forward, as it did.
    let old = Game::replay(show.game.quiz().clone(), &show.journal[..10], 5);
    assert!(matches!((old.slide_index(), step(&old)), (0, QuestionStep::Running { .. })), "{:?}", old.phase());

    // So does a fastest-finger question won by a buzz judged right, as with the remote's tick.
    let slides = vec![question("q1", AnswerMode::FastestFinger), question("q2", AnswerMode::Everyone)];
    let mut show = running(Show::new(slides));
    show.press(3_000, 1, Button::Big);
    show.run(4_000, Command::JudgeRight).unwrap();
    show.run(5_000, Command::Next).unwrap();
    assert_eq!(show.score(1), 95);
    show.run(6_000, Command::GoTo { slide: 0 }).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Revealed { winner: None });
    assert!(show.game.ignores(&Stamped { at_ms: 7_000, command: Command::Press { buzzer: 2, button: Button::Big } }));
    show.run(8_000, Command::Next).unwrap();
    assert_eq!((show.game.slide_index(), step(&show.game), show.score(1)), (1, QuestionStep::Ready, 95));
}

#[test]
fn back_goes_to_the_slide_before_but_not_out_of_a_question_in_play() {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone), question("q2", AnswerMode::FastestFinger)]);
    assert_eq!(show.game.previous(), None, "the lobby");
    show.press(0, 1, Button::Big);
    show.press(0, 2, Button::Big);
    show.run(1_000, Command::Next).unwrap();
    assert_eq!(show.game.previous(), None, "the first slide");
    show.run(2_000, Command::GoTo { slide: 1 }).unwrap();
    assert_eq!(show.game.view(2_000).previous_slide, Some(0));
    show.run(3_000, Command::Next).unwrap();
    assert_eq!(show.game.previous(), None, "the clock runs");
    show.press(4_000, 1, Button::Big);
    assert_eq!(show.game.previous(), None, "a buzz waits for judgement");
    show.run(5_000, Command::JudgeRight).unwrap();
    assert_eq!(show.game.previous(), Some(0));
    show.run(6_000, Command::Next).unwrap();
    assert_eq!(show.game.phase(), &Phase::Final { step: 0 });
    assert_eq!(show.game.previous(), Some(1), "from the final ranking back to the last slide");
}

/// A show of `slides` whose quiz has the `stepped` settings but for `change`.
fn show_setting(slides: Vec<Slide>, change: impl FnOnce(&mut QuizSettings)) -> Show {
    let mut settings = stepped();
    change(&mut settings);
    show_with_settings(slides, settings)
}

#[test]
fn once_the_answer_is_shown_the_show_goes_on_after_the_wait() {
    let slides = vec![question("q1", AnswerMode::Everyone), question("q2", AnswerMode::FastestFinger)];
    let mut show = everyone_answered(running(show_setting(slides, |s| {
        s.next_after_reveal = true;
        s.next_after_reveal_delay_s = 5;
    })));
    assert_eq!(show.game.due_command(60_000), None, "the closed question waits for Next");
    show.run(6_000, Command::Next).unwrap();
    assert_eq!(show.game.view(7_000).auto_step, Some(AutoStepView { action: AutoStep::NextSlide, in_ms: 4_000, total_ms: 5_000 }));
    assert!(show.game.controls().pause_clock, "the quizmaster can hold it");
    assert_eq!(show.game.due_command(10_999), None);
    run_due(&mut show, 11_000);
    assert_eq!((show.game.slide_index(), step(&show.game)), (1, QuestionStep::Ready));

    // A buzz judged right shows the answer too; from the last slide on to the final ranking.
    show.run(12_000, Command::Next).unwrap();
    show.press(13_000, 2, Button::Big);
    show.run(14_000, Command::JudgeRight).unwrap();
    assert_eq!(show.game.due_command(19_000), Some(Command::GoToFinal));

    // Held, it waits for the quizmaster, also after a crash.
    show.run(15_000, Command::PauseClock).unwrap();
    assert_eq!(show.game.due_command(60_000), None);
    let replayed = Game::replay(show.game.quiz().clone(), &show.journal, RULES_VERSION);
    assert_eq!((replayed.due_command(60_000), replayed.recovery_command()), (None, None));
}

#[test]
fn a_show_that_stopped_while_the_answer_showed_holds_the_next_slide() {
    let slides = vec![question("q1", AnswerMode::Everyone), question("q2", AnswerMode::Everyone)];
    let mut show = everyone_answered(running(show_setting(slides, |s| s.next_after_reveal = true)));
    show.run(5_000, Command::Next).unwrap();
    let crashed = Game::replay(show.game.quiz().clone(), &show.journal, RULES_VERSION);
    assert_eq!(crashed.recovery_command(), Some(Command::PauseClock));
}

#[test]
fn a_clock_left_to_run_out_closes_at_time_up_as_everyone_having_answered() {
    let slides = vec![question("q1", AnswerMode::Everyone)];
    let mut show = everyone_answered(running(show_setting(slides, |s| {
        s.run_clock_out = true;
        s.all_answered = AllAnswered::Reveal;
    })));
    assert!(matches!(step(&show.game), QuestionStep::Running { .. }), "the clock runs on");
    assert_eq!(show.game.due_command(12_000 + PRESS_GRACE_MS - 1), None);
    run_due(&mut show, 12_000 + PRESS_GRACE_MS);
    assert_eq!(step(&show.game), QuestionStep::Closed);
    assert_eq!(show.game.due_command(15_000 + PRESS_GRACE_MS), Some(Command::Next), "then the step everyone answering takes");
    assert_eq!((show.score(1), show.score(2)), (95, -20), "scored by when they answered");

    // Ended by the quizmaster, it waits as ever.
    let mut show = everyone_answered(running(show_setting(vec![question("q1", AnswerMode::Everyone)], |s| {
        s.run_clock_out = true;
        s.all_answered = AllAnswered::Reveal;
    })));
    show.run(5_000, Command::CloseQuestion).unwrap();
    assert_eq!(show.game.due_command(60_000), None);

    // An untimed question has no clock to run out: it closes on the last answer.
    let mut untimed = question("q1", AnswerMode::Everyone);
    if let SlideContent::Question(q) = &mut untimed.content {
        q.time_limit_s = 0;
    }
    let show = everyone_answered(running(show_setting(vec![untimed], |s| s.run_clock_out = true)));
    assert_eq!(step(&show.game), QuestionStep::Closed);
}

/// A question everyone answered whose clock is left to run out, with the
/// step everyone answering takes, running from 2 000 to 12 000, in a show
/// begun under `rules_version`.
fn run_out_and_everyone_answered(rules_version: u32) -> Show {
    everyone_answered(running(show_setting_under(rules_version, vec![question("q1", AnswerMode::Everyone)], |s| {
        s.run_clock_out = true;
        s.all_answered = AllAnswered::Reveal;
    })))
}

#[test]
fn next_and_end_question_in_the_grace_after_time_up_both_take_the_step_everyone_answering_takes() {
    let auto_reveal = Some(AutoStepView { action: AutoStep::Reveal, in_ms: 3_000, total_ms: 3_000 });
    for command in [Command::Next, Command::CloseQuestion] {
        // Ended 100 ms after zero, as time up would end it 150 ms later.
        let mut show = run_out_and_everyone_answered(RULES_VERSION);
        show.run(12_100, command.clone()).unwrap();
        assert_eq!(step(&show.game), QuestionStep::Closed);
        assert_eq!(show.game.view(12_100).auto_step, auto_reveal, "{command:?}");
        assert_eq!(show.game.due_command(15_100), Some(Command::Next), "{command:?}");
        assert_eq!(Game::replay(show.game.quiz().clone(), &show.journal, RULES_VERSION), show.game);
        // Ended before time up, it waits for the quizmaster either way.
        let mut show = run_out_and_everyone_answered(RULES_VERSION);
        show.run(11_900, command.clone()).unwrap();
        assert_eq!((show.game.view(11_900).auto_step, show.game.due_command(600_000)), (None, None), "{command:?}");
    }

    // A show begun before rules version 10 waited for Next after Next in the grace.
    let mut older = run_out_and_everyone_answered(9);
    older.run(12_100, Command::Next).unwrap();
    assert_eq!((older.game.view(12_100).auto_step, older.game.due_command(600_000)), (None, None));
    let mut older = run_out_and_everyone_answered(9);
    older.run(12_100, Command::CloseQuestion).unwrap();
    assert_eq!(older.game.view(12_100).auto_step, auto_reveal);
}

#[test]
fn a_player_can_change_their_answer_while_the_question_runs_if_the_quiz_lets_them() {
    let mut show = running(show_setting(vec![question("q1", AnswerMode::Everyone)], |s| s.change_answer = true));
    show.press(3_000, 1, Button::A);
    show.press(5_000, 1, Button::B);
    let again = Stamped { at_ms: 6_000, command: Command::Press { buzzer: 1, button: Button::B } };
    assert!(show.game.ignores(&again), "the same answer again changes nothing");
    show.press(6_000, 2, Button::A);
    assert_eq!(step(&show.game), QuestionStep::Closed);
    // The last answer counts, with its time: 3 s into a falling scale of 100 to 50 points.
    assert_eq!((show.score(1), show.score(2)), (85, -20));

    // By default the first answer counts.
    let mut show = running(Show::new(vec![question("q1", AnswerMode::Everyone)]));
    show.press(3_000, 1, Button::A);
    let changed = Stamped { at_ms: 5_000, command: Command::Press { buzzer: 1, button: Button::B } };
    assert!(show.game.ignores(&changed));
}

#[test]
fn a_fastest_finger_question_can_take_one_buzz() {
    let mut show = running(show_setting(vec![question("q1", AnswerMode::FastestFinger)], |s| s.one_buzz = true));
    show.press(3_000, 1, Button::Big);
    let effects = show.run(4_000, Command::JudgeWrong).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Closed, "nobody else buzzes in");
    assert!(effects.contains(&Effect::Lights { lights: vec![(1, Light::Wrong)] }), "{effects:?}");
    assert!(show.game.ignores(&Stamped { at_ms: 5_000, command: Command::Press { buzzer: 2, button: Button::Big } }));
    assert_eq!((show.score(1), show.score(2)), (-20, 0));

    // With its clock left to run out, everyone waits for time up.
    let mut show = running(show_setting(vec![question("q1", AnswerMode::FastestFinger)], |s| {
        s.one_buzz = true;
        s.run_clock_out = true;
    }));
    show.press(3_000, 1, Button::Big);
    show.run(4_000, Command::JudgeWrong).unwrap();
    assert!(matches!(step(&show.game), QuestionStep::Running { .. }));
    assert_eq!(show.game.lights(), [(1, Light::Wrong), (2, Light::Locked)]);
    assert!(show.game.ignores(&Stamped { at_ms: 5_000, command: Command::Press { buzzer: 2, button: Button::Big } }));
}

#[test]
fn no_answer_can_cost_the_penalty() {
    let mut show = running(show_setting(vec![question("q1", AnswerMode::Everyone)], |s| s.no_answer_penalty = true));
    show.press(3_000, 1, Button::B);
    show.run(4_000, Command::CloseQuestion).unwrap();
    assert_eq!((show.score(1), show.score(2)), (95, -20));
    assert_eq!(show.game.view(4_000).results, Some(AnswerResults { right: 1, wrong: 0, none: 1 }));

    // By default it costs nothing.
    let mut show = running(Show::new(vec![question("q1", AnswerMode::Everyone)]));
    show.press(3_000, 1, Button::B);
    show.run(4_000, Command::CloseQuestion).unwrap();
    assert_eq!(show.score(2), 0);
}

#[test]
fn the_windows_get_the_quiz_settings_with_the_view() {
    let show = Show::new(vec![question("q1", AnswerMode::Everyone)]);
    assert_eq!(show.game.view(0).settings, stepped());
    let show = show_setting(vec![question("q1", AnswerMode::FastestFinger)], |s| {
        s.hide_answer = true;
        s.hide_buzz_points = true;
    });
    let settings = show.game.view(0).settings;
    assert!(settings.hide_answer && settings.hide_buzz_points);
}

/// Two players, and the first slide's question waiting to start at 1 s.
fn ready(mut show: Show) -> Show {
    show.press(0, 1, Button::Big);
    show.press(0, 2, Button::Big);
    show.run(1_000, Command::Next).unwrap();
    show
}

fn with_jokers(slides: Vec<Slide>, jokers: u8) -> Show {
    show_setting(slides, |s| s.jokers = jokers)
}

#[test]
fn a_joker_doubles_what_one_question_gives_the_player_the_penalty_too() {
    let slides = vec![question("q1", AnswerMode::Everyone), question("q2", AnswerMode::Everyone)];
    let mut show = ready(with_jokers(slides, 1));
    assert!(show.game.controls().set_joker);
    show.run(1_500, Command::SetJoker { buzzer: 1, on: true }).unwrap();
    show.run(1_600, Command::SetJoker { buzzer: 2, on: true }).unwrap();
    let view = show.game.view(1_600);
    assert!(view.players.iter().all(|p| p.joker.on && p.joker.left == 0 && p.joker.can_change), "{:?}", view.players);
    show.run(2_000, Command::Next).unwrap();
    show = everyone_answered(show);
    assert_eq!((show.score(1), show.score(2)), (190, -40), "95 and -20, doubled");
    assert!(!show.game.controls().set_joker, "the question ended");
    assert_eq!(show.run(5_000, Command::SetJoker { buzzer: 1, on: false }), Err(GameError::NotNow));

    // A joker is played once: none is left for the next question.
    show.run(5_000, Command::Next).unwrap();
    show.run(6_000, Command::Next).unwrap();
    assert!(!show.game.plays_joker(1));
    assert_eq!(show.run(6_500, Command::SetJoker { buzzer: 1, on: true }), Err(GameError::NotNow));
    assert_eq!(show.run(6_500, Command::SetJoker { buzzer: 9, on: true }), Err(GameError::UnknownBuzzer(9)));
}

#[test]
fn a_quiz_without_jokers_takes_none() {
    let mut show = ready(Show::new(vec![question("q1", AnswerMode::Everyone)]));
    assert!(!show.game.controls().set_joker);
    assert_eq!(show.run(1_500, Command::SetJoker { buzzer: 1, on: true }), Err(GameError::NotNow));
    assert_eq!(show.game.view(1_500).players[0].joker.left, 0);
}

#[test]
fn a_joker_can_be_taken_back_until_the_question_gives_the_player_something() {
    let slides = vec![question("q1", AnswerMode::FastestFinger), question("q2", AnswerMode::FastestFinger)];
    let mut show = ready(with_jokers(slides, 2));
    show.run(1_500, Command::SetJoker { buzzer: 1, on: true }).unwrap();
    show.run(2_000, Command::Next).unwrap();
    // While the question runs, before it gave the player anything.
    show.run(2_500, Command::SetJoker { buzzer: 1, on: false }).unwrap();
    assert_eq!(show.game.jokers_left(1), 2, "taken back, not spent");
    show.run(2_600, Command::SetJoker { buzzer: 1, on: true }).unwrap();
    show.press(3_000, 1, Button::Big);
    assert!(!show.game.controls().set_joker, "not while a buzz waits for judgement");
    show.run(3_500, Command::JudgeWrong).unwrap();
    assert_eq!(show.score(1), -40, "the penalty, doubled");
    assert!(!show.game.can_set_joker(1, false), "the question took the penalty with the joker on");
    assert!(show.game.can_set_joker(2, true), "the others can still play theirs");

    show.press(4_000, 2, Button::Big);
    show.run(4_500, Command::JudgeRight).unwrap();
    assert_eq!(show.score(2), 92, "a right answer at 1.5 s, without a joker");
    assert_eq!((show.game.jokers_left(1), show.game.jokers_left(2)), (1, 2));
}

#[test]
fn a_joker_on_a_question_left_before_it_ended_is_not_spent_but_one_restarted_keeps_it() {
    let slides = vec![question("q1", AnswerMode::Everyone), question("q2", AnswerMode::Everyone)];
    let mut show = ready(with_jokers(slides, 1));
    show.run(1_500, Command::SetJoker { buzzer: 1, on: true }).unwrap();
    show.run(2_000, Command::GoTo { slide: 1 }).unwrap();
    assert_eq!(show.game.jokers_left(1), 1, "q1 was skipped");
    show.run(3_000, Command::GoTo { slide: 0 }).unwrap();
    assert!(!show.game.plays_joker(1), "called again when the question comes back");

    show.run(3_500, Command::SetJoker { buzzer: 1, on: true }).unwrap();
    show.run(4_000, Command::Next).unwrap();
    show.press(5_000, 1, Button::B);
    show.run(6_000, Command::RestartQuestion).unwrap();
    assert!(show.game.plays_joker(1), "asked again from its start, with the joker");
    assert_eq!((show.score(1), show.game.jokers_left(1)), (0, 0));
    show.run(7_000, Command::Next).unwrap();
    show.press(8_000, 1, Button::B);
    show.press(8_000, 2, Button::B);
    assert_eq!((show.score(1), show.score(2)), (190, 95));
}

#[test]
fn reset_scores_zeroes_scores_and_times_and_leaves_the_show_where_it_is() {
    let slides = vec![question("q1", AnswerMode::Everyone), question("q2", AnswerMode::Everyone)];
    let mut show = ready(with_jokers(slides, 1));
    show.run(1_500, Command::SetJoker { buzzer: 1, on: true }).unwrap();
    show.run(2_000, Command::Next).unwrap();
    assert_eq!(show.run(2_500, Command::ResetScores), Err(GameError::NotNow), "not while the question is in play");
    show = everyone_answered(show);
    show.run(4_500, Command::AdjustScore { buzzer: 2, delta: 5 }).unwrap();
    assert_eq!((show.score(1), show.score(2)), (190, -15));
    let (phase, step_no) = (show.game.phase().clone(), show.game.step_no());

    assert_eq!(show.run(5_000, Command::ResetScores), Ok(vec![]));
    assert_eq!((show.score(1), show.score(2)), (0, 0));
    assert!(show.game.players().all(|p| p.total_answer_ms == 0));
    assert_eq!(show.game.delta(1), None, "nothing of the question is left to take back");
    assert_eq!((show.game.phase(), show.game.step_no()), (&phase, step_no));
    assert_eq!(show.game.jokers_left(1), 0, "the joker stays played");

    // The question that ended stays answered: going to it again shows its answer.
    show.run(6_000, Command::Next).unwrap();
    show.run(7_000, Command::Next).unwrap();
    show.run(8_000, Command::GoTo { slide: 0 }).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Revealed { winner: None });
    assert_eq!((show.score(1), show.score(2)), (0, 0));
}

#[test]
fn starting_over_keeps_the_players_and_team_names_and_asks_every_question_again() {
    let slides = vec![question("q1", AnswerMode::Everyone), question("q2", AnswerMode::Everyone)];
    let mut show = with_jokers(slides, 1);
    show.run(0, Command::SetTeams { names: names(&["Hawks", "Owls"]) }).unwrap();
    show.press(0, 3, Button::Big);
    show = ready(show);
    show.run(1_100, Command::PairTeam { buzzer: 1, name: "Hawks".into() }).unwrap();
    show.run(1_200, Command::SetPlayerEnabled { buzzer: 3, enabled: false }).unwrap();
    show.run(1_500, Command::SetJoker { buzzer: 1, on: true }).unwrap();
    show.run(2_000, Command::Next).unwrap();
    assert_eq!(show.run(2_500, Command::StartOver), Err(GameError::NotNow), "not while the question is in play");
    show = everyone_answered(show);
    show.run(5_000, Command::Next).unwrap();
    show.run(6_000, Command::Next).unwrap();
    assert_eq!((show.game.slide_index(), show.score(1)), (1, 190));
    let players = |game: &Game| game.players().map(|p| (p.buzzer, p.name.clone(), p.enabled)).collect::<Vec<_>>();
    let before = players(&show.game);

    let effects = show.run(7_000, Command::StartOver).unwrap();
    assert!(matches!(effects.as_slice(), [Effect::Lights { .. }]), "{effects:?}");
    assert_eq!((show.game.phase(), show.game.slide_index()), (&Phase::Lobby, 0));
    assert_eq!(players(&show.game), before);
    assert!(show.game.players().all(|p| p.score == 0 && p.total_answer_ms == 0));
    assert_eq!(teams(&show.game), vec![("Hawks".into(), Some(1)), ("Owls".into(), None)]);
    assert_eq!(show.game.jokers_left(1), 1, "the joker comes back");

    // The first question is asked again, and scores again.
    show.run(8_000, Command::Next).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Ready);
    show.run(9_000, Command::Next).unwrap();
    show.press(10_000, 1, Button::B);
    show.press(11_000, 2, Button::A);
    assert_eq!((show.score(1), show.score(2)), (95, -20));
    assert_eq!(Game::replay(show.game.quiz().clone(), &show.journal, RULES_VERSION), show.game);
}

/// A mark in the results: (buzzer, button, right, points, joker).
type MarkRow = (u16, Option<Button>, bool, i32, bool);

/// A player in the results: (buzzer, place, points by round, changes by hand, score).
type StandingRow = (u16, Option<usize>, Vec<i32>, i32, i32);

/// What the results say each question asked gave, by slide.
fn marks(game: &Game) -> Vec<(usize, Vec<MarkRow>)> {
    let results = game.show_results();
    let mark = |&(buzzer, m): &(u16, Mark)| (buzzer, m.answer.map(|a| a.button), m.right, m.points, m.joker);
    results.questions.iter().map(|q| (q.slide, q.marks.iter().map(mark).collect())).collect()
}

/// Each player's place, points by round, changes by hand and score, from the results.
fn standings(game: &Game) -> Vec<StandingRow> {
    let results = game.show_results();
    results.players.into_iter().map(|p| (p.buzzer, p.rank, p.rounds, p.adjusted, p.score)).collect()
}

#[test]
fn the_results_hold_what_each_question_asked_gave_whom_and_each_round_in_total() {
    let mut show = running(Show::new(vec![
        question("q1", AnswerMode::Everyone),
        Slide::new("end", SlideContent::EndOfRound { title: "End".into() }),
        question("q2", AnswerMode::FastestFinger),
        question("q3", AnswerMode::Everyone),
        Slide::new("end2", SlideContent::EndOfRound { title: "End".into() }),
    ]));
    assert!(marks(&show.game).is_empty(), "nothing asked yet");
    show = everyone_answered(show);
    let q1 = |game: &Game| game.show_results().questions[0].marks.clone();
    assert_eq!(
        q1(&show.game),
        [
            (1, Mark { answer: Some(Response { button: Button::B, elapsed_ms: 1_000 }), right: true, points: 95, joker: false }),
            (2, Mark { answer: Some(Response { button: Button::A, elapsed_ms: 2_000 }), right: false, points: -20, joker: false }),
        ]
    );

    show.run(5_000, Command::Next).unwrap(); // revealed
    show.run(6_000, Command::Next).unwrap(); // end of round
    show.run(7_000, Command::Next).unwrap(); // q2 ready
    show.run(8_000, Command::Next).unwrap(); // running
    show.press(9_000, 2, Button::Big);
    show.run(9_500, Command::JudgeWrong).unwrap();
    assert_eq!(marks(&show.game)[1], (2, vec![(2, Some(Button::Big), false, -20, false)]), "in the results as soon as it gives anything");
    show.press(10_000, 1, Button::Big);
    show.run(10_500, Command::JudgeRight).unwrap();
    let buzz = show.game.show_results().questions[1].marks[0].1;
    assert_eq!(buzz.answer, Some(Response { button: Button::Big, elapsed_ms: 1_500 }), "the clock stood while 2 answered");
    show.run(11_000, Command::AdjustScore { buzzer: 2, delta: 5 }).unwrap();
    assert_eq!(standings(&show.game), [(1, Some(1), vec![95, 92], 0, 187), (2, Some(2), vec![-20, -20], 5, -35)]);

    // A question that gave nobody anything is asked all the same; an end of round after the last question opens no round.
    show.run(12_000, Command::Next).unwrap(); // q3 ready
    show.run(13_000, Command::Next).unwrap(); // running
    show.run(14_000, Command::CloseQuestion).unwrap();
    assert_eq!(
        marks(&show.game),
        [
            (0, vec![(1, Some(Button::B), true, 95, false), (2, Some(Button::A), false, -20, false)]),
            (2, vec![(1, Some(Button::Big), true, 92, false), (2, Some(Button::Big), false, -20, false)]),
            (3, vec![]),
        ]
    );
    assert_eq!(show.game.show_results().rounds, 2);
    assert_eq!(Game::replay(show.game.quiz().clone(), &show.journal, RULES_VERSION).show_results(), show.game.show_results());
}

#[test]
fn a_question_asked_again_from_its_start_counts_once_and_a_reset_starts_the_results_afresh() {
    let slides = vec![question("q1", AnswerMode::FastestFinger), question("q2", AnswerMode::Everyone), billboard("end")];
    let mut show = running(with_jokers(slides, 1));
    show.press(3_000, 2, Button::Big);
    show.run(3_500, Command::JudgeWrong).unwrap();
    show.run(4_000, Command::RestartQuestion).unwrap();
    assert!(marks(&show.game).is_empty(), "the restart took the penalty back");
    show.run(4_500, Command::SetJoker { buzzer: 1, on: true }).unwrap();
    show.run(5_000, Command::Next).unwrap();
    show.press(6_000, 1, Button::Big);
    show.run(6_500, Command::JudgeRight).unwrap();
    assert_eq!(marks(&show.game), [(0, vec![(1, Some(Button::Big), true, 190, true)])], "the joker doubled 95");
    assert_eq!(standings(&show.game), [(1, Some(1), vec![190], 0, 190), (2, Some(2), vec![0], 0, 0)]);

    show.run(7_000, Command::AdjustScore { buzzer: 2, delta: 3 }).unwrap();
    show.run(7_500, Command::ResetScores).unwrap();
    assert!(marks(&show.game).is_empty());
    assert_eq!(standings(&show.game), [(1, Some(1), vec![0], 0, 0), (2, Some(1), vec![0], 0, 0)]);
    // The next question counts from zero.
    show.run(8_000, Command::Next).unwrap();
    show.run(9_000, Command::Next).unwrap();
    show.press(10_000, 2, Button::B);
    show.press(10_000, 1, Button::C);
    assert_eq!(marks(&show.game), [(1, vec![(1, Some(Button::C), false, -20, false), (2, Some(Button::B), true, 95, false)])]);
    // A reset once the question closed leaves it out: its reveal does not bring it back.
    show.run(10_500, Command::ResetScores).unwrap();
    show.run(11_000, Command::Next).unwrap();
    show.run(11_500, Command::Next).unwrap();
    assert!(marks(&show.game).is_empty(), "the reveal after the reset gave nobody anything");
    show.run(12_000, Command::AdjustScore { buzzer: 1, delta: 5 }).unwrap();
    show.run(12_500, Command::StartOver).unwrap();
    assert!(marks(&show.game).is_empty() && standings(&show.game).iter().all(|p| p.3 == 0 && p.4 == 0));
}

#[test]
fn a_player_switched_off_while_their_buzz_waits_is_judged_with_their_buzzer_locked_before_rules_version_8() {
    let mut show = Show::under(7, vec![question("q1", AnswerMode::FastestFinger)]);
    for buzzer in 1..=3 {
        show.press(0, buzzer, Button::Big);
    }
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    show.press(1_000, 2, Button::Big);
    show.run(1_500, Command::SetPlayerEnabled { buzzer: 2, enabled: false }).unwrap();
    let effects = show.run(2_000, Command::JudgeWrong).unwrap();
    assert_eq!(Effect::lights(&effects).into_iter().find(|&(buzzer, _)| buzzer == 2), Some((2, Light::Locked)));
    assert!(show.game.lights().contains(&(2, Light::Locked)));

    show.press(3_000, 1, Button::Big);
    show.run(3_500, Command::SetPlayerEnabled { buzzer: 1, enabled: false }).unwrap();
    let effects = show.run(4_000, Command::JudgeRight).unwrap();
    assert_eq!(Effect::lights(&effects), [(1, Light::Locked)]);
    assert_eq!(show.game.lights(), [(1, Light::Locked), (2, Light::Locked), (3, Light::Locked)]);
}

#[test]
fn a_buzzer_that_joins_with_a_press_that_does_not_count_is_lit() {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone)]);
    show.press(0, 1, Button::A);
    show.run(0, Command::Next).unwrap();
    show.run(0, Command::Next).unwrap();
    assert!(matches!(step(&show.game), QuestionStep::Running { .. }));
    // The big button answers nothing in a question of answers A to D.
    assert_eq!(show.press(1_000, 9, Button::Big), [Effect::Lights { lights: vec![(9, Light::Ready)] }]);
    assert!(show.game.lights().contains(&(9, Light::Ready)));
}

#[test]
fn a_question_starts_its_clock_as_it_is_shown() {
    let slides = vec![question("q1", AnswerMode::FastestFinger), question("q2", AnswerMode::Everyone)];
    let mut show = Show { game: Game::new(Quiz::new("Test", slides.clone())), journal: Vec::new() };
    assert!(show.game.starts_as_shown(), "the default");
    show.press(0, 1, Button::Big);
    let effects = show.run(1_000, Command::Next).unwrap();
    assert!(matches!(step(&show.game), QuestionStep::Running { .. }));
    assert_eq!(show.game.buzzer_mode(), BuzzerMode::FastestFinger);
    // Dark first, then ready, in a change of its own: the buzzer was ready in the lobby.
    assert_eq!(Effect::light_frames(&effects), [vec![(1, Light::Off)], vec![(1, Light::Ready)]]);
    assert_eq!(Effect::lights(&effects), [(1, Light::Ready)]);
    assert!(effects.contains(&Effect::Sound { cue: Cue::ClockStart }));
    assert_eq!(show.game.view(1_000).clock.map(|clock| clock.remaining_ms), Some(Some(10_000)), "the whole time is left");
    // The remote's Next, pressed twice by mistake, does not end the question as it starts.
    let controls = show.game.controls();
    assert!(controls.next && !controls.remote_next);

    // A restarted question, also after a crash, waits for Next.
    show.run(2_000, Command::RestartQuestion).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Ready);
    assert!(show.game.controls().remote_next, "the remote starts a question that waits");
    show.run(3_000, Command::Next).unwrap();
    assert!(matches!(step(&show.game), QuestionStep::Running { .. }));
    show.run(4_000, Command::CloseQuestion).unwrap();
    show.run(5_000, Command::Next).unwrap();

    // Next from the answer shows the next question running, and so does a jump.
    show.run(6_000, Command::Next).unwrap();
    assert_eq!(show.game.slide_index(), 1);
    assert!(matches!(step(&show.game), QuestionStep::Running { .. }));
    show.press(7_000, 1, Button::B);
    assert_eq!(step(&show.game), QuestionStep::Closed, "answered at once");
    let mut jumped = Show { game: Game::new(Quiz::new("Test", slides.clone())), journal: Vec::new() };
    jumped.run(0, Command::GoTo { slide: 1 }).unwrap();
    assert!(matches!(step(&jumped.game), QuestionStep::Running { .. }));

    // A show begun under rules version 6 replays with the step of Next it had.
    assert_eq!(Game::replay(Quiz::new("Test", slides.clone()), &show.journal, RULES_VERSION), show.game);
    let older = Game::replay(Quiz::new("Test", slides.clone()), &show.journal[..2], 6);
    assert!(!older.starts_as_shown());
    assert_eq!(step(&older), QuestionStep::Ready);

    // The quiz can keep that step.
    let mut kept = Show { game: Game::new(quiz(slides)), journal: Vec::new() };
    assert!(!kept.game.starts_as_shown());
    kept.run(0, Command::Next).unwrap();
    assert_eq!(step(&kept.game), QuestionStep::Ready);
}

#[test]
fn a_question_read_out_can_start_its_clock_once_the_reading_ends() {
    let slides = vec![question("q1", AnswerMode::Everyone), question("q2", AnswerMode::Everyone)];
    let mut quiz = Quiz::new("Test", slides);
    quiz.settings.read_aloud = ReadAloud::Question;
    let mut runs = Show { game: Game::new(quiz.clone()), journal: Vec::new() };
    assert!(!runs.game.waits_for_reading(), "by default the clock runs while the voice reads");
    runs.run(0, Command::Next).unwrap();
    assert!(matches!(step(&runs.game), QuestionStep::Running { .. }));

    quiz.settings.clock_after_reading = true;
    let mut show = Show { game: Game::new(quiz.clone()), journal: Vec::new() };
    show.press(0, 1, Button::Big);
    let shown = show.run(1_000, Command::Next).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Ready, "it waits for the reading");
    assert_eq!(Effect::lights(&shown), [(1, Light::Off)], "dark while it is read");
    assert!(show.game.controls().reading_done && show.game.controls().next);
    // A reading of another slide changes nothing.
    assert_eq!(show.run(2_000, Command::ReadingDone { slide: 1 }).unwrap(), []);
    assert_eq!(step(&show.game), QuestionStep::Ready);
    let effects = show.run(3_000, Command::ReadingDone { slide: 0 }).unwrap();
    assert!(effects.contains(&Effect::Sound { cue: Cue::ClockStart }));
    assert_eq!(Effect::light_frames(&effects), [vec![(1, Light::Ready)]], "ready in a change of its own");
    assert_eq!(show.game.view(3_000).clock.map(|clock| clock.remaining_ms), Some(Some(10_000)), "the clock starts as the reading ends");
    assert!(!show.game.controls().reading_done);
    // Once it runs, a reading that ends late is ignored.
    assert_eq!(show.run(4_000, Command::ReadingDone { slide: 0 }).unwrap(), []);

    // A restarted question waits for Next, not for the reading.
    show.run(5_000, Command::RestartQuestion).unwrap();
    assert!(!show.game.controls().reading_done);
    show.run(6_000, Command::ReadingDone { slide: 0 }).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Ready);
    // Next starts a question waiting for its reading as well.
    show.run(7_000, Command::Next).unwrap();
    show.run(8_000, Command::CloseQuestion).unwrap();
    show.run(9_000, Command::Next).unwrap();
    show.run(10_000, Command::Next).unwrap();
    assert_eq!((show.game.slide_index(), step(&show.game)), (1, QuestionStep::Ready));
    show.run(11_000, Command::Next).unwrap();
    assert!(matches!(step(&show.game), QuestionStep::Running { .. }));
    assert_eq!(Game::replay(quiz.clone(), &show.journal, RULES_VERSION), show.game);

    // Without reading, or with Next starting every question, nothing waits.
    let mut silent = quiz.clone();
    silent.settings.read_aloud = ReadAloud::Off;
    assert!(!Game::new(silent).waits_for_reading());
    let mut on_next = quiz;
    on_next.settings.start_on_next = true;
    assert!(!Game::new(on_next).waits_for_reading());
}

#[test]
fn the_quizmaster_switches_reading_out_for_the_show_alone() {
    let slides = vec![question("q1", AnswerMode::Everyone), question("q2", AnswerMode::Everyone)];
    let mut quiz = Quiz::new("Test", slides);
    quiz.settings.clock_after_reading = true;
    let mut show = Show { game: Game::new(quiz.clone()), journal: Vec::new() };
    assert_eq!(show.game.read_aloud(), ReadAloud::Off, "as the quiz says");

    // Switched on, a question waits for its reading as the quiz's own setting would have it.
    assert_eq!(show.run(0, Command::SetReadAloud { read_aloud: ReadAloud::QuestionAndAnswers }).unwrap(), []);
    assert_eq!(show.game.view(0).read_aloud, ReadAloud::QuestionAndAnswers);
    assert_eq!(show.game.view(0).settings.read_aloud, ReadAloud::Off, "the quiz's settings stay as they are");
    assert!(show.game.waits_for_reading());
    show.run(1_000, Command::Next).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Ready, "it waits for the reading");
    // Reading less of it still reads it: it waits on.
    assert_eq!(show.run(1_500, Command::SetReadAloud { read_aloud: ReadAloud::Question }).unwrap(), []);
    assert_eq!(step(&show.game), QuestionStep::Ready);
    assert!(show.game.controls().reading_done);

    // Switched off while it waits, nothing will read it: its clock starts at once.
    let effects = show.run(2_000, Command::SetReadAloud { read_aloud: ReadAloud::Off }).unwrap();
    assert!(effects.contains(&Effect::Sound { cue: Cue::ClockStart }));
    assert_eq!(show.game.view(2_000).clock.map(|clock| clock.remaining_ms), Some(Some(10_000)));
    assert!(!show.game.waits_for_reading());

    // The next question starts as shown, as the show reads nothing.
    show.run(3_000, Command::CloseQuestion).unwrap();
    show.run(4_000, Command::Next).unwrap();
    show.run(5_000, Command::Next).unwrap();
    assert_eq!(show.game.slide_index(), 1);
    assert!(matches!(step(&show.game), QuestionStep::Running { .. }));
    // Switching while a question runs changes nothing in its step.
    assert_eq!(show.run(6_000, Command::SetReadAloud { read_aloud: ReadAloud::Question }).unwrap(), []);
    assert!(matches!(step(&show.game), QuestionStep::Running { .. }));
    assert_eq!(Game::replay(quiz.clone(), &show.journal, RULES_VERSION), show.game, "the switch is journaled");

    // A new show of the quiz reads as the quiz says again.
    assert_eq!(Game::new(quiz).read_aloud(), ReadAloud::Off);
}

#[test]
fn the_quizmasters_reading_switch_outlives_a_taken_quiz() {
    let slides = vec![question("q1", AnswerMode::Everyone), question("q2", AnswerMode::Everyone)];
    let quiz = Quiz::new("Test", slides);
    let mut show = Show { game: Game::new(quiz.clone()), journal: Vec::new() };
    show.run(0, Command::SetReadAloud { read_aloud: ReadAloud::QuestionAndAnswers }).unwrap();
    let mut silent = quiz.clone();
    silent.settings.read_aloud = ReadAloud::Off;
    show.run(1_000, Command::TakeQuiz { quiz: Box::new(silent) }).unwrap();
    assert_eq!(show.game.read_aloud(), ReadAloud::QuestionAndAnswers, "the switch stands");
    assert_eq!(show.game.view(1_000).settings.read_aloud, ReadAloud::Off, "the taken quiz's own setting");
    assert_eq!(Game::replay(quiz, &show.journal, RULES_VERSION), show.game);
}

#[test]
fn the_quizmaster_switches_reading_the_right_answer_and_info_slides_for_the_show_alone() {
    let slides = vec![question("q1", AnswerMode::Everyone), question("q2", AnswerMode::Everyone)];
    let mut quiz = Quiz::new("Test", slides);
    quiz.settings.read_info_slides = true;
    let mut show = Show { game: Game::new(quiz.clone()), journal: Vec::new() };
    let reads = |game: &Game| (game.reads(ReadPart::CorrectAnswer), game.reads(ReadPart::InfoSlides));
    assert_eq!(reads(&show.game), (false, true), "as the quiz says");

    assert_eq!(show.run(0, Command::SetReading { part: ReadPart::CorrectAnswer, on: true }).unwrap(), []);
    assert_eq!(show.run(1, Command::SetReading { part: ReadPart::InfoSlides, on: false }).unwrap(), []);
    assert_eq!(reads(&show.game), (true, false));
    let view = show.game.view(1);
    assert_eq!((view.read_correct_answer, view.read_info_slides), (true, false));
    assert_eq!((view.settings.read_correct_answer, view.settings.read_info_slides), (false, true), "the quiz's settings stay as they are");
    assert_eq!(view.read_aloud, ReadAloud::Off, "reading questions is a switch of its own");

    // A quiz taken during the show keeps the switches, and they are journaled.
    let mut edited = quiz.clone();
    edited.settings.read_correct_answer = false;
    edited.settings.read_info_slides = true;
    show.run(2, Command::TakeQuiz { quiz: Box::new(edited) }).unwrap();
    assert_eq!(reads(&show.game), (true, false), "the switches stand");
    assert_eq!(Game::replay(quiz.clone(), &show.journal, RULES_VERSION), show.game);

    // A new show of the quiz reads as the quiz says again.
    assert_eq!(reads(&Game::new(quiz)), (false, true));
}

/// A show whose question waits for its reading, as the quiz says
/// (`read_aloud` Question, `clock_after_reading`), and the quiz it began with.
fn waiting_for_the_reading() -> (Show, Quiz) {
    let slides = vec![question("q1", AnswerMode::Everyone), question("q2", AnswerMode::Everyone)];
    let mut quiz = Quiz::new("Test", slides);
    quiz.settings.read_aloud = ReadAloud::Question;
    quiz.settings.clock_after_reading = true;
    let mut show = Show { game: Game::new(quiz.clone()), journal: Vec::new() };
    show.press(0, 1, Button::Big);
    show.run(1_000, Command::Next).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Ready);
    assert!(show.game.controls().reading_done);
    (show, quiz)
}

/// Takes `taken` while the question waits for its reading, then checks
/// that it waits on, and that both `ReadingDone` and Next start it.
fn a_taken_quiz_leaves_the_wait(change: impl Fn(&mut Quiz)) {
    let (mut show, original) = waiting_for_the_reading();
    let mut taken = original.clone();
    change(&mut taken);
    show.run(2_000, Command::TakeQuiz { quiz: Box::new(taken) }).unwrap();
    assert_eq!(step(&show.game), QuestionStep::Ready, "it waits on");
    assert!(show.game.controls().reading_done);
    assert_eq!(show.game.read_aloud(), ReadAloud::Off);
    assert!(!show.game.waits_for_reading(), "a question shown from now on would not wait");

    let mut by_next = Show { game: show.game.clone(), journal: show.journal.clone() };
    by_next.run(3_000, Command::Next).unwrap();
    assert!(matches!(step(&by_next.game), QuestionStep::Running { .. }), "Next starts it");
    assert_eq!(Game::replay(original.clone(), &by_next.journal, RULES_VERSION), by_next.game);

    let effects = show.run(3_000, Command::ReadingDone { slide: 0 }).unwrap();
    assert!(matches!(step(&show.game), QuestionStep::Running { .. }), "the Director's ReadingDone starts it");
    assert!(effects.contains(&Effect::Sound { cue: Cue::ClockStart }));
    assert_eq!(Game::replay(original, &show.journal, RULES_VERSION), show.game);
}

#[test]
fn a_quiz_taken_without_reading_leaves_a_waiting_question_waiting() {
    a_taken_quiz_leaves_the_wait(|quiz| quiz.settings.read_aloud = ReadAloud::Off);
}

#[test]
fn a_quiz_taken_with_other_reading_settings_leaves_a_waiting_question_waiting() {
    a_taken_quiz_leaves_the_wait(|quiz| {
        quiz.settings.read_aloud = ReadAloud::Off;
        quiz.settings.clock_after_reading = false;
    });
    a_taken_quiz_leaves_the_wait(|quiz| {
        quiz.settings.read_aloud = ReadAloud::Off;
        quiz.settings.start_on_next = true;
    });
}

#[test]
fn a_joker_is_played_between_questions_for_the_next_one() {
    let slides = vec![billboard("announce"), question("q1", AnswerMode::Everyone), billboard("between"), question("q2", AnswerMode::Everyone)];
    let mut quiz = Quiz::new("Test", slides);
    quiz.settings.jokers = 2;
    let mut show = Show { game: Game::new(quiz.clone()), journal: Vec::new() };
    assert!(show.game.starts_as_shown());
    show.press(0, 1, Button::Big);
    show.press(0, 2, Button::Big);
    assert_eq!(show.game.joker_slide(), None, "the first slide is no question");

    // On the slide announcing it, the quizmaster plays a joker for the question that follows.
    show.run(1_000, Command::Next).unwrap();
    assert_eq!(show.game.joker_slide(), Some(1));
    assert!(show.game.controls().set_joker);
    show.run(1_500, Command::SetJoker { buzzer: 1, on: true }).unwrap();
    let player = |show: &Show, buzzer| show.game.view(1_500).players.into_iter().find(|p| p.buzzer == buzzer).unwrap().joker;
    assert_eq!((player(&show, 1).on, player(&show, 1).chosen, player(&show, 1).left), (false, true, 1), "chosen for the next question");
    assert!(player(&show, 1).can_change);

    // The question starts as it is shown, with the joker on.
    show.run(2_000, Command::Next).unwrap();
    assert!(matches!(step(&show.game), QuestionStep::Running { .. }));
    assert!(show.game.plays_joker(1) && !show.game.plays_joker(2));
    show.press(2_000, 1, Button::B);
    show.press(2_000, 2, Button::A);
    assert_eq!((show.score(1), show.score(2)), (200, -20), "100 doubled; no joker for buzzer 2");

    // Revealed, the next slide is no question: no joker until the slide before the next one.
    show.run(3_000, Command::Next).unwrap();
    assert!(!show.game.controls().set_joker);
    show.run(4_000, Command::Next).unwrap();
    assert_eq!(show.game.joker_slide(), Some(3));
    show.run(4_500, Command::SetJoker { buzzer: 2, on: true }).unwrap();
    assert_eq!(show.game.jokers_left(2), 1);
    // The show goes elsewhere: the joker played for slide 4 is not spent.
    show.run(5_000, Command::GoTo { slide: 0 }).unwrap();
    assert_eq!(show.game.jokers_left(2), 2);
    assert_eq!(show.game.jokers_left(1), 1, "the joker of the question that ended stays spent");
    assert_eq!(Game::replay(quiz.clone(), &show.journal, RULES_VERSION), show.game);

    // Under rules version 6 a joker waits for its question.
    let older = Game::replay(quiz, &show.journal[..3], 6);
    assert_eq!(older.joker_slide(), None);
    assert!(!older.controls().set_joker);
}

#[test]
fn a_joker_is_played_on_an_interim_ranking_shown_in_full_for_the_question_after_it() {
    let slides = vec![question("q1", AnswerMode::Everyone), final_slide("interim"), question("q2", AnswerMode::Everyone)];
    let mut quiz = Quiz::new("Test", slides);
    quiz.settings.jokers = 1;
    let mut show = Show { game: Game::new(quiz.clone()), journal: Vec::new() };
    show.press(0, 1, Button::Big);
    show.press(0, 2, Button::Big);
    show.run(1_000, Command::Next).unwrap();
    show.press(1_500, 1, Button::B);
    show.press(1_500, 2, Button::A);
    show.run(2_000, Command::Next).unwrap(); // the answer
    show.run(3_000, Command::Next).unwrap(); // the interim ranking
    // Not during the drum roll and the places, while Next stays on the slide.
    for step in 0..FINAL_LAST_STEP {
        assert_eq!(show.game.phase(), &Phase::Final { step });
        assert_eq!(show.game.joker_slide(), None, "step {step}");
        assert!(!show.game.controls().set_joker);
        show.run(4_000 + u64::from(step), Command::Next).unwrap();
    }
    // Shown in full, the ranking is the slide just before the question.
    assert_eq!(show.game.phase(), &Phase::Final { step: FINAL_LAST_STEP });
    assert_eq!(show.game.joker_slide(), Some(2));
    assert!(show.game.controls().set_joker);
    let before_the_joker = show.journal.len();
    show.run(5_000, Command::SetJoker { buzzer: 1, on: true }).unwrap();
    assert!(show.game.joker_chosen(1) && show.game.jokers_left(1) == 0);

    // The question starts as it is shown, with the joker on.
    show.run(6_000, Command::Next).unwrap();
    assert!(matches!(step(&show.game), QuestionStep::Running { .. }));
    assert!(show.game.plays_joker(1) && !show.game.plays_joker(2));
    assert_eq!(Game::replay(quiz.clone(), &show.journal, RULES_VERSION), show.game);

    // A show begun before rules version 10 took no joker there.
    let older = Game::replay(quiz, &show.journal[..before_the_joker], 9);
    assert_eq!(older.phase(), &Phase::Final { step: FINAL_LAST_STEP });
    assert_eq!(older.joker_slide(), None);
    assert!(!older.controls().set_joker);
}

/// A two-question quiz played to its second question's start, with the
/// first answered right by buzzer 1 (100 points).
fn played_to_the_second_question() -> Show {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone), question("q2", AnswerMode::Everyone)]);
    show.press(0, 1, Button::Big);
    show.run(1_000, Command::Next).unwrap();
    show.run(2_000, Command::Next).unwrap();
    show.press(2_000, 1, Button::B);
    show.run(3_000, Command::Next).unwrap(); // the answer
    show.run(4_000, Command::Next).unwrap(); // q2, ready
    show
}

#[test]
fn a_show_takes_the_quiz_edited_since_it_began_and_keeps_what_it_did() {
    let mut show = played_to_the_second_question();
    let mut edited = show.game.quiz().clone();
    edited.settings.read_aloud = ReadAloud::QuestionAndAnswers;
    if let SlideContent::Question(q) = &mut edited.slides[1].content {
        q.text = "Edited?".into();
        q.points = 300;
    }
    show.run(5_000, Command::TakeQuiz { quiz: Box::new(edited.clone()) }).unwrap();
    assert_eq!(show.game.quiz(), &edited);
    assert_eq!((show.game.slide_index(), show.score(1)), (1, 100), "the show stays where it was, with its scores");
    // The edited question plays as edited.
    show.run(6_000, Command::Next).unwrap();
    show.press(6_000, 1, Button::B);
    assert_eq!(show.score(1), 400);
    // Its journal replays into the same show.
    let replayed = Game::replay(quiz(vec![question("q1", AnswerMode::Everyone), question("q2", AnswerMode::Everyone)]), &show.journal, RULES_VERSION);
    assert_eq!((replayed.quiz(), replayed.players().next().unwrap().score), (&edited, 400));
}

#[test]
fn a_show_refuses_an_edited_quiz_of_other_slides_and_while_a_question_is_in_play() {
    use quiz_core::ShapeChange;
    let mut show = played_to_the_second_question();
    let original = show.game.quiz().clone();
    let mut fewer = original.clone();
    fewer.slides.pop();
    assert_eq!(show.run(5_000, Command::TakeQuiz { quiz: Box::new(fewer) }), Err(GameError::OtherShape(ShapeChange::SlideCount { was: 2, now: 1 })));
    let mut retyped = original.clone();
    retyped.slides[1] = billboard("b");
    assert_eq!(show.run(5_000, Command::TakeQuiz { quiz: Box::new(retyped) }), Err(GameError::OtherShape(ShapeChange::Slide { slide: 1 })));
    let mut answers = original.clone();
    if let SlideContent::Question(q) = &mut answers.slides[0].content {
        q.answers.pop();
    }
    assert_eq!(show.run(5_000, Command::TakeQuiz { quiz: Box::new(answers) }), Err(GameError::OtherShape(ShapeChange::Slide { slide: 0 })));
    let mut mode = original.clone();
    mode.slides[1] = question("q2", AnswerMode::FastestFinger);
    if let SlideContent::Question(q) = &mut mode.slides[1].content {
        q.answers = vec!["A".into(), "B".into(), "C".into(), "D".into()];
    }
    assert_eq!(show.run(5_000, Command::TakeQuiz { quiz: Box::new(mode) }), Err(GameError::OtherShape(ShapeChange::Slide { slide: 1 })));
    // A question in play goes by the quiz it began with.
    show.run(6_000, Command::Next).unwrap();
    assert_eq!(show.run(6_500, Command::TakeQuiz { quiz: Box::new(original.clone()) }), Err(GameError::NotNow));
    assert_eq!(show.game.quiz(), &original);
}

/// Four everyone-answers questions, q1 to q4.
fn four_questions() -> Vec<Slide> {
    ["q1", "q2", "q3", "q4"].into_iter().map(|id| question(id, AnswerMode::Everyone)).collect()
}

/// `show` played to the answer of its second question, both answered
/// right by buzzer 1.
fn played_to_the_second_answer(mut show: Show) -> Show {
    show.press(0, 1, Button::Big);
    for (at, slide) in [(1_000, 0), (4_000, 1)] {
        show.run(at, Command::Next).unwrap(); // the question, ready
        show.run(at + 1_000, Command::Next).unwrap(); // its clock
        show.press(at + 1_000, 1, Button::B);
        show.run(at + 2_000, Command::Next).unwrap(); // its answer
        assert_eq!(show.game.slide_index(), slide);
    }
    show
}

#[test]
fn a_show_refuses_an_edited_quiz_whose_slides_moved_though_every_place_keeps_its_shape() {
    use quiz_core::ShapeChange;
    let mut show = played_to_the_second_answer(Show::new(four_questions()));
    let original = show.game.quiz().clone();
    // A played question deleted and another added at the end: the same count, and each place still a question of four answers.
    let mut replaced = original.clone();
    replaced.slides.remove(0);
    replaced.slides.push(question("q5", AnswerMode::Everyone));
    assert_eq!(original.shape_change(&replaced), Some(ShapeChange::SlideMoved { slide: 0 }));
    assert_eq!(show.run(8_000, Command::TakeQuiz { quiz: Box::new(replaced) }), Err(GameError::OtherShape(ShapeChange::SlideMoved { slide: 0 })));
    // Two questions swapped.
    let mut swapped = original.clone();
    swapped.slides.swap(1, 2);
    assert_eq!(show.run(8_000, Command::TakeQuiz { quiz: Box::new(swapped) }), Err(GameError::OtherShape(ShapeChange::SlideMoved { slide: 1 })));
    assert_eq!(show.game.quiz(), &original, "the show keeps its quiz");
    // The next question is still q3, asked once.
    show.run(9_000, Command::Next).unwrap();
    assert_eq!(show.game.current_slide().map(|slide| slide.id.as_str()), Some("q3"));
}

#[test]
fn a_show_begun_before_rules_version_9_replays_an_edited_quiz_with_moved_slides_as_taken() {
    let mut show = played_to_the_second_answer(Show::under(8, four_questions()));
    let mut replaced = show.game.quiz().clone();
    replaced.slides.remove(0);
    replaced.slides.push(question("q5", AnswerMode::Everyone));
    // Version 8 compared each place's shape alone, so it took the quiz; its journal replays so.
    show.run(8_000, Command::TakeQuiz { quiz: Box::new(replaced.clone()) }).unwrap();
    let replayed = Game::replay(quiz(four_questions()), &show.journal, 8);
    // The answer on screen kept its slide as played (`Game::scored_slide`).
    let ids: Vec<&str> = replayed.quiz().slides.iter().map(|slide| slide.id.as_str()).collect();
    assert_eq!(ids, ["q2", "q2", "q4", "q5"]);
    assert_eq!(replayed, show.game);
    // Under today's rules the same journal leaves the quiz as it began.
    assert_eq!(Game::replay(quiz(four_questions()), &show.journal, RULES_VERSION).quiz(), &quiz(four_questions()));
}

/// `show`'s quiz with `jokers` jokers a team, as an edited quiz to take.
fn with_jokers_now(show: &Show, jokers: u8) -> Box<Quiz> {
    let mut edited = show.game.quiz().clone();
    edited.settings.jokers = jokers;
    Box::new(edited)
}

/// Team 1 answers the question on screen right: Next starts it, B is right.
fn answered_right(show: &mut Show, at: u64) {
    show.run(at, Command::Next).unwrap();
    show.press(at, 1, Button::B);
    show.run(at + 500, Command::Next).unwrap(); // its answer
}

#[test]
fn an_edited_quiz_without_jokers_takes_back_a_joker_played_for_the_next_question() {
    let mut show = with_jokers(vec![question("q1", AnswerMode::Everyone), question("q2", AnswerMode::Everyone)], 1);
    show.press(0, 1, Button::Big);
    show.run(500, Command::SetJoker { buzzer: 1, on: true }).unwrap();
    assert!(show.game.joker_chosen(1), "played from the lobby for q1");
    show.run(600, Command::TakeQuiz { quiz: with_jokers_now(&show, 0) }).unwrap();
    assert!(!show.game.joker_chosen(1));
    let joker = show.game.view(600).players[0].joker;
    assert!(!joker.on && !joker.chosen && joker.left == 0);
    show.run(1_000, Command::Next).unwrap(); // q1, ready
    assert!(!show.game.plays_joker(1));
    answered_right(&mut show, 2_000);
    assert_eq!(show.score(1), 100, "a quiz without jokers doubles nothing");
}

#[test]
fn an_edited_quiz_with_fewer_jokers_takes_back_the_ones_on_questions_not_ended_beyond_the_new_count() {
    let slides = || vec![question("q1", AnswerMode::Everyone), question("q2", AnswerMode::Everyone), question("q3", AnswerMode::Everyone)];
    // Team 1 plays a joker on q1, which ends, then one for q2: two of two.
    let mut show = with_jokers(slides(), 2);
    show.press(0, 1, Button::Big);
    show.run(500, Command::SetJoker { buzzer: 1, on: true }).unwrap();
    show.run(1_000, Command::Next).unwrap(); // q1, ready
    answered_right(&mut show, 2_000);
    assert_eq!(show.score(1), 200);
    show.run(3_000, Command::SetJoker { buzzer: 1, on: true }).unwrap();
    assert!(show.game.joker_chosen(1), "played for q2");
    // One joker a team now: the one on q1 ended and stands, the one for q2 goes.
    show.run(3_100, Command::TakeQuiz { quiz: with_jokers_now(&show, 1) }).unwrap();
    assert!(!show.game.joker_chosen(1));
    assert_eq!(show.game.jokers_left(1), 0);
    assert_eq!(show.score(1), 200, "what q1 gave stands");
    show.run(4_000, Command::Next).unwrap(); // q2, ready
    answered_right(&mut show, 5_000);
    assert_eq!(show.score(1), 300);

    // A team within the new count keeps the joker it played for the next question.
    let mut show = with_jokers(slides(), 2);
    show.press(0, 1, Button::Big);
    show.run(500, Command::SetJoker { buzzer: 1, on: true }).unwrap();
    show.run(600, Command::TakeQuiz { quiz: with_jokers_now(&show, 1) }).unwrap();
    assert!(show.game.joker_chosen(1));
    show.run(1_000, Command::Next).unwrap();
    answered_right(&mut show, 2_000);
    assert_eq!(show.score(1), 200);
}

#[test]
fn a_show_begun_before_rules_version_9_keeps_a_joker_played_for_the_next_question_in_an_edited_quiz_without_jokers() {
    let quiz = Quiz { settings: QuizSettings { jokers: 1, ..stepped() }, ..quiz(vec![question("q1", AnswerMode::Everyone)]) };
    let mut show = Show { game: Game::replay(quiz.clone(), &[], 8), journal: Vec::new() };
    show.press(0, 1, Button::Big);
    show.run(500, Command::SetJoker { buzzer: 1, on: true }).unwrap();
    show.run(600, Command::TakeQuiz { quiz: with_jokers_now(&show, 0) }).unwrap();
    assert!(show.game.joker_chosen(1));
    show.run(1_000, Command::Next).unwrap();
    answered_right(&mut show, 2_000);
    assert_eq!(show.score(1), 200, "as it was played");
    assert_eq!(Game::replay(quiz, &show.journal, 8), show.game);
}

#[test]
fn an_edited_quiz_taken_on_a_scored_question_keeps_that_slide_as_played() {
    let mut show = Show::new(vec![question("q1", AnswerMode::Everyone), question("q2", AnswerMode::Everyone)]);
    show.press(0, 1, Button::Big);
    show.run(1_000, Command::Next).unwrap();
    show.run(2_000, Command::Next).unwrap();
    show.press(2_000, 1, Button::B); // right: B
    show.run(3_000, Command::Next).unwrap(); // the answer shown
    assert_eq!(show.game.lights(), [(1, Light::Correct)]);
    // The room says A was right: the quiz is fixed and taken while B's results are on screen.
    let original = show.game.quiz().clone();
    let mut edited = original.clone();
    for slide in &mut edited.slides {
        if let SlideContent::Question(q) = &mut slide.content {
            q.correct = vec![CorrectAnswer::full(0)];
        }
    }
    assert_eq!(show.game.scored_slide(), Some(0));
    show.run(4_000, Command::TakeQuiz { quiz: Box::new(edited.clone()) }).unwrap();
    assert_eq!(show.game.quiz().slides[0], original.slides[0], "the question on screen stays as scored");
    assert_eq!(show.game.quiz().slides[1], edited.slides[1], "the rest is taken");
    assert_eq!((show.game.lights(), show.score(1)), (vec![(1, Light::Correct)], 100));
    let view = show.game.view(4_000);
    assert_eq!(view.players[0].answer_correct, Some(true));
}
