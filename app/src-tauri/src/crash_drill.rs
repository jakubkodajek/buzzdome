//! Crash drills: random shows (`show_sim`) played through the app's own
//! journal, killed at random moments, sometimes in the middle of writing a
//! line, and resumed as the Director's Resume does (`resume_show`). After
//! every resume the show must be the one the windows last saw, with a
//! question that was in play restarted. The drill also leaves the disk as
//! a crash inside a step would: a command's line written whole before the
//! show took it, a journal that refused a command, an edited quiz taken
//! with the show's meta.json not rewritten yet, and a show stopped while
//! its folder was made. `SOAK_SHOWS` sets how many shows, `SOAK_FIRST` the
//! first seed, `SOAK_SEED` replays one that failed.

use super::*;
use show_sim::{edited_quiz, random_quiz, random_rules_version, Rng, Show, MAX_BUZZERS};
use std::io::Write;

/// What a crash leaves at the end of the journal.
#[derive(Debug, Clone, Copy)]
enum Tail {
    /// The last command was on disk before the app stopped.
    Clean,
    /// The app stopped while writing a command: part of a line, no newline.
    Torn,
    /// The disk kept the newline but not the bytes before it.
    Zeros,
    /// A whole line that is not JSON at all.
    Garbage,
    /// The line of the next command, written whole, as when the app
    /// stopped after the journal took it and before the windows saw it.
    Whole,
}

/// The session folders under `root`, by number.
fn session_folders(root: &Path) -> Vec<(u64, PathBuf)> {
    let mut dirs: Vec<(u64, PathBuf)> = fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter_map(|path| Some((path.file_name()?.to_str()?.parse::<u64>().ok()?, path)))
        .collect();
    dirs.sort();
    dirs
}

/// The latest show's journal: of the folder with the highest number that has its quiz.
fn journal_path(root: &Path) -> PathBuf {
    let dirs = session_folders(root);
    let (_, dir) = dirs.iter().rev().find(|(_, dir)| dir.join("quiz.json").exists()).expect("no session folder");
    dir.join("journal.jsonl")
}

fn leave_tail(root: &Path, tail: Tail, next: &Stamped) {
    let mut file = fs::OpenOptions::new().append(true).open(journal_path(root)).unwrap();
    let line = serde_json::to_string(next).unwrap();
    match tail {
        Tail::Clean => {}
        Tail::Torn => file.write_all(&line.as_bytes()[..line.len() / 2]).unwrap(),
        Tail::Zeros => file.write_all(&[0u8; 12]).and_then(|()| file.write_all(b"\n")).unwrap(),
        Tail::Garbage => file.write_all(b"{\"atMs\": 12, \"comm\n").unwrap(),
        Tail::Whole => file.write_all(line.as_bytes()).and_then(|()| file.write_all(b"\n")).unwrap(),
    }
}

fn meta(quiz: &Quiz, started_ms: u64, rules_version: u32) -> SessionMeta {
    SessionMeta { quiz_title: quiz.title.clone(), source_path: None, started_ms, media_root: None, rules_version }
}

/// The app stops: what the windows were told of the recovery the resumed
/// show takes (nothing is missing, the rules are the show's own), and the
/// show as the core resumes it.
fn crash(app: Inner, sim: &mut Show) -> Vec<AppError> {
    drop(app);
    let told = sim.game.recovery_command().and_then(|command| recovery_warning(&command, sim.game.slide_index())).into_iter().collect();
    sim.crash_and_resume();
    told
}

/// Resumes the latest show under `root` (with the `edited` quiz) and checks
/// it is the core's, with the warnings expected: its `media` folder's, then
/// `told` (the recovery's, then the edit's).
fn resume_as_expected(root: &Path, sim: &Show, edited_root: &Path, edited: Option<Package>, media: Option<&Path>, told: Vec<AppError>, after: &str) -> Inner {
    let resumed = resume_show(root, sim.now, &[edited_root.to_path_buf()], edited).unwrap_or_else(|e| panic!("resume after {after} failed: {e:?}"));
    assert_eq!(resumed.game, sim.game, "after {after} the show resumed differently");
    let media_told = resume_warnings(sim.game.quiz(), media, None, false);
    assert_eq!(resumed.warnings, [media_told, told].concat(), "after {after}");
    Inner { game: Some(resumed.game), session: Some(resumed.session), ..Inner::new() }
}

fn new_show(root: &Path, quiz: &Quiz, started_ms: u64, rules_version: u32) -> Inner {
    let session = Session::create(root, quiz, &meta(quiz, started_ms, rules_version)).unwrap();
    Inner { game: Some(Game::replay(quiz.clone(), &[], rules_version)), session: Some(session), ..Inner::new() }
}

/// Plays one show from `seed` through the journal under `root`, crashing
/// now and then, and checks each resume.
fn drill(seed: u64, root: &Path) {
    let _ = fs::remove_dir_all(root);
    let mut rng = Rng::new(seed);
    let quiz = random_quiz(&mut rng);
    let buzzers = rng.between(1, u64::from(MAX_BUZZERS)) as u16;
    let rules_version = random_rules_version(&mut rng);
    let mut sim = Show::under(quiz.clone(), buzzers, rules_version);
    let mut app = new_show(root, &quiz, sim.now, rules_version);
    // Where a quiz saved since the show began unpacked, once a resume took it (`take_edited`).
    let edited_root = root.with_extension("edited");
    let _ = fs::remove_dir_all(&edited_root);
    let mut media: Option<PathBuf> = None;
    for _ in 0..250 {
        sim.random_wait(&mut rng);
        let command = sim.random_command(&mut rng);
        let taken = apply_journaled(&mut app, command.clone(), sim.now);
        let expected = sim.apply(command);
        assert_eq!(taken.is_ok(), expected.result.is_ok(), "the app and the core disagree on {:?}: {taken:?}", expected.stamped);
        if let Some(due) = sim.game.due_command(sim.now) {
            apply_journaled(&mut app, due.clone(), sim.now).unwrap();
            sim.apply(due);
        }
        assert_eq!(app.game.as_ref(), Some(&sim.game), "the app's show is not the core's");

        if rng.chance(4) {
            // Now and then the journal refuses a command first (a write it
            // could not take back): the show stays as it was, and the line
            // may still be on disk (`NotSaved::Broken`).
            if rng.chance(10) {
                app.session.as_mut().unwrap().break_for_test();
                let command = sim.random_command(&mut rng);
                let stamped = Stamped { at_ms: sim.now, command: command.clone() };
                let takes = !sim.game.ignores(&stamped) && sim.game.clone().apply(&stamped).is_ok();
                let before = app.game.clone();
                let refused = apply_journaled(&mut app, command, sim.now);
                if takes {
                    assert!(refused.as_ref().is_err_and(AppError::is_not_saved), "a broken journal took {stamped:?}: {refused:?}");
                }
                assert_eq!(app.game, before, "a command the journal refused changed the show");
            }
            let tail = *rng.pick(&[Tail::Clean, Tail::Torn, Tail::Zeros, Tail::Garbage, Tail::Whole]);
            if let Tail::Whole = tail {
                let stamped = Stamped { at_ms: sim.now, command: sim.random_command(&mut rng) };
                if !sim.game.ignores(&stamped) && sim.game.clone().apply(&stamped).is_ok() {
                    leave_tail(root, tail, &stamped);
                    assert!(sim.apply(stamped.command).result.is_ok());
                }
            } else {
                leave_tail(root, tail, &Stamped { at_ms: sim.now + 1, command: Command::Next });
            }
            let mut told = crash(app, &mut sim);
            // Now and then the quizmaster resumes with the quiz as saved since the show began.
            let edited = rng.chance(30).then(|| Package { quiz: edited_quiz(sim.game.quiz(), &mut rng), root: edited_root.clone() });
            let mut edit_told = Vec::new();
            // The app may stop after it journaled the edited quiz and before
            // the show's meta.json names its media folder: kept as it was.
            let mut meta_kept: Option<(PathBuf, Vec<u8>, Option<PathBuf>)> = None;
            if let Some(package) = &edited {
                fs::create_dir_all(&package.root).unwrap();
                let kept_out = sim.game.scored_slide().filter(|&slide| package.quiz.slides.get(slide) != sim.game.quiz().slides.get(slide));
                // The app checks the shape by today's rules before it journals the quiz (`take_edited`),
                // also for a show begun under rules that took moved slides.
                let refused = sim.game.quiz().shape_change(&package.quiz);
                let taken = match refused {
                    Some(change) => Err(quiz_core::GameError::OtherShape(change)),
                    None => sim.apply(Command::TakeQuiz { quiz: Box::new(package.quiz.clone()) }).result,
                };
                match taken {
                    Ok(_) => {
                        if rng.chance(30) {
                            let path = journal_path(root).with_file_name("meta.json");
                            meta_kept = Some((path.clone(), fs::read(&path).unwrap(), media.clone()));
                        }
                        media = Some(package.root.clone());
                        edit_told.extend(kept_out.map(|slide| AppError::EditedSlideKept { slide }));
                        // A step the taken quiz switched on is held as the recovery holds one (`hold_after_edits`).
                        if let Some(command) = sim.game.recovery_command() {
                            assert_eq!(command, Command::PauseClock, "only a hold can follow an edited quiz");
                            assert!(sim.apply(command).result.is_ok());
                            if !told.contains(&AppError::AutoStepHeld) {
                                told.push(AppError::AutoStepHeld);
                            }
                        }
                        assert_eq!(sim.game.view(sim.now).auto_step, None, "a step comes by itself right after a resume with the edits");
                    }
                    Err(quiz_core::GameError::OtherShape(change)) => edit_told.push(AppError::EditsNotTaken { change: Some(change) }),
                    Err(e) => panic!("an edited quiz was refused for another reason: {e:?}"),
                }
            }
            app = resume_as_expected(root, &sim, &edited_root, edited, media.as_deref(), [told, edit_told].concat(), &format!("a {tail:?} crash"));
            if let Some((path, bytes, media_before)) = meta_kept {
                fs::write(&path, bytes).unwrap();
                let told = crash(app, &mut sim);
                // The journal has the edited quiz; the media are looked for where the show began.
                media = media_before;
                app = resume_as_expected(root, &sim, &edited_root, None, media.as_deref(), told, "the edited quiz was journaled without its meta");
            }
        } else if rng.chance(1) {
            // The quizmaster ends the show and starts another; only the latest resumes.
            let quiz = random_quiz(&mut rng);
            let rules_version = random_rules_version(&mut rng);
            let started_ms = 1_000 + seed;
            if rng.chance(30) {
                // The app stopped while it made the new show's folder: past
                // its meta.json, past its empty journal too, or past its
                // quiz.json, written last (`Session::create`).
                let number = session_folders(root).last().map_or(started_ms, |(number, _)| number + 1);
                let dir = root.join(number.to_string());
                fs::create_dir_all(&dir).unwrap();
                fs::write(dir.join("meta.json"), serde_json::to_vec(&meta(&quiz, started_ms, rules_version)).unwrap()).unwrap();
                let begun = rng.chance(50);
                if begun || number.is_multiple_of(2) {
                    fs::write(dir.join("journal.jsonl"), b"").unwrap();
                }
                if begun {
                    fs::write(dir.join("quiz.json"), serde_json::to_vec(&quiz).unwrap()).unwrap();
                }
                let after = if begun {
                    // The new show resumes with no commands.
                    sim = Show::under(quiz, buzzers, rules_version);
                    sim.now = started_ms;
                    media = None;
                    "a crash once the new show's quiz was written"
                } else {
                    // The earlier show resumes: the new one did not start.
                    "a crash before the new show's quiz was written"
                };
                let told = crash(app, &mut sim);
                app = resume_as_expected(root, &sim, &edited_root, None, media.as_deref(), told, after);
            } else {
                sim = Show::under(quiz.clone(), buzzers, rules_version);
                sim.now = started_ms;
                media = None;
                app = new_show(root, &quiz, sim.now, rules_version);
            }
        }
    }
    // What is on disk replays into the show the windows last saw.
    let on_disk = Session::resume_latest(root).unwrap().unwrap();
    assert_eq!(Game::replay(on_disk.quiz, &on_disk.journal, on_disk.meta.rules_version), sim.game);
    fs::remove_dir_all(root).unwrap();
    let _ = fs::remove_dir_all(&edited_root);
}

#[test]
fn shows_resume_after_crashes_exactly_as_they_were() {
    let env = |name: &str| std::env::var(name).ok().and_then(|value| value.parse::<u64>().ok());
    let root = std::env::temp_dir().join(format!("crash-drill-{}", std::process::id()));
    let seeds = match env("SOAK_SEED") {
        Some(seed) => seed..seed + 1,
        None => {
            let first = env("SOAK_FIRST").unwrap_or(0);
            first..first + env("SOAK_SHOWS").unwrap_or(40)
        }
    };
    for seed in seeds {
        if let Err(panic) = std::panic::catch_unwind(|| drill(seed, &root)) {
            eprintln!("crash drill failed; replay it with SOAK_SEED={seed}");
            std::panic::resume_unwind(panic);
        }
    }
}
