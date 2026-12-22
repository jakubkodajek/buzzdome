//! The lights thread. It owns the desk and the output: the show thread only
//! queues what happened (`Control`) and never waits for a device. A frame
//! goes out at the output's rate whether or not anything changed, as DMX
//! fixtures and nodes expect; an output that fails is opened again a
//! second later, so unplugging an interface mid-show costs only its light.

use crate::desk::Desk;
use crate::dmx::{self, DmxOutput, OutputError, Universe, FRAME_EVERY};
use crate::look;
use crate::setup::{LightsSetup, LookId, OutputChoice};
use crate::signals::{self, Signal, SignalOut, Target};
use quiz_core::{Cue, Stage};
use serde::Serialize;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use ts_rs::TS;

/// How long a lost output or message target waits before it is opened again.
pub const RETRY_AFTER: Duration = Duration::from_secs(1);

/// What the lights thread is told.
#[derive(Debug, Clone)]
pub enum Control {
    Setup(LightsSetup),
    Stage(Stage),
    Cue(Cue),
    Signal(Signal),
    /// Holds a look whatever the show does, or lets go.
    Hold(Option<LookId>),
    Blackout(bool),
    /// The stage of a show resumed after the app stopped, with the look
    /// its stage showed then (`Desk::resume`).
    Resume { stage: Stage, kept: Option<LookId> },
}

/// What reaches the lights thread: the app's controls, and its letting go
/// of the output (`Lights::release`, `Lights::reopen`).
enum Message {
    Control(Control),
    /// Lets go of the output and says so on the sender.
    Release(Sender<()>),
    Reopen,
}

/// What the quizmaster set by hand that the lights take from their first
/// frame: kept from before a restart, so a blacked-out room gets no lit
/// frame as the app starts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Held {
    pub hold: Option<LookId>,
    pub blackout: bool,
}

/// The output as the Director shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum OutputStatus {
    /// No output chosen, or it was let go of as the app ends
    /// (`Lights::release`).
    Off,
    Connected { name: String },
    /// Opening or sending failed; it is tried again every `RETRY_AFTER`.
    Lost { error: OutputError },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct LightsStatus {
    pub output: OutputStatus,
    /// Why the show's events do not reach where the setup sends them, if so.
    pub messages: Option<OutputError>,
    /// The look showing, if any.
    pub look: Option<LookId>,
    pub hold: Option<LookId>,
    pub blackout: bool,
}

/// Opens the DMX output a setup chooses; none for no output.
pub type OpenOutput = Box<dyn Fn(&OutputChoice) -> Result<Option<Box<dyn DmxOutput>>, OutputError> + Send>;
/// Opens one place a setup sends messages.
pub type OpenSignals = Box<dyn Fn(&Target) -> Result<Box<dyn SignalOut>, OutputError> + Send>;

/// Opens outputs: the real ones in the app, fakes in tests.
pub struct Openers {
    pub output: OpenOutput,
    pub signals: OpenSignals,
}

impl Default for Openers {
    fn default() -> Openers {
        Openers { output: Box::new(dmx::open), signals: Box::new(signals::open) }
    }
}

/// What the thread shares with the app.
struct Shared {
    status: LightsStatus,
    universe: Universe,
}

/// The app's handle on the lights thread.
pub struct Lights {
    controls: Sender<Message>,
    shared: Arc<Mutex<Shared>>,
}

impl Lights {
    /// Starts the lights thread with `setup` and what is `held` by hand.
    /// `clock` gives the time in milliseconds, never going back; `notify`
    /// hears every change of status.
    pub fn start(
        setup: LightsSetup,
        held: Held,
        clock: impl Fn() -> u64 + Send + 'static,
        openers: Openers,
        notify: impl Fn(&LightsStatus) + Send + 'static,
    ) -> Lights {
        let (controls, received) = mpsc::channel();
        let mut desk = Desk::new(setup);
        desk.hold(held.hold);
        desk.blackout(held.blackout);
        let status = LightsStatus { output: OutputStatus::Off, messages: None, look: None, hold: desk.held(), blackout: held.blackout };
        let shared = Arc::new(Mutex::new(Shared { status, universe: Universe::default() }));
        let thread = Thread {
            messages: desk.setup().messages.targets().into_iter().map(MessageOut::new).collect(),
            desk,
            output: None,
            warming_up: 0,
            output_retry: None,
            sent_one: false,
            released: false,
            shared: shared.clone(),
            openers,
            notify: Box::new(notify),
        };
        std::thread::Builder::new()
            .name("lights".into())
            .spawn(move || thread.run(received, clock))
            .expect("spawn lights thread");
        Lights { controls, shared }
    }

    /// Queues `control` for the lights thread. A thread that ended (it
    /// never does while the app runs) takes nothing.
    pub fn send(&self, control: Control) {
        let _ = self.controls.send(Message::Control(control));
    }

    /// Lets go of the output as the app ends (it quits, or installs an
    /// update): its fixtures go dark when the output asks for that
    /// (`DmxOutput::dark_frames_at_release`), and keep their last frame
    /// otherwise. No frame is sent after it, until `reopen`. Waits at most
    /// `wait` for the thread to do it, and says whether it did.
    pub fn release(&self, wait: Duration) -> bool {
        let (done, released) = mpsc::channel();
        if self.controls.send(Message::Release(done)).is_err() {
            return true;
        }
        released.recv_timeout(wait).is_ok()
    }

    /// Opens the output again after `release`, as when the update it was
    /// let go of for did not install.
    pub fn reopen(&self) {
        let _ = self.controls.send(Message::Reopen);
    }

    pub fn status(&self) -> LightsStatus {
        self.shared.lock().unwrap().status.clone()
    }

    /// The last frame sent, or that would have been with no output.
    pub fn universe(&self) -> Universe {
        self.shared.lock().unwrap().universe.clone()
    }
}

/// One place messages go, opened when the first message after its retry
/// time comes.
struct MessageOut {
    target: Target,
    out: Option<Box<dyn SignalOut>>,
    retry: Instant,
    error: Option<OutputError>,
}

impl MessageOut {
    fn new(target: Target) -> MessageOut {
        MessageOut { target, out: None, retry: Instant::now(), error: None }
    }

    fn send(&mut self, signal: &Signal, open: &OpenSignals) {
        let now = Instant::now();
        if self.out.is_none() && now >= self.retry {
            match open(&self.target) {
                Ok(out) => (self.out, self.error) = (Some(out), None),
                Err(error) => (self.retry, self.error) = (now + RETRY_AFTER, Some(error)),
            }
        }
        if let Some(Err(error)) = self.out.as_mut().map(|out| out.send(signal)) {
            (self.out, self.retry, self.error) = (None, now + RETRY_AFTER, Some(error));
        }
    }
}

struct Thread {
    desk: Desk,
    output: Option<Box<dyn DmxOutput>>,
    /// Dark frames still to send the output before a look (`warm_up_frames`).
    warming_up: u32,
    /// When to open the output again; none while it is open or none is chosen.
    output_retry: Option<Instant>,
    /// The open output has sent a frame, so it shows as connected.
    sent_one: bool,
    /// The output was let go of as the app ends (`Lights::release`): it is
    /// not opened again until `Lights::reopen`.
    released: bool,
    messages: Vec<MessageOut>,
    shared: Arc<Mutex<Shared>>,
    openers: Openers,
    notify: Box<dyn Fn(&LightsStatus) + Send>,
}

impl Thread {
    fn run(mut self, controls: Receiver<Message>, clock: impl Fn() -> u64) {
        self.output_retry = Some(Instant::now());
        let mut next_frame = Instant::now();
        loop {
            match controls.recv_timeout(next_frame.saturating_duration_since(Instant::now())) {
                Ok(Message::Control(control)) => self.take(control, clock()),
                Ok(Message::Release(done)) => {
                    self.let_go();
                    self.released = true;
                    self.output_retry = None;
                    // No frame goes out until `reopen`, whose output shows
                    // as connected again once one did.
                    self.update(|s| s.output = OutputStatus::Off);
                    let _ = done.send(());
                }
                Ok(Message::Reopen) => {
                    if self.released {
                        self.released = false;
                        self.output_retry = Some(Instant::now());
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    self.let_go();
                    break;
                }
            }
            let now = Instant::now();
            if now < next_frame {
                continue;
            }
            self.frame(now, clock());
            let every = self.output.as_ref().map_or(FRAME_EVERY, |output| output.frame_every());
            // A thread that fell behind starts counting again, rather than sending a burst.
            next_frame = (next_frame + every).max(now);
        }
    }

    fn take(&mut self, control: Control, now: u64) {
        match control {
            Control::Setup(setup) => {
                if setup.output != self.desk.setup().output {
                    // Dropping an output lets go of its interface.
                    self.let_go();
                    self.output_retry = Some(Instant::now());
                }
                if setup.messages != self.desk.setup().messages {
                    // A target that stays keeps its connection.
                    let mut before = std::mem::take(&mut self.messages);
                    self.messages = setup
                        .messages
                        .targets()
                        .into_iter()
                        .map(|target| match before.iter().position(|m| m.target == target) {
                            Some(i) => before.swap_remove(i),
                            None => MessageOut::new(target),
                        })
                        .collect();
                    let error = self.messages.iter().find_map(|m| m.error.clone());
                    self.update(|status| status.messages = error);
                }
                self.desk.set_setup(setup);
            }
            Control::Stage(stage) => self.desk.set_stage(stage),
            Control::Cue(cue) => self.desk.cue(cue, now),
            Control::Signal(signal) => self.signal(&signal),
            Control::Hold(look) => self.desk.hold(look),
            Control::Blackout(on) => self.desk.blackout(on),
            Control::Resume { stage, kept } => self.desk.resume(stage, kept),
        }
    }

    fn signal(&mut self, signal: &Signal) {
        for message in &mut self.messages {
            message.send(signal, &self.openers.signals);
        }
        let error = self.messages.iter().find_map(|m| m.error.clone());
        self.update(|status| status.messages = error);
    }

    fn frame(&mut self, at: Instant, now: u64) {
        if self.output.is_none() && !self.released && self.output_retry.is_some_and(|retry| at >= retry) {
            match (self.openers.output)(&self.desk.setup().output) {
                Ok(output) => {
                    // An output is connected once a frame went out
                    // (`sent_one`): a network output opens without a network.
                    if output.is_none() {
                        self.update(|s| s.output = OutputStatus::Off);
                    }
                    self.warming_up = output.as_ref().map_or(0, |o| o.warm_up_frames());
                    self.output = output;
                    self.output_retry = None;
                    self.sent_one = false;
                }
                Err(error) => {
                    self.output_retry = Some(at + RETRY_AFTER);
                    self.update(|s| s.output = OutputStatus::Lost { error });
                }
            }
        }
        // The status and the universe first, so that a frame sent is one the
        // Director can already read. The first frame of an output just
        // opened tells its look with whether it went out, in one change.
        let universe = self.desk.frame(now);
        let (look, hold, blackout) = (self.desk.look(), self.desk.held(), self.desk.is_blacked_out());
        let shown = move |s: &mut LightsStatus| {
            s.look = look;
            s.hold = hold;
            s.blackout = blackout;
        };
        let first = self.output.is_some() && !self.sent_one;
        if !first {
            self.update(shown);
        }
        self.shared.lock().unwrap().universe = universe.clone();
        let sent = if self.warming_up > 0 {
            self.warming_up -= 1;
            look::dark(self.desk.setup())
        } else {
            universe
        };
        match self.output.as_mut().map(|output| output.send(&sent)) {
            Some(Err(error)) => {
                self.output = None;
                self.output_retry = Some(at + RETRY_AFTER);
                self.update(|s| {
                    shown(s);
                    s.output = OutputStatus::Lost { error };
                });
            }
            Some(Ok(())) if first => {
                self.sent_one = true;
                let name = self.output.as_ref().map(|output| output.name()).unwrap_or_default();
                self.update(|s| {
                    shown(s);
                    s.output = OutputStatus::Connected { name };
                });
            }
            _ => {}
        }
    }

    /// Lets go of the output, leaving its fixtures dark when it asks for that
    /// (`dark_frames_at_release`), by the setup it lit.
    fn let_go(&mut self) {
        if let Some(mut output) = self.output.take() {
            let dark = look::dark(self.desk.setup());
            for _ in 0..output.dark_frames_at_release() {
                if output.send(&dark).is_err() {
                    break;
                }
            }
        }
    }

    /// Changes the status, and tells the app when it changed.
    fn update(&self, change: impl FnOnce(&mut LightsStatus)) {
        let changed = {
            let mut shared = self.shared.lock().unwrap();
            let before = shared.status.clone();
            change(&mut shared.status);
            (shared.status != before).then(|| shared.status.clone())
        };
        if let Some(status) = changed {
            (self.notify)(&status);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::{Channel, Fixture, MessageSetup, MidiTarget, OscTarget};
    use std::sync::mpsc::SyncSender;

    /// An output whose frames a test reads, which fails while told to.
    struct Fake {
        frames: SyncSender<u8>,
        fail: Arc<Mutex<bool>>,
    }

    impl DmxOutput for Fake {
        fn name(&self) -> String {
            "fake".into()
        }

        fn frame_every(&self) -> Duration {
            Duration::from_millis(5)
        }

        fn send(&mut self, universe: &Universe) -> Result<(), OutputError> {
            if *self.fail.lock().unwrap() {
                return Err(OutputError::SendFailed { detail: "unplugged".into() });
            }
            let _ = self.frames.try_send(universe.get(1));
            Ok(())
        }
    }

    struct Sent(Arc<Mutex<Vec<Signal>>>);

    impl SignalOut for Sent {
        fn send(&mut self, signal: &Signal) -> Result<(), OutputError> {
            self.0.lock().unwrap().push(*signal);
            Ok(())
        }
    }

    fn setup() -> LightsSetup {
        LightsSetup {
            output: OutputChoice::ArtNet { host: "fake".into(), universe: 0 },
            fixtures: vec![Fixture { id: 1, name: "Dimmer".into(), address: 1, channels: vec![Channel::Dimmer], labels: Vec::new() }],
            messages: MessageSetup { osc: Some(OscTarget { host: "127.0.0.1".into(), port: 9 }), midi: None },
            ..LightsSetup::default()
        }
    }

    /// Waits for a frame whose channel 1 is `value`.
    fn wait_for(frames: &Receiver<u8>, value: u8) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if frames.recv_timeout(Duration::from_millis(100)) == Ok(value) {
                return;
            }
        }
        panic!("no frame with {value}");
    }

    fn wait_until(done: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !done() {
            assert!(Instant::now() < deadline, "timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// An output that wants dark frames when opened and let go, and keeps
    /// channel 1 of every frame.
    struct Warming(Arc<Mutex<Vec<u8>>>);

    impl DmxOutput for Warming {
        fn name(&self) -> String {
            "warming".into()
        }

        fn frame_every(&self) -> Duration {
            Duration::from_millis(5)
        }

        fn warm_up_frames(&self) -> u32 {
            2
        }

        fn dark_frames_at_release(&self) -> u32 {
            2
        }

        fn send(&mut self, universe: &Universe) -> Result<(), OutputError> {
            self.0.lock().unwrap().push(universe.get(1));
            Ok(())
        }
    }

    #[test]
    fn an_output_warms_up_and_is_let_go_with_the_setups_dark_not_zeros() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let openers = Openers {
            output: Box::new({
                let sent = sent.clone();
                move |choice: &OutputChoice| Ok((*choice != OutputChoice::None).then(|| Box::new(Warming(sent.clone())) as Box<dyn DmxOutput>))
            }),
            signals: Box::new(|_| Err(OutputError::SendFailed { detail: "none".into() })),
        };
        // A dimmer that is dark at 255.
        let mut inverted = setup();
        inverted.messages = MessageSetup::default();
        inverted.fixtures[0].channels = vec![Channel::DimmerRange { dark: 255, bright: 0 }];
        for look in &mut inverted.looks {
            look.fade_ms = 0;
        }
        let lights = Lights::start(inverted.clone(), Held::default(), || 0, openers, |_: &LightsStatus| {});
        lights.send(Control::Stage(Stage::QuestionReady));
        // 70 % of the way from 255 to 0.
        wait_until(|| sent.lock().unwrap().contains(&77));
        assert_eq!(sent.lock().unwrap()[..2], [255, 255]);
        lights.send(Control::Setup(LightsSetup { output: OutputChoice::None, ..inverted }));
        wait_until(|| matches!(lights.status().output, OutputStatus::Off));
        let sent = sent.lock().unwrap().clone();
        assert_eq!(sent[sent.len() - 3..], [77, 255, 255]);
    }

    /// Openers of `Warming` outputs keeping their frames in `sent`, and no messages.
    fn warming_openers(sent: &Arc<Mutex<Vec<u8>>>) -> Openers {
        Openers {
            output: Box::new({
                let sent = sent.clone();
                move |choice: &OutputChoice| Ok((*choice != OutputChoice::None).then(|| Box::new(Warming(sent.clone())) as Box<dyn DmxOutput>))
            }),
            signals: Box::new(|_| Err(OutputError::SendFailed { detail: "none".into() })),
        }
    }

    #[test]
    fn a_release_lets_go_of_the_output_with_the_dark_frames_it_asks_for_and_sends_no_more() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        // A dimmer that is dark at 255.
        let mut inverted = setup();
        inverted.messages = MessageSetup::default();
        inverted.fixtures[0].channels = vec![Channel::DimmerRange { dark: 255, bright: 0 }];
        for look in &mut inverted.looks {
            look.fade_ms = 0;
        }
        let lights = Lights::start(inverted, Held::default(), || 0, warming_openers(&sent), |_: &LightsStatus| {});
        lights.send(Control::Stage(Stage::QuestionReady));
        wait_until(|| sent.lock().unwrap().contains(&77));
        // The app quits, or an update is installed.
        assert!(lights.release(Duration::from_secs(2)), "released in time");
        let released = sent.lock().unwrap().clone();
        assert_eq!(released[released.len() - 3..], [77, 255, 255]);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(*sent.lock().unwrap(), released, "no frame after the release");
        // An update that failed to install: the lights come back, warming up first.
        lights.reopen();
        wait_until(|| sent.lock().unwrap()[released.len()..].contains(&77));
        assert_eq!(sent.lock().unwrap()[released.len()..released.len() + 2], [255, 255]);
    }

    #[test]
    fn a_released_output_shows_as_off_until_it_is_reopened_and_sends_a_frame() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let lights = Lights::start(setup(), Held::default(), || 0, warming_openers(&sent), |_: &LightsStatus| {});
        wait_until(|| matches!(lights.status().output, OutputStatus::Connected { .. }));
        assert!(lights.release(Duration::from_secs(2)), "released in time");
        assert_eq!(lights.status().output, OutputStatus::Off, "no frame goes out, so it is not connected");
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(lights.status().output, OutputStatus::Off);
        // An update that failed to install: the output opens again.
        lights.reopen();
        wait_until(|| matches!(lights.status().output, OutputStatus::Connected { .. }));
    }

    #[test]
    fn a_release_of_lights_without_an_output_answers_at_once() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let lights = Lights::start(LightsSetup::default(), Held::default(), || 0, warming_openers(&sent), |_: &LightsStatus| {});
        assert!(lights.release(Duration::from_secs(2)));
        assert!(sent.lock().unwrap().is_empty());
    }

    /// An output that opens but whose every frame fails, as a network
    /// output with no network.
    struct Unsent;

    impl DmxOutput for Unsent {
        fn name(&self) -> String {
            "unsent".into()
        }

        fn frame_every(&self) -> Duration {
            Duration::from_millis(5)
        }

        fn send(&mut self, _universe: &Universe) -> Result<(), OutputError> {
            Err(OutputError::SendFailed { detail: "network is unreachable".into() })
        }
    }

    #[test]
    fn an_output_that_never_sent_a_frame_is_not_reported_connected() {
        let opened = Arc::new(Mutex::new(0));
        let openers = Openers {
            output: Box::new({
                let opened = opened.clone();
                move |_| {
                    *opened.lock().unwrap() += 1;
                    Ok(Some(Box::new(Unsent) as Box<dyn DmxOutput>))
                }
            }),
            signals: Box::new(|_| Err(OutputError::NotFound)),
        };
        let statuses = Arc::new(Mutex::new(Vec::new()));
        let mut setup = setup();
        setup.messages = MessageSetup::default();
        let lights = Lights::start(setup, Held::default(), || 0, openers, {
            let statuses = statuses.clone();
            move |status: &LightsStatus| statuses.lock().unwrap().push(status.output.clone())
        });
        // Opened, failed, and opened again a second later.
        wait_until(|| *opened.lock().unwrap() >= 2);
        std::thread::sleep(Duration::from_millis(50));
        assert!(matches!(lights.status().output, OutputStatus::Lost { .. }));
        let statuses = statuses.lock().unwrap();
        assert!(statuses.iter().all(|s| matches!(s, OutputStatus::Lost { .. })), "{statuses:?}");
        assert!(!statuses.is_empty());
    }

    #[test]
    fn frames_follow_the_stage_and_a_lost_output_is_opened_again() {
        let (frames_in, frames) = mpsc::sync_channel(1000);
        let fail = Arc::new(Mutex::new(false));
        let opened = Arc::new(Mutex::new(0));
        let sent = Arc::new(Mutex::new(Vec::new()));
        let openers = Openers {
            output: Box::new({
                let (fail, opened) = (fail.clone(), opened.clone());
                move |_| {
                    *opened.lock().unwrap() += 1;
                    Ok(Some(Box::new(Fake { frames: frames_in.clone(), fail: fail.clone() }) as Box<dyn DmxOutput>))
                }
            }),
            signals: Box::new({
                let sent = sent.clone();
                move |_| Ok(Box::new(Sent(sent.clone())) as Box<dyn SignalOut>)
            }),
        };
        let statuses = Arc::new(Mutex::new(Vec::new()));
        let lights = Lights::start(setup(), Held::default(), || 0, openers, {
            let statuses = statuses.clone();
            move |status: &LightsStatus| statuses.lock().unwrap().push(status.output.clone())
        });
        let mut no_fades = setup();
        for look in &mut no_fades.looks {
            look.fade_ms = 0;
        }
        lights.send(Control::Setup(no_fades));
        // The default setup lights a question at 70 %.
        lights.send(Control::Stage(Stage::QuestionReady));
        wait_for(&frames, 179);
        lights.send(Control::Blackout(true));
        wait_for(&frames, 0);
        assert!(lights.status().blackout);
        lights.send(Control::Signal(Signal::Slide { number: 2 }));

        *fail.lock().unwrap() = true;
        wait_until(|| matches!(lights.status().output, OutputStatus::Lost { .. }));
        *fail.lock().unwrap() = false;
        lights.send(Control::Blackout(false));
        wait_for(&frames, 179);
        assert_eq!(*opened.lock().unwrap(), 2);
        assert_eq!(lights.universe().get(1), 179);
        assert_eq!(*sent.lock().unwrap(), [Signal::Slide { number: 2 }]);
        // A connected output is told just after its first frame went out.
        wait_until(|| matches!(statuses.lock().unwrap().last(), Some(OutputStatus::Connected { .. })));
        let mut statuses = statuses.lock().unwrap().clone();
        statuses.dedup();
        assert!(matches!(statuses[..], [OutputStatus::Connected { .. }, OutputStatus::Lost { .. }, OutputStatus::Connected { .. }]));
    }

    #[test]
    fn a_blackout_kept_from_before_a_restart_darkens_the_first_frame() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let openers = Openers {
            output: Box::new({
                let sent = sent.clone();
                move |_| Ok(Some(Box::new(Warming(sent.clone())) as Box<dyn DmxOutput>))
            }),
            signals: Box::new(|_| Err(OutputError::NotFound)),
        };
        let mut setup = setup();
        setup.messages = MessageSetup::default();
        // The no-show look comes in at once.
        for look in &mut setup.looks {
            look.fade_ms = 0;
        }
        let lights = Lights::start(setup, Held { hold: None, blackout: true }, || 0, openers, |_: &LightsStatus| {});
        wait_until(|| sent.lock().unwrap().len() >= 6);
        assert!(lights.status().blackout);
        let sent = sent.lock().unwrap().clone();
        assert!(sent.iter().all(|&v| v == 0), "a lit frame before the kept blackout: {sent:?}");
    }

    #[test]
    fn a_message_target_that_fails_leaves_the_other_working() {
        let opened = Arc::new(Mutex::new(Vec::new()));
        let sent = Arc::new(Mutex::new(Vec::new()));
        let openers = Openers {
            output: Box::new(|_| Ok(None)),
            signals: Box::new({
                let (opened, sent) = (opened.clone(), sent.clone());
                move |target| {
                    opened.lock().unwrap().push(target.clone());
                    match target {
                        Target::Osc(_) => Err(OutputError::SendFailed { detail: "no network".into() }),
                        Target::Midi(_) => Ok(Box::new(Sent(sent.clone())) as Box<dyn SignalOut>),
                    }
                }
            }),
        };
        let messages = MessageSetup {
            osc: Some(OscTarget { host: "127.0.0.1".into(), port: 9 }),
            midi: Some(MidiTarget { port: "Loop".into(), channel: 1 }),
        };
        let lights = Lights::start(LightsSetup { messages, ..LightsSetup::default() }, Held::default(), || 0, openers, |_: &LightsStatus| {});
        lights.send(Control::Signal(Signal::ShowStarted));
        lights.send(Control::Signal(Signal::Slide { number: 1 }));
        wait_until(|| sent.lock().unwrap().len() == 2);
        assert!(matches!(lights.status().messages, Some(OutputError::SendFailed { .. })));
        // MIDI was opened once, and OSC is not tried again before its retry time.
        let opened = opened.lock().unwrap();
        assert_eq!(opened.iter().filter(|t| matches!(t, Target::Midi(_))).count(), 1);
        assert_eq!(opened.iter().filter(|t| matches!(t, Target::Osc(_))).count(), 1);
    }
}
