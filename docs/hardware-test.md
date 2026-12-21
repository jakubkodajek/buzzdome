# Hardware test: buzzer receiver

A checklist for the first test with the real receiver and buzzers. It checks
specification section 4 and what the Enjoy 303S driver could not check
without the hardware (specification section 11), then smoke-tests the
installed build. Do it on the event laptop (Windows) first, then on a Mac.
Takes about two hours with four buzzers, most of it on section 6.

## What to have

- The receiver, the USB-HID cable, at least four buzzers, charged. Each
  needs its own ID: step 3 of section 3 shows the numbers. The app cannot
  set a 303S buzzer's ID yet (it goes through the receiver, with the
  vendor's software); note any two that share one.
- The app installed from the latest CI run (GitHub > Actions > Build > the run
  > Artifacts: `buzzdome-windows`, `buzzdome-macos` or `buzzdome-linux`),
  or built on the computer with `npm run tauri build` in `app/`.
- On Windows, a build from before the rename to Buzzdome uninstalled first:
  Settings > Apps > **Quiz Show** > Uninstall, with "Delete the application
  data" left unticked, as Buzzdome keeps its quizzes, teams and settings in
  that same folder. The installer tells programs apart by name, so Buzzdome
  installs beside Quiz Show rather than over it, and both would write the
  same show journal. Buzzdome itself runs once (starting it again brings the
  running Director forward), but an old Quiz Show does not step aside.
- The vendor's quiz software closed: it can open the cable at the same time
  as the app, and both would set up the receiver and drive the lights.
- A phone that films in slow motion helps with step 6 of section 6.

## 1. Identify

1. Jakub's set is the Enjoy 303S (Galaxy RGB). For any other set, read the
   label under a buzzer base: 215 (dome) or 303S (RGB). The app drives only
   the 303S; with a 215 set, the keyboard and on-screen buzzers work, and
   sections 4 and 9 still apply.
2. Plug the cable into the computer and the receiver. The receiver's power
   light should be on.

## 2. Find the receiver

1. Open the app, Director > **Receiver** tab. With no receiver chosen
   before, the app takes the Enjoy 303S's cable (`10c4:1819`) by itself,
   with no click: "the receiver was found by itself" under the status.
   Unplug the cable: "looking for a receiver" within two seconds; plug it
   back: connected again, also with a show running. Note it if any of
   that needs a click.
2. Press the big button on each buzzer. Expected: each shows under
   "Buzzers" with its number, the button and the time, as soon as the
   receiver hears it.
3. With another receiver, or the 303S not found by itself, click
   **Refresh**. Unplug the cable, Refresh, plug it back, Refresh. The row
   that comes and goes is the receiver. Note its VID:PID, usage and
   interface. If several rows share that VID:PID, start with the one whose
   usage page is not `0001` (keyboard or mouse), and click **Use**. The
   app then keeps to that receiver, also after a restart, until **Find
   the receiver by itself** is clicked.
4. Expected, either way: status "Connected ..." (green), with the
   protocol:
   - **Enjoy 303S** for VID:PID `10c4:1819` once the receiver answered its
     set-up: go on with section 3 (learn mode is not offered, section 5
     does not apply). Note how long it took to show.
   - **"The cable ... is connected, but the Enjoy 303S receiver is not
     ready yet"** (blue, as while the app looks for a receiver, not
     green): the app opened the cable at 750000 baud and asked the
     receiver to connect, but no answer came (or none to the open that
     follows). It asks again every half second: connect with the cable's
     settings before it, or open once connect was answered, and after four
     unanswered opens connect again. Check its power adapter and the RJ45
     plug; if it answers then, the status changes by itself. If not, unplug
     the receiver's power for a moment, then unplug and plug the cable
     again. If it stays, note whether anything shows under "Raw data",
     export the log (section 4, step 5) and send it: that is what the
     set-up gets fixed from. Only the keyboard and on-screen buzzers work
     until then.
   - **raw reports only** for any other receiver: skip section 3.
   - Linux: if it says the device cannot be opened, copy the udev rule from
     the tab, install it as shown, unplug and replug.
   - macOS: if asked about Input Monitoring, allow the app, then restart it.
   - Windows: if it cannot open, make sure no other quiz program is running.

## 3. Enjoy 303S

Only when the status names the Enjoy 303S. The app sets the receiver up by
itself, as described in `docs/design.md` (2.4); these steps check what
could not be checked without the hardware. The first test, on Windows 11
with buzzers 1 and 2 on 2026-10-25, answered most of them: each step says
what it found, so a later test (on the Mac, or with more buzzers) checks
that it still holds. Keep the Receiver tab open:
"Presses" shows what the app read, with each buzzer's timer ("timer 1234"),
"Raw data" the bytes behind it. Each step says what to note when it does
not go as expected; whatever happens, go on and export the log at the end
(section 4, step 5).

1. **Connect on both computers.** The status above, on the Windows laptop
   and on the Mac. The cable runs at 750000 baud, which nobody has tried
   through macOS yet: note it if the Mac does not connect when Windows does.
   On Windows the whole set-up was answered in about 50 ms and "Enjoy
   303S" showed at once. On the Mac, note how long it takes to show, and
   in the exported log how long the answer to open (`12 01`, after
   `27 A5 02`) came after the open order: over half a second, the app asks
   again, so note any blink of the buzzers or flicker of the status just
   after.
2. **Plug order.** Unplug the receiver's power adapter, leave the USB cable
   in, and click **Use** (or start the app). Expected: "the receiver is
   not ready yet", in blue. Plug the adapter in. Expected: "Enjoy 303S"
   within a few seconds, by itself. Note anything under "Raw data" at the
   moment the receiver powers up.
3. **Buttons.** With no show running, the buzzers take presses. Press A, B,
   C and D on buzzer 1, then on buzzers 2 to 4. Expected: "buzzer N, button
   X" under "Presses" for each, with the buzzer's own number (right for
   buzzers 1 and 2 on 2026-10-25). Note wrong buttons or numbers, and the
   "Raw data" line of one of them.
4. **The big button.** Press the big button on buzzer 1. Expected: "button
   Big". It sends code 5 (2026-10-25; the guide gives 5 for key E of the
   vendor's keypads), and the app takes no other code for it, so nothing
   unknown ever buzzes. If no press shows, copy its "Raw data" line: the
   byte after `32` and the buzzer's number is the code (its first hex
   digit). A code of 0 or 6 to F shows as raw data only, with no "not
   counted" mark. Fastest finger with no answers needs
   this fixed before a show, as only the big button buzzes there.
5. **Held buttons.** The 303S buzzer has A to D and the big button, and
   no power switch or other key (2026-10-25). Hold A down for three
   seconds and let go, then the big button. Expected: one press each, none
   while held and none at the release, as on 2026-10-25; note how many
   "Raw data" lines came. A buzzer of another set with more keys: press
   each and note any that shows under "Presses", with its "Raw data" line.
6. **High numbers.** Press A on the highest-numbered buzzer of the set.
   Expected: its own number (up to 64). Not tried yet: the first test had
   buzzers 1 and 2 only.
7. **Colours.** Section 6 checks each light in a show; there, check also
   that dim white (locked out) is easy to tell from white (first) and from
   red (wrong) next to it, on the stage and in its light, and that it is
   bright enough to see (steps 6 and 12 show them together). On the 303S
   both read as white, dim white the fainter one; at arm's length they
   were told apart (2026-10-25), from the back of a room nobody has judged
   yet. Before that,
   or if a light does not change, run
   `hid-monitor` with `lights` (end of this file): every buzzer takes each
   colour in turn, and a second into each, buzzers 2 and 6 alone take the
   next. Note it if those two do not change: the app relies on lighting
   one buzzer right after lighting all of them.
8. **What the receiver says besides presses.** In the exported log, look
   at every line from the receiver (`27 A5 ...`) that is not a press
   (`32` after the length byte). Expected, as on 2026-10-25: the set-up
   answers `10 82`, `14 01`, `12 01` and `85` once, `74` after every
   colour order to all, nothing after a colour order to one buzzer (`2D`),
   `34` and a key when the quizmaster's remote is pressed, and nothing
   else, not even in minutes with nobody pressing. Note any other line.
   None may start with `10`, or with `12 01` while the receiver is open:
   the app would take the first for a receiver that started again and set
   it up anew.
9. **Start alone.** Run `hid-monitor` with `start` (end of this file): it
   sets the receiver up and starts it, but tells no buzzer a colour. On
   2026-10-25 every buzzer blinked once and kept its colour, and its timer
   kept counting from its last colour change. Note it if a later test
   differs. (Ping `86`, which a heartbeat would use, is not sent by this
   build.)
10. **Battery.** No message carried a battery level on 2026-10-25
    (specification BZ-14): no byte of a press differed between the two
    buzzers but the buzzer and the two timers, and the receiver sent
    nothing unasked in 7.5 idle minutes. Nobody knew which buzzer was the
    more charged, though, and the second hex digit of the button byte read
    `C` on every press. With a buzzer nearly flat, run
    `cargo run -p buzzers --example hid-monitor -- 10c4:1819` (end of this
    file), press A a few times on it and on a full one, and note it if
    that digit, or any byte but the buzzer and the timers, differs.
11. **The remote's keys.** Before you start a show (in an open show a key
    also does its action), open the Receiver tab and press each key of the
    quizmaster's remote once, slowly. Expected: under "Quizmaster's
    remote" the row of the key pressed lights up, and "Last pressed" names
    it. The three arrows were named over chat on 2026-10-25: check
    especially that the back arrow lights "Back arrow", the forward arrow
    "Forward arrow" and the middle one "Middle arrow". Note any key that
    lights another row, or none. Then press one key twice quickly: it
    counts once (a second press within 0.7 s is taken for the receiver
    sending it again).

## 4. Record raw reports

1. Press **A** on buzzer 1. Expected: a line appears under "Raw data".
   - If nothing appears: with the Enjoy 303S, the receiver has not answered
     its set-up (section 2, step 4). Otherwise try the other rows with the
     same VID:PID. If none shows reports, note it and go to step 5 (export).
2. On buzzer 1, press A, B, C, D and the big button, each twice, slowly.
   Repeat for buzzer 2 and buzzer 3.
3. Press the big button on buzzers 1 and 2 at the same moment, five times.
4. Hold the big button on buzzer 1 for three seconds.
5. Click **Export log** and save the file.

## 5. Teach buttons (learn mode)

Not with the Enjoy 303S, whose protocol the app knows: the section is
hidden then. Learning could not work on its cable anyway, as the cable
passes nothing until the app has set the receiver up.

1. Under "Teach buttons": buzzer 1, button A, **Start**. Press A three times,
   then **Save**. The form moves on to B, then C, D, the big button, then
   buzzer 2.
2. Teach buzzers 1 to 4.
3. Expected: pressing any taught button now shows "buzzer N, button X" under
   "Presses". If saving shows a conflict, note which buttons; export the log
   again.

## 6. Play

1. Start the demo quiz. In the lobby, press the big button on each buzzer:
   each registers as a team. With the Enjoy 303S, every buzzer goes dark
   when the show starts, whatever an earlier program left lit.
2. Everyone-answers question: each buzzer answers with A-D; the counts match.
3. Fastest-finger question: two players press together several times. The
   team shown first must match who the players think was first; note any
   case where it does not.
4. Hold a button: it must count once.
5. Keyboard keys `1`-`0` are the big button of buzzers 1 to 10: they still
   register in the lobby and buzz in a fastest-finger question with no
   answers (or five or six) next to the buzzers. In a question with
   answers A to D they do nothing, as only A to D answer or buzz there.

With the Enjoy 303S also. The default colours: ready blue, answered and
locked out dim white, waiting its turn yellow, answering (first) white,
right green, wrong red, no question dark (step 25 changes them). Spare buzzers
switched on light with the others and join by pressing, as a late team
(in a fastest-finger question, from the next question): keep them
switched off. Times below are read from the exported
log (section 4, step 5; its first column is in milliseconds) or from
`hid-monitor`, as the Receiver tab shows none. On 2026-10-25 two presses
seemed lost, and once ten pairs in a row with `hid-monitor`: note any
press that leaves no line under "Raw data", and what came before it.

6. **Fastest finger.** When a fastest-finger question starts, every buzzer
   turns blue at the same moment. When one presses, it turns white and the
   others stay blue, as they can still buzz in to wait their turn (step
   12). Note what each light did, and whether the lights change
   later than the press by a delay you can see (film it in slow motion if
   unsure): the app takes all 64 buzzer IDs, which the vendor's guide says
   slows the lights. The winner may show dim white for a moment before
   white; note it if that is long enough to see. Let buzzers 2, 3 and 4,
   and one numbered 5 or higher, each win once: exactly the winner turns
   white each time, none of the others. On the stage, in its light, check
   that the winner's white and the others' blue and dim white are easy to tell
   apart from the back of the room, and that the letter on the projector's
   buzz bar can be read.
7. **The colour a press shows.** For one buzz of step 6, find its "Raw
   data" line: after `27 A5`, the length and `32`, come the buzzer's radio
   ID, the button code, then the colour the buzzer showed. Expected: `43`
   (blue). Brightness aside, a buzz showing any of the app's other colours
   is not counted, and shows as "not counted, the buzzer was not ready, …":
   if every buzz does that, note the byte, as no buzzer could win.
8. **The buzzer's timer.** It counts milliseconds from the buzzer's last
   colour change, and a colour order that repeats the colour it shows
   leaves it counting (2026-10-25). In the app: buzz, judge it wrong, and
   press again a second after the others turn blue. Expected: a timer near
   1000 under "Presses"; note it if far higher, as the presses after a
   Wrong would then be ordered by the wrong origin.
9. **Long questions.** In a fastest-finger question with no time limit,
   press 3 minutes after the buzzers turn blue. Expected: a timer near
   180000 (on 2026-10-25, 25 minutes came through whole: the timer has
   24 bits, so it wraps after 4.6 hours).
10. **Two at once.** Two players press together, ten times. The team shown
    first must have the lower timer under "Presses", and match who the
    players think was first; note any case where it does not, with both
    timers. Also note how far apart the two presses arrive, from the
    exported log: the app waits 100 ms for presses made at the same moment,
    so a gap near or above 0.1 s means it must wait longer. The receiver
    reports every 36 ms, lower numbers first, so pairs of buzzers 1 and 2
    arrived 0 to 36 ms apart on 2026-10-25; buzzers far apart in number
    may arrive further apart. Then the same with buzzer 1 and the
    highest-numbered buzzer of the set, two players, one at each. Last,
    press both big buttons at the same instant with a book laid across
    them, ten times, then swap the two buzzers' places under it and do ten
    more. On 2026-10-25 the timers put buzzer 2 first in all 22 pairs, by
    5 to 45 ms, with one tester's two hands: if the higher number is ahead
    under the book in both places too, its timer starts later after a
    colour change, which favours high numbers in fastest finger. Note both
    timers of every pair.
11. **Too early.** The clock starts as the question is shown (unless the
    quiz has "Start a question's clock only with Next"), so press on the
    slide before, just as Next is pressed, or before the buzzers turn
    blue, and hold the big button down while they turn. Expected: neither
    buzzes (the press shows under "Presses" or as not counted, but the
    question goes on), and pressing again once blue does. If the held
    button buzzes, the receiver repeats a held button and the app takes
    the first repeat in a round for a new press: note it, as the app must
    then forget only when the last press came, not which buttons were
    held. Then one player
    alone hammers the buzzer, eight or more presses a second, from before
    the question starts until after it turns blue: its first press once
    blue must buzz.
11a. **Straight from the lobby.** With the buzzers blue in the lobby,
    press Next (or Go to) onto a fastest-finger question (start a show of
    the demo quiz and go to slide 8). The app darkens the buzzers and turns
    them blue again about 10 ms later. Press one buzzer about a second
    after it turns blue. Expected: a timer near 1000 under "Presses", not
    the time since the lobby; repeat with the highest-numbered buzzer and
    with every buzzer of the set lit. If the timer comes out high, a buzzer
    missed the dark order and the round's order is unfair: note it. Then
    the players hammer their big buttons in the lobby while Next is
    pressed: no buzz comes from a press made in the lobby (it shows as not
    counted under "Presses"), and the first press once blue buzzes.
12. **The queue.** While one team's buzz is judged, three other teams
    press one after the other, two of them almost together. Expected:
    each turns yellow as it presses and joins the projector's bar in
    the order they pressed, the near tie in the order the players think
    is right; the clock stays stopped. Judge wrong: that buzzer turns red
    and stays red until the question ends, the next team in the bar turns
    from yellow to white and the clock still stands, and no buzzer still
    blue blinks or changes. Note whether yellow (waiting), white
    (answering) and red (wrong) are easy to tell apart at arm's length
    and from across the room. Judge each wrong in turn:
    once nobody waits, the clock goes on, and the first press of a blue
    buzzer buzzes in. Note the order the Raw data's timers give for the
    presses made during the judging: they must count from the question's
    start (larger than those of the first buzz), as the blue buzzers'
    colour never changed (design 2.6). A team judged wrong, or waiting,
    cannot buzz again.
13. Judge a buzz right. Expected: that buzzer turns green.
14. **Which buttons buzz.** A fastest-finger question with answers A to D
    (slide 10 of the demo quiz): A to D buzz in, and the letter pressed
    shows in the Director's status and on the projector's bar; the big
    button does nothing, nor do keys `1`-`0`. Press the big button and then
    a letter on the same buzzer: the letter buzzes. A question with two
    answers (make one in the editor): A and B buzz, C and D do not. A
    fastest-finger question with no answers (slide 8) or six (slide 9): the
    big button buzzes in, A to D do nothing. Note whether the audience
    should see the letter on the projector before the quizmaster judges it.
15. Everyone-answers question: the buzzers turn blue, and each turns dim
    white once it answered. After the results, the buzzers that answered
    right turn green and the others red. On a question with two answers,
    C, D and the big button do not count as answers.
16. Switch one player off in the Director. Expected: their buzzer turns dim
    white, its presses do not count, and the others can still buzz. Switch
    them on again during a fastest-finger question: their buzzer stays dim
    white and cannot buzz until the next question, as the others' timers
    count from the start, and the Teams tab says "from the next question".
    In an everyone-answers question, it turns blue and can answer. Then,
    during a fastest-finger question, select every team in the Teams tab
    and click **Enable**: nothing changes, and everyone can still buzz.
    Also switch a player on just after a buzz was judged wrong.
17. Fastest-finger question with no answers (the keys stand for the big
    button): buzz first with a keyboard key (say `5`).
    Expected: the buzzers that have not buzzed stay blue while it is judged,
    and one pressed meanwhile turns yellow and waits its turn. Judge
    it wrong: the one waiting turns white and answers next; once nobody waits, the first
    to press counts. (With one buzz only, or in a show begun before
    rules version 8, the others turn dim white while it is judged.)
18. **Late teams.** Between questions (a billboard, or a closed question),
    press a buzzer that is not in the show yet. Expected: it registers.
    Do the same during an everyone-answers question: it registers and its
    answer counts. During a fastest-finger question: it registers, turns
    dim white and plays from the next question.
19. **Spare buzzers.** Switch on a buzzer that is not in the show during a
    fastest-finger question: note its colour, and from the "Raw data" line
    of its press the colour byte it reports (step 7). It should light blue
    with the others, and its press registers it as a late team, which
    plays from the next question. If its byte reads `00`, its press is not
    counted at all: note that.
20. **Idle buzzers.** Leave one buzzer untouched for ten minutes during a
    show, and switch another on mid-show. Note whether each kept or took
    its colour, went to sleep, and whether its first press counted, with
    the colour byte of that press.
21. End the show. Expected: every buzzer goes dark. Start a show again:
    in the lobby every buzzer stays dark until pressed, and each one
    pressed registers and turns blue. Do a test run from the editor (F5)
    and end it, then start a real show: no buzzer keeps a colour from the
    test run.
22. **The remote in a show.** Run a whole show from the remote alone,
    standing where the quizmaster will stand: forward arrow for each
    step, tick and cross to judge a fastest-finger buzz, play / pause to
    pause the clock and go on, trophy for the leaderboard, back arrow
    between questions to go back a slide, colour bars to play a video
    again. Expected: each key does what the Receiver tab says, once per
    press. Back arrow after a question, then forward arrow: the question
    comes back with its answer shown, takes no presses, and forward goes
    on with the scores unchanged. Note from how far away and through what the remote still
    works.
23. **Quiz settings on the buzzers.** In File › Quiz settings, switch on
    "Players can change their answer while the question runs". In an
    everyone-answers question, before every player has answered, press A
    on a buzzer, then B. Expected: the buzzer turns dim white after A, and
    B still counts (the Responses tab shows B). Note whether players need
    another light while they can still change. Then switch off "Mark the
    right answer on the projector" and reveal a question: the projector
    marks nothing, but each buzzer still lights green or red. Note whether
    that should wait for the quizmaster too.
24. **Sounds in the room.** Run part of a show through the venue's
    speakers with the default sounds, and in File › Quiz settings › Sounds
    and music pick a piece of music for "While the clock runs". Expected:
    each moment sounds once; the ticking of the last 5 seconds ends as the
    time is up, and stops while the clock is paused; the music fades away
    while a buzz waits for its verdict. Note whether the effects and the
    music are too loud or too soft against the quizmaster's voice.
25. **Colours of your own.** In the Receiver tab, under "Buzzer colours",
    set "Answered" to black, "Buzzed first" to orange and "Out of the
    question" to purple. Expected: in an everyone-answers question each
    buzzer goes dark once it answered, and with "Players can change their
    answer" on (step 23) a press on a dark buzzer still changes its
    answer. In a fastest-finger question the winner turns orange and the
    others purple, and a press on a purple buzzer is not counted. Change a
    colour during an everyone-answers question: the buzzers take it at
    once. Change one during a fastest-finger question: the buzzers keep
    their colours until the question is over. For each
    colour, note whether the buzzer shows what the Receiver tab shows
    beside it (≈), dim colours most of all: only the defaults have been
    seen on the hardware. Then click "Default colours".

## 7. Failures

1. Mid-question, pull the USB cable. Expected: the Director shows "connection
   lost, reconnecting". Plug it back: "Enjoy 303S" again (not "not ready
   yet") within about two seconds, and presses work without restarting
   the show. With the Enjoy
   303S the buzzers show their lights again once it is back: blue in a
   fastest-finger round, the results if they were showing, and while a buzz
   is judged white for the team answering, yellow for those waiting, red
   for those judged wrong, dim white for those out, and blue for those
   that can still buzz. Also pull it while a buzz is being judged:
   once back, no buzz counts until the quizmaster judges.
2. Mid-question, pull the RJ45 plug at the receiver and plug it back,
   leaving the USB side in. The computer cannot see this, as the cable
   stays connected. Note whether presses and lights work again by
   themselves. If they do not, click **Reconnect** next to the receiver in
   the Receiver tab: presses and lights must come back as in step 1. Do the
   same with the receiver's power adapter, out for about five seconds,
   once while a question runs and once while a buzz is judged; note what
   the status, the lights and the presses did, and anything under "Raw
   data" when it powered up again. Once, after the adapter goes back in,
   press a buzzer before anything else and note whether the lights work
   then: a press tells the app the receiver is open without it being set
   up again, so if they stay dark the app must also send take and open
   once on such a press.
3. **Reconnect while working.** During a fastest-finger question, with
   nothing unplugged, click **Reconnect**. The app sets up a receiver that
   is already open. Expected: "Enjoy 303S" again within a second. If it
   stays at "not ready yet", press any buzzer: a press tells the app the
   receiver is open, and it must then say "Enjoy 303S" and light the
   buzzers. If even that does not help, unplug the receiver's power for a
   moment, and note which of the three it took. Note whether any light
   blinked or changed, and the timer of a press made right after (small:
   the timers started again).
4. Mid-question, force-quit the app, leaving the receiver powered. Start
   it again and resume the show: scores and the question state are as
   before, the status reaches "Enjoy 303S" (as in step 3, note whether a
   press or a power cycle was needed), and the buzzers show the lights of
   the resumed step.

## 8. Release smoke check

The pages run under the app's content security policy only in an installed
build (`tauri dev` serves them without it), so check once on the Windows
installer, then on the Mac, that nothing it should allow is blocked:

1. Start a show with a quiz that has a picture, a sound and a video, under
   a built-in theme with its own fonts and background (Bakchus, say).
   Expected on the projector: the theme's fonts and background, the
   picture, the sound and the video, which plays to its end.
2. In the editor, select a slide with a sound and choose **Normalize
   volume**. Expected: it measures and reports the gain, with no error.
3. Choose something that asks first (ending the show, removing a file from
   the media library). Expected: the question appears with Yes and No in
   the app's language.
4. In the **Media player** tab, add a sound and a video and play each.
   Expected: both play.
5. In File › Quiz settings › Sounds and music, pick one of the app's
   effects, one of its pieces of music and a sound file of your own, and
   play each with its play button. Expected: all three play.
6. In Settings › Voices, play a Czech and an English sample, then download
   the voice. Expected: the samples play before the download, and the
   download shows its progress again after switching to another tab and
   back. Then start a show with a quiz whose reading aloud is on and step
   to a question. Expected: the voice reads it, and the projector and the
   show do not stall while it renders. On Windows, also open Reliability
   Monitor (`perfmon /rel`): no "Buzzdome stopped working" entry for the
   voice process, and no Windows error dialog appeared at any point.
   With the sound going to the projector or speakers the show uses
   (HDMI, USB or Bluetooth), wait a minute in silence on a slide before a
   question, then go on to it. Expected: the voice's first word is heard
   whole, as when questions follow quickly. With Answer and Info on at the
   foot of the command panel, the voice says "Správná odpověď je za …"
   after the reveal and reads a section slide; the Voice, Effects and Music
   sliders change each sound at once and are kept after a restart.

7. On Windows with Claude Desktop, ask the assistant to make a design over
   MCP (`save_theme`), then open Studio's Design gallery. Expected: the
   design is there, and `buzzdome.log` says whether it was taken from a
   packaged app's copy (`design custom.… from …\LocalCache\Local\…: Added`).
   Then ask it to change that design by its id (another colour), and open
   the gallery again. Expected: the change shows (`Updated` in the log).
   With Process Monitor (Sysinternals), filtered on `.lock`, note which
   themes `.lock` the packaged server opens while it saves, the real
   folder's or its copy's in `LocalCache`, and send it back with the log.
   Start a show and ask it to save a design meanwhile. Expected: the
   assistant is told that a show is running, and the projector does not
   change.

A step that fails here and not in a dev build is the policy blocking it:
note the step and attach `buzzdome.log`, where each window notes what the
policy blocked ("the content security policy blocked …", at most five a
minute).

## 8a. Full-room rehearsal (20 teams)

What a simulation cannot show: the radio and the event laptop with every
buzzer of a real evening. The app side was played with 24 simulated buzzers
pressing within the same millisecond, a 30-question show and a crash
(`app/e2e/scale.e2e.ts`); this checks the hardware under the same load. Use
the event laptop on battery as at the venue, with the projector, and as
many buzzers as the show will have (20 or more), each with its own ID.

1. All buzzers on one table, the rest of the bundle out of reach (a 303S
   buzzer has no power switch: a spare one pressed joins as a team). Start
   a show and have everyone press at once in the lobby. Expected: every
   buzzer is a team within about a second; none missing, none twice.
2. Press a spare buzzer once the first slide shows. Expected: the Director
   says which buzzer joined; switch it off in the Teams tab.
3. An everyone-answers question: all press an answer together on a count
   of three. Expected: the answered count reaches every team and the
   question closes by itself; at the reveal every buzzer shows right or
   wrong. Note how long (a slow-motion video helps) from Next to the last
   buzzer lit ready, and from the reveal to the last buzzer lit right or
   wrong.
4. A fastest-finger question: all press together. Expected: the queue on
   the projector and in the Responses tab lists every team, the first lit
   white, the others yellow; judge three wrong in a row and each next team
   takes the turn at once.
5. Fifteen minutes of questions in a row at show pace (Next pressed as soon
   as a step shows). Expected: no press lost, no buzzer left in an old
   colour, the projector never behind the Director by more than a moment.
6. Mid-question, end the app with Task Manager (End task), start it again
   and resume. Expected: names and scores as before, the question started
   again, all buzzers lit as the resumed step.
7. Walk to the far end of the hall with three buzzers and repeat step 3.
   Expected: their answers count as the others'.

Note any press that did not count (which buzzer, which step) and the two
timings of step 3.

## 8b. Stage lights on two networks

The system sends an Art-Net broadcast to 255.255.255.255, and sACN to its
multicast group, by its default route only, and the Lights tab says it is
sending as soon as the send succeeds. Check it once with the venue laptop
on two networks: Wi-Fi (the default route) and a cable or USB-Ethernet
adapter to the lights node.

1. Art-Net with host 255.255.255.255: switch a look. Note whether the
   lights change, and which interface the frames leave by (Wireshark,
   filter `udp.port == 6454`).
2. The same with the node's own address, then with its network's
   broadcast address (2.255.255.255 for a 2.x.x.x node). Expected: the
   lights change both times.
3. sACN with no host, then with the node's address. Note whether the
   lights change each time.

Note the networks, the addresses and what the lights did in each step.

## 9. Send back

Attach to the project thread:

- the VID:PID, usage and interface of the receiver row;
- with the Enjoy 303S: the notes from sections 3, 6 and 7, above all the
  big button, other buttons, the colour byte of a press, the timer
  readings, the two-at-once presses, how the lights looked, what the
  receiver did when its power or RJ45 plug went, and the battery lines
  of section 3, step 10;
- the exported log files from sections 4 and 5;
- the result of the release smoke check (section 8) and of the full-room
  rehearsal (section 8a);
- what failed, with the exact message.

For the Enjoy 303S that settles the open points of its protocol
(specification section 11). For any other receiver, the log is what a
protocol for it would be written from (specification BZ-5, BZ-10).

## Without the app

The same raw reports can be printed from a terminal on any machine with
Rust. Close Buzzdome and the vendor's software first: either can open the
cable at the same time as `hid-monitor`, and both would set up the receiver
and drive the lights.

```sh
cargo run -p buzzers --example hid-monitor                      # list devices
cargo run -p buzzers --example hid-monitor -- 1234:abcd         # print reports
cargo run -p buzzers --example hid-monitor -- 10c4:1819 rush    # Enjoy 303S, fastest finger
cargo run -p buzzers --example hid-monitor -- 10c4:1819 lights  # Enjoy 303S, every light
cargo run -p buzzers --example hid-monitor -- 10c4:1819 start   # Enjoy 303S, set up, no colour
```

It runs the app's own receiver code: it prints the status (for the Enjoy
303S, `answered: true` once the receiver answered its set-up), each report
and the presses read from it, with each buzzer's timer. The buzzers show
blue and take answers A to D; with `rush` they are in a fastest-finger
round, whose presses come in the order of their timers. With `lights` every
buzzer shows off, ready, locked, first, right and wrong in turn, two seconds
each, and a second into each, buzzers 2 and 6 alone take the next light.
Every press is taken then: on a buzzer other than 2 and 6, one made just
before the light changes shows a timer near 2000 if the timer counts
milliseconds. With `start` the receiver is set up and started, but no
buzzer is told a colour.
