# Quiz file format (version 6)

A quiz travels as one file with the extension `.quiz`. It is a ZIP archive:

```text
my-quiz.quiz
├── quiz.json          the quiz: slides, questions, answers, scoring
├── media/             pictures, sounds and videos the quiz uses
│   ├── flag.png
│   ├── round-2/intro.mp4
│   └── song.mp3
└── theme/             only when the quiz's theme is not one of the app's own
    ├── theme.json
    └── backgrounds/default-18ec42420e57a7ec.png
```

The app writes this file from the quiz editor. A plain `quiz.json` with a
`media/` folder next to it opens too; that is handy for writing quizzes by
hand or generating them with a script.

Rules for readers and writers (implemented in `crates/quiz-file`):

- `quiz.json` is UTF-8 JSON at the root of the archive (a byte order mark
  before it, as Notepad writes one, is read past). Its fields are below.
- Media files live under `media/`. Slides refer to them by their path in the
  archive, for example `"media/flag.png"`. Names may contain sub-folders.
  Every part must work on Windows, macOS and Linux alike, so these are
  refused: empty parts, `\ : * ? " < > |` and control characters, a
  trailing dot or space (which also rules out `.` and `..`), and names
  Windows reserves (`CON`, `PRN`, `AUX`, `NUL`, `COM0`-`COM9`,
  `LPT0`-`LPT9`, with any extension). The editor renames imported files to
  fit, and so it does when it opens a `.quiz` file an older version wrote
  with such names (see Versioning).
- Two media files must not have names that differ only in letter case or
  in how their accents are encoded (`Flag.png` and `flag.png`, or `kůň`
  with `ů` as one character or as `u` and a ring): macOS takes them for
  one file, and Windows does when the case differs. A quiz that uses both
  is refused; when it uses only one, a show refuses it too if the other
  comes first in the archive, as its name would find that file, and the
  editor opens the used one under a numbered name (`flag-2.png`).
- ZIP entry names written with backslashes (some Windows tools do that) are
  read with `/` in their place.
- A quiz whose `theme` is installed on the computer that saved it and
  not one of the app's own (`builtin.*`) carries that theme package in `theme/`:
  its `theme.json` and the fonts and backgrounds it names (with any file a
  key of a newer theme format names), the format of spec 5.2 (together at
  most 512 MB). Opening the file installs the theme where it is missing,
  or replaces an installed one of the same id with a lower `version`, so
  the quiz looks the same on another computer; one of the same or a higher
  `version` stays as it is, even where the two were changed apart, and so
  does one made on this computer by an AI assistant, whatever the file's
  `version`. Not while a show runs. Only the quiz's own theme is installed: a `theme/` whose
  id is not the quiz's `theme`, or is one of the app's own, is ignored.
  Saving the quiz again carries the theme as installed, or as the file
  brought it when that copy is newer than an installed one not made
  there by an AI assistant, so a quiz never loses its theme on a computer where it could
  not be installed. A `theme/` of the quiz's theme that this app cannot
  read (a newer app's format, or broken) is carried again as it came,
  `theme.json` and the files beside it, when no theme of that id is
  installed. A file without `theme/`, or
  one opened by an app that does not know it, shows the default theme
  where the quiz's theme is not installed. An AI assistant makes such
  themes with the MCP tool `save_theme` (docs/ai-assistants.md).
- Entries outside `quiz.json`, `media/` and `theme/` (for example the
  `__MACOSX/` folder some ZIP tools add) are ignored.
- A file does not open at all if it unpacks to more than 4 GB or has more
  than 10,000 entries, if it holds more than 64 ZIP end records (a quiz
  file holds one), if `quiz.json` is missing or is not JSON of this
  format, or if its `schemaVersion` is newer than the app's.
- The show also refuses a file that breaks any other rule in this
  document, for example a slide referring to a media file that is not in
  the archive. The editor opens such a file all the same and lists what to
  fix before the quiz can be played.
- Writers store media uncompressed (they are compressed already), save
  only the media the quiz uses, and refuse to write a file that readers
  would refuse for its size or number of entries.

When a show starts, the app unpacks the file into its data folder
(`quizzes/<content hash>/`) and plays the media from there, so the show
keeps working and can be resumed after a crash even if the original file
was moved or deleted.

## quiz.json

Its JSON Schema is generated from the app's quiz model; the app's MCP
server gives it after this guide (`quiz_format`, see
[`ai-assistants.md`](ai-assistants.md)). The schema
gives the shape of every field; the rules below that relate fields (a right
answer within the answers, a media file that is there) are checked by the
app.

```json
{
  "schemaVersion": 5,
  "title": "Pub quiz, March",
  "theme": "builtin.night",
  "slides": [
    { "id": "round-1", "type": "billboard", "title": "Round 1: Geography",
      "picture": "media/map.jpg",
      "background": { "file": "media/stage.mp4", "repeat": true, "muted": true, "sync": false } },
    { "id": "q1", "type": "question", "mode": "everyone",
      "text": "Which city is the capital of Moravia-Silesia?",
      "answers": ["Opava", "Ostrava", "Frýdek-Místek", "Karviná"],
      "correct": [{ "answer": 0, "share": 50 }, { "answer": 1, "share": 100 }],
      "timeLimitS": 20, "points": 100, "pointsEnd": 50, "penalty": 0,
      "notes": "Ostrava has been the regional capital since 2000; Opava, the historic capital of Silesia, earns half." },
    { "id": "q1-why", "type": "explanation",
      "text": "The region was created in 2000 with Ostrava as its seat." },
    { "id": "q2", "type": "question", "mode": "fastestFinger",
      "text": "Name this song.",
      "sound": { "file": "media/song.mp3", "start": "withClock", "volume": 80,
                 "part": { "fromMs": 15000, "toMs": 45000 }, "gainDb": -2.5,
                 "replay": { "part": { "fromMs": 45000, "toMs": null }, "delayMs": 1000 } } },
    { "id": "end-1", "type": "endOfRound", "title": "End of round 1" },
    { "id": "final", "type": "final", "title": "Tonight's winners",
      "sound": { "file": "media/fanfare.mp3", "start": "onDemand", "volume": 90 } }
  ]
}
```

### Quiz

| Field | Type | Meaning |
| --- | --- | --- |
| `schemaVersion` | number | `6` when a slide has a free [`layout`](#free-layout), else `5`, so a quiz without one still opens in apps from before version 6. Version 1 to 5 files open with the same meaning (see Versioning); a file with a higher version, or with no whole number from 1 here, is refused with a message. |
| `title` | text | Shown on the welcome screen and in the Director. |
| `theme` | text or `null` | Id of the look of the screens (`builtin.classic`, `builtin.studio`, `builtin.night`, `builtin.showtime`, `builtin.neon`, `builtin.daylight`, `builtin.aurora`, `builtin.sunset`, `builtin.chalkboard`, `builtin.gala`, `builtin.bakchus`, `builtin.bakchus-contours`, later installed themes, such as those an AI assistant made with `save_theme`, spec 5.2). Missing, `null` or not installed: the default look, so a quiz never fails to open or play over it. A value that is not a theme id (dot-separated parts of lower-case letters, digits, `-` and `_`, at least two parts, at most 100 bytes) reads as missing. |
| `slides` | list | The show in order. |
| `categories` | list | Named looks the slides can take on; see [Categories](#categories). Left out when there are none. |
| `settings` | object | How the show runs; see [Settings](#settings). Left out when every setting is its default. |
| `sounds` | object | What the show sounds like; see [Sounds](#sounds). Left out when every moment plays its default at the default volumes. |
| `welcome` | object | The screen the show opens on; see [Welcome screen](#welcome-screen). Left out while it is off with nothing on it. |
| `pronunciations` | list | How the voice says words it reads wrongly; see [Pronunciation list](#pronunciation-list). Left out when empty. `change_quiz` sets the whole list, or single entries with `addPronunciations` and `removePronunciations`. |

A field of the quiz that the format does not have (such as `timeLimit`, which
belongs to a question), and a value of `settings`, `sounds` or `welcome` that
does not read (a wrong type, a name or language the format does not have) or
is cut to its range, take their default, and opening the file lists each by
its path under File › Info (`valueUnread`, such as `settings.jokers`); the AI
tools' checks list them under `leftOut`. One of the app's sounds that does not
fit its moment is kept (a newer build may have it) and only the AI tools'
checks list it.

### Text lengths

Each text has a longest length in characters (spec QZ-13), so the room can
read it on the projector: a long text is drawn smaller until it fits, down
to a floor, and these lengths fit there with six answers and a picture on
the slide.

| Text | Most characters |
| --- | --- |
| the quiz's `title` | 80 |
| a question's `text` | 250 |
| each of a question's `answers` | 80 |
| a question's `readAs` | 500 |
| the `title` of a `billboard`, `endOfRound` or `final` slide | 80 |
| the `text` of a `billboard` or `explanation` slide | 400 |
| a slide's `notes` | 2000 |
| `welcome.heading` | 80 |
| `welcome.footer` | 120 |
| each `word` and `sayAs` of `pronunciations` (at most 200 entries) | 80 |

The editor's fields take no more and count the characters as the limit
nears. A longer text keeps the quiz from being saved, and the AI tools'
checks refuse it (`textTooLong`, `answerTooLong`); a file written before
the limits still opens and plays, and the editor lists each text to
shorten. The JSON Schema gives each as `maxLength`.

### Every slide

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `id` | text | required | Unique within the quiz. Keeps the show journal valid when slides are edited. |
| `type` | `billboard`, `question`, `explanation`, `endOfRound`, `final` | required | See below. |
| `notes` | text | `""` | For the quizmaster only. |
| `picture` | media path | none | PNG, JPEG, WebP, GIF or SVG. |
| `video` | object | none | Shown in place of a picture; a slide has one or the other. Once started it pauses while a player answers, while the clock is paused and once the question is over, and goes on after. |
| `video.file` | media path | required | MP4 (H.264) or WebM. |
| `video.autoplay` | yes/no | `true` | Starts by itself `introPauseMs` after the slide is shown; otherwise it waits for the quizmaster's Play video. Either way Play video starts it again from the start of `part`. |
| `video.introPauseMs` | 0 to 60000 | `0` | Milliseconds between showing the slide and starting the video, so the question can be read first. The editor gives a new video 1000. |
| `video.muted` | yes/no | `false` | |
| `video.repeat` | yes/no | `false` | Plays `part` again from its start until the slide ends. |
| `video.volume` | 0 to 100 | `100` | Percent. |
| `video.speed` | 25 to 250 | `100` | Playback speed in percent. |
| `video.part` | span | whole file | The part of the file that plays. The file itself is not changed. |
| `video.effect` | `blur`, `mosaic` or `null` | `null` | Questions only: hides the picture at full strength when the question starts and fades out as the clock runs down, gone when the time is up or the answer is revealed. Without a clock it stays at full strength until then. |
| `video.replay` | object | none | Questions only: once the answer is revealed, the video stops and plays this part once, as `sound.replay`. |
| `video.replay.part` | span | required | The part to play then. |
| `video.replay.delayMs` | 0 to 60000 | `0` | Milliseconds between the reveal and the replay. |
| `sound` | object | none | Played from the Director computer's sound output. |
| `sound.file` | media path | required | MP3, WAV, OGG or M4A. |
| `sound.start` | `onSlide`, `withClock`, `onDemand` | `onSlide` | When the slide opens; while the question clock runs (pauses with it; questions only); or only when the quizmaster presses Play. |
| `sound.repeat` | yes/no | `false` | Plays `part` again from its start until the slide ends. |
| `sound.volume` | 0 to 100 | `100` | Percent. |
| `sound.part` | span | whole file | The part of the file that plays. The file itself is not changed. |
| `sound.gainDb` | -30 to 20 | `0` | Loudness gain in dB on top of `volume`, to 0.1 dB: normalizing sets it so all sounds play equally loud (spec SN-9). A number too large for the app to hold (beyond about ±3.4e38), or `null`, reads as `0` and opening lists it as left out; a number within that but outside -30 to 20 opens and is reported as a problem. An AI assistant cannot measure loudness: it leaves `0`, and the quizmaster uses Normalize in Studio. |
| `sound.replay` | object | none | Questions only: played once after the answer is revealed. |
| `sound.replay.part` | span | required | The part to play then. |
| `sound.replay.delayMs` | 0 to 60000 | `0` | Milliseconds between the reveal and the replay. |
| `background` | object | none | Picture or video behind this slide, instead of the theme's. Versions 1 and 2 wrote the media path alone; it reads as a background with the default options. |
| `background.file` | media path | required | A picture or a video (formats as `picture` and `video.file`). |
| `background.repeat` | yes/no | `true` | Video only: loops. |
| `background.muted` | yes/no | `true` | Video only: plays without its sound. |
| `background.sync` | yes/no | `false` | Video only: pauses while a player answers, while the clock is paused and once the question is over. |
| `style` | object | none | Colours, gradients and fonts over the theme's; see [Slide style](#slide-style). |
| `category` | text | none | Id of the category whose look the slide took on (see [Categories](#categories)). An id no category of the quiz has is dropped when the file opens, and listed under File › Info. |
| `layout` | list | none | Where the slide's parts, pictures and text boxes are drawn; see [Free layout](#free-layout). Without it, the slide is laid out by its type. |

A **span** is `{ "fromMs": number, "toMs": number or null }`, milliseconds
from the start of the file; `toMs: null` runs to the end of the file, so the
whole file is `{ "fromMs": 0, "toMs": null }`. A span must not end before it
starts. An AI assistant cannot tell how long a file is (`list_media_files`
gives sizes, not lengths), so it trims only with times the quizmaster gives.

### Slide style

```json
"style": {
  "fill": { "from": "#0B1E3F", "to": "#3A6EA5", "kind": "vertical" },
  "headline": { "color": "#FFCC00", "font": "Georgia", "size": 120, "italic": true },
  "answers": { "fill": { "from": "#FFFFFF", "to": "#D0D8E0", "kind": "vertical" }, "color": "#102030", "transparency": 20 }
}
```

Every field is optional and falls back to the theme's look. A field with a
value that does not fit the rules below (a colour that is not hex, a size
out of range, an unknown kind) reads as missing, so a style never keeps a
quiz from opening or playing. As saving leaves such a value out (and a
field the reader does not know), the editor lists each one under File ›
Info when it opens the file. Writers leave out what is not set, and a
slide with nothing set has no `style`.

| Field | Type | Meaning |
| --- | --- | --- |
| `fill` | gradient | Behind the slide when it has no `background`; over the theme's background. |
| `headline` | text style | The question of a question slide, the title of another. |
| `text` | text style | The text of a `billboard` or an `explanation`. |
| `answers` | text style | Every answer of a question alike. |
| `timer` | text | How a question's clock is drawn: `ring` (the default, written as no value), `bar`, `digital`, `hourglass` or `stopwatch`. Another slide has no clock and keeps it for a change of type. |

When the editor changes a slide's type, the headline (the question, the
title, or an explanation's text) keeps its look in the part the new type
styles it with (`text` on an explanation, `headline` elsewhere), and the
`fill` and `timer` stay; the texts that start anew start with the theme's look.

A **text style** has:

| Field | Type | Meaning |
| --- | --- | --- |
| `color` | colour | Of the text. |
| `font` | text | Name of a font installed on the computer that shows the quiz, at most 64 characters, without `" ' \ ; { } < >` or control characters. Not installed there: the theme's font, so a quiz written for another computer is safest with the theme's fonts (left out) or a font every Windows and macOS computer has, such as `Arial`, `Georgia` or `Verdana`. |
| `size` | 50 to 200 | Percent of the theme's size for this text; see the sizes below. |
| `bold`, `italic`, `underline` | yes/no | `false` turns off what the theme has (titles and questions are bold). |
| `align` | `left`, `center`, `right` | |
| `shadow` | yes/no | A drop shadow under the text; titles and questions have one in the built-in themes. |
| `shadowColor` | colour | Of that shadow. |
| `fill` | gradient | Behind the text: an answer's panel, or a box around a title or text. |
| `transparency` | 0 to 100 | Percent of the fill (`fill` or the theme's) that shows through: 0 is solid, 100 invisible. |

A text's theme size, in pixels of the 1920 x 1080 stage: a title 110, the
title of an end of round or the final 80, a question 66 (56 beside a
picture or a video), a slide's text and a text box 48, an explanation 50,
an answer 52 (`quiz_core::TEXT_PX`). Studio shows every size as a share of
a slide's normal text (48 px) and offers text styles as in Markdown:
heading 1 is 200 %, heading 2 160 %, heading 3 130 % and heading 4 115 % of
normal text, all bold. A file stores such a style as the text's `size` with
`bold`, by the formula stored = shown × 48 / base, rounded, where shown is
the share of normal text and base the text's own pixels above: heading 1 is
`200` on a slide's text, `145` on a question and `87` on a title.

A **colour** is `#RRGGBB`, or `#RRGGBBAA` with its opacity (`00` invisible,
`FF` solid). A **gradient** is `{ "from": colour, "to": colour, "kind": … }`
with `kind` one of `vertical` (top down), `horizontal` (left to right),
`diagonal` (top left to bottom right), `diagonalUp` (bottom left to top
right) or `radial` (middle out); `from` and `to` alike make a plain colour.

### `billboard`

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `title` | text | required | |
| `text` | text | `""` | Shown under the title (and under the picture). |

### `question`

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `text` | text | required | The question. |
| `mode` | `everyone`, `fastestFinger` | required | Everyone answers with A-D; or the first to buzz answers and the quizmaster judges. |
| `answers` | list of text | `[]` | 2 to 4 for `everyone` (one per answer button A-D). Up to 6 (A-F) for `fastestFinger`; it may be empty. With 1 to 4 the player buzzes in with the answer's button, A-D, so the first press is the answer; with none, 5 or 6 the big button buzzes in and the player answers aloud (specification BZ-19). |
| `correct` | list of objects | `[]` | The right answers, each once: `answer` is an index into `answers` from 0, `share` the percent of the points it gives, 1 to 100 (default `100`). At least one for `everyone`; a `fastestFinger` question may have none, and then the quizmaster judges. Only `everyone` may give a share below 100: the quizmaster judges a `fastestFinger` answer without saying which one it was, so a right one gives all of the points. A `fastestFinger` share below 100 in a file saved before this was checked reads as 100, and the editor says so. |
| `timeLimitS` | number | `20` | Seconds, at most 3600; `0` means no clock (the quizmaster ends the question). |
| `points` | number | `10` | Points for a right answer with a `share` of 100 at the start of the clock, -100000 to 100000. Another share gives that percent of them, rounded half away from zero. |
| `pointsEnd` | number | none | Points when the clock runs out, same range; points fall evenly from `points` to this. |
| `penalty` | number | `0` | Points taken for a wrong answer, 0 to 100000. |
| `readAs` | text | none | How the voice says the question when it reads it out (spec SN-10), such as a name written as it sounds; left out, it reads `text`. Numbers, dates, units and common abbreviations it says by itself. |

### `explanation`

Explains the answer of a question. It explains the nearest question before
it in the same round (an `endOfRound` or `final` slide ends the search), and the screen
shows that question with its right answers above `text`. With no question
before it in its round, only `text` and the slide's picture or video are
shown. Players do not answer; the next step goes to the next slide.

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `text` | text | `""` | Why the answer is right. Line breaks are kept. |

### `endOfRound`

The leaderboard takes the place of a picture or video, so the slide's own
are not shown.

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `title` | text | required | Shown above the leaderboard. |

### `final`

The final ranking: a drum roll, then third, second and first place one by
one, then the whole ranking, one quizmaster step each. Its `sound` plays as
on any slide (when the slide opens, or on demand from the Director), so it
carries the winners' music, and its `background` replaces the theme's
`final` screen. It has no `picture` or `video`. A quiz without a `final` slide shows the ranking after its
last slide; with one, the show ends after its last slide, and the
quizmaster's "go to the final ranking" goes to the last `final` slide.

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `title` | text | `""` | Shown above the podium and the ranking; empty shows the default title. |

### Categories

```json
"categories": [
  { "id": "c-films", "name": "Films",
    "background": { "file": "media/film-loop.mp4", "repeat": true, "muted": true, "sync": false },
    "style": { "headline": { "color": "#FFCC00", "bold": true } } }
]
```

A category (spec QZ-10) is a look the slides copy: applying it gives a
slide the category's `style` fill, the looks of the texts that slide
shows and, to a question, its `timer`, and the category's `background`
when it has one; the slide's
picture, video and sound stay, and its `category` remembers the id.
Changing the category later changes no slide until it is applied again,
and deleting it leaves its slides' look as it is. A quiz written by hand or
by an AI assistant applies a category by writing its look onto the slide
too: the slide's `style` and `background` as the category has them, beside
`category`. A `category` alone changes nothing a show draws. Through
`change_quiz` (or Studio's AI assistant) a slide takes on its category's
look when its `category` changes; writing the id it already has changes
nothing, so to apply a changed category again, a slide is edited with
`"category": null` and then, in another change, with the id. A background video is
stored once in `media/`, however many slides use it.

| Field | Type | Meaning |
| --- | --- | --- |
| `id` | text | 1 to 64 characters, unique among the quiz's categories. |
| `name` | text | 1 to 40 characters, unique regardless of case, of spaces around it and of how its accents are encoded, as a spreadsheet's Category (Kategorie) column names it. |
| `background` | object or `null` | As a slide's `background`. |
| `style` | object | As a slide's `style`, read the same way (a value that does not read is left out and listed). Left out when nothing is set. |

An empty, too long or duplicate id, a missing, too long or taken name,
and a background that is not a picture or video in `media/` are problems
that keep the quiz from being saved. They do not keep it from being
played: a show reads only the slides, which got the category's look when
it was applied (`Problem::keeps_from_playing`).

### Settings

```json
"settings": { "allAnswered": "reveal", "allAnsweredDelayS": 3, "nextAfterReveal": true, "nextAfterRevealDelayS": 8 }
```

The quiz's advanced settings (spec QZ-11), for its whole show; each
question keeps its own time, points and answers. Every default keeps the
show as it ran before there were settings, but for `startOnNext`, and a
value that does not read reads as its default, so a quiz always opens and
plays.

| Field | Type | Meaning |
| --- | --- | --- |
| `startOnNext` | true/false | A question shown waits for the quizmaster's Next to start its clock and take answers (default false: the clock starts and the players can answer as soon as Next or a jump shows the question, before app rules version 7 every question waited). A question restarted, also after a crash, always waits for Next. |
| `allAnswered` | text | What the show does once a question has nobody left to answer (every player switched on answered it, or in fastest finger answered it wrong): `wait` for the quizmaster's Next (default), `reveal` the right answer, or go on to the `nextSlide` without showing it. A question ended by its time or by the quizmaster always waits. |
| `allAnsweredDelayS` | number | Whole seconds the show waits before it does it, 0 to 10 (default 3; more reads as 10). The quizmaster can press Next meanwhile, or hold the step (Hold, key P), and the question then waits for Next. |
| `nextAfterReveal` | true/false | Once a question's answer is shown (by the quizmaster, by `allAnswered`, or as a fastest finger judged right), the show goes on to the next slide by itself, as Next would (default false). The quizmaster can press Next first, or hold it. |
| `nextAfterRevealDelayS` | number | Whole seconds the answer stays on screen first, 0 to 60 (default 5; more reads as 60). |
| `runClockOut` | true/false | A timed question's clock runs to its end even once nobody is left to answer; the question then closes as everyone having answered, so `allAnswered` applies (default false). |
| `changeAnswer` | true/false | In an everyone-answers question a player can change their answer while it runs; their last answer counts, with its time (default false: the first answer counts). |
| `oneBuzz` | true/false | A fastest-finger question takes one buzz: nobody else can buzz in while it is judged nor once it is judged wrong, so no team waits its turn, and the question has nobody left to answer (default false). |
| `noAnswerPenalty` | true/false | In an everyone-answers question a player switched on who gives no answer loses the question's `penalty`, as for a wrong answer (default false). |
| `hideAnswer` | true/false | The projector does not mark the right answers when they are shown, so the quizmaster can tell them; the Director still marks them, and the buzzers still light right or wrong (default false). |
| `hideBuzzPoints` | true/false | The projector does not show the points a fastest-finger buzz won or lost; the leaderboard still shows the scores (default false). |
| `answerChart` | true/false | Once an everyone-answers question's answer is shown, the projector draws a bar on each answer for the share of the players the question counted who gave it; none with `hideAnswer`, which hides the counts too (default false: the counts only). |
| `jokers` | number | Jokers each player has for the show, 0 to 5 (default 0: none; more reads as 5). A joker doubles what one question gives the player, the penalty too (spec SF-8). |
| `language` | text | The language the quiz is written in, for the voice that reads it out: `cs` (default) or `en`. |
| `readAloud` | text | What the Director reads out when a question comes on screen (spec SN-10): `off` (default), `question` (its text), or `questionAndAnswers` (its text, then each answer after its letter). |
| `voice` | number | Which of the app's voices reads, 0 to 9 (default 0; more reads as 9): 0 to 4 sound female, 5 to 9 male. |
| `voiceSpeed` | number | How fast the voice reads, in percent of its own pace, 80 to 120 in steps of 10 (default 100). A whole number outside reads as the nearer end, one between the steps as the nearest step, and anything else (negative, fractional, not a number) as 100. |
| `readCorrectAnswer` | true/false | Once a question's answer is shown, the Director says which answer was right, by its letter and words ("The right answer is B: Paris"); the answers that give all the points, or every right one when none does (default false). |
| `readInfoSlides` | true/false | The Director reads each section slide's title and text, and each explanation's text, as it comes on screen (default false). |
| `clockAfterReading` | true/false | With `readAloud` on and `startOnNext` off, a question shown waits until the Director has read it out, and its clock starts then (default false: the clock runs while the voice reads). A question that is not read waits for nothing; Next starts the clock sooner. |

### Sounds

```json
"sounds": { "slots": { "buzz": { "builtIn": "buzz.horn" }, "wrong": "none", "lobbyMusic": { "file": "media/intro.mp3" } }, "effectsVolume": 100, "musicVolume": 40 }
```

What the show sounds like (spec SN-1 to SN-4). The Director plays it. Each
moment of the show in `slots` plays one of the app's own sounds
(`{ "builtIn": "<id>" }`), a sound file of the quiz
(`{ "file": "media/<name>" }`, an MP3, WAV, OGG or M4A in the media
folder), or nothing (`"none"`). A moment left out plays its default. A
moment, a choice or an id that a build does not know reads as left out, as
does one of the app's effects chosen for music or the other way round, so a
quiz always opens and plays; each is listed as `valueUnread`, but for one
of the app's sounds that does not fit, which is kept.

| Field | Type | Meaning |
| --- | --- | --- |
| `slots` | object | Moment to choice, for the moments that do not play their default. |
| `effectsVolume` | number | Percent of the effect files' own level, 0 to 100 (default 100; more reads as 100). |
| `musicVolume` | number | Percent of the music files' own level, 0 to 100 (default 50, under the quizmaster's voice; more reads as 100). |

Both volumes are multiplied by the player's volume in the Director.

Effects play once when their moment comes. The first of the app's sounds
listed for an effect is its default; each effect can also play any of the
app's other effects.

| Moment | When | The app's sounds made for it |
| --- | --- | --- |
| `clockStart` | A question's clock starts. | `start.chime`, `start.gong`, `start.go` |
| `countdown` | Over a timed question's last 5 seconds, so it ends as the time is up. A pause or a buzz stops it, and the clock going on starts it where the clock is. | `countdown.ticks`, `countdown.beeps`, `countdown.pulse` |
| `buzz` | A player buzzes in first on a fastest-finger question, stopping its clock; buzzes that wait their turn are silent, so the team answering is heard. | `buzz.classic`, `buzz.bell`, `buzz.laser`, `buzz.horn` |
| `correct` | A buzz is judged right. | `correct.chime`, `correct.dings`, `correct.fanfare` |
| `wrong` | A buzz is judged wrong. | `wrong.buzzer`, `wrong.trombone`, `wrong.bonk` |
| `timeUp` | A question's time is up. | `timeup.horn`, `timeup.gong`, `timeup.alarm` |
| `reveal` | A question's right answer is shown. | `reveal.whoosh`, `reveal.sparkle`, `reveal.sting` |
| `leaderboard` | The leaderboard opens. | `leaderboard.rise`, `leaderboard.drums`, `leaderboard.chord` |
| `place` | The final ranking shows a place before the winner's that a player holds. | `place.cymbal`, `place.stab`, `place.boom` |
| `winner` | The final ranking shows the winner. | `winner.fanfare`, `winner.applause`, `winner.party` |

Music plays over and over while the show is at its moment, and fades from
one piece to the next; a moment that plays the same file as the one before
goes on with it. It makes way while the slide's sound, a slide video with
sound or the media player plays, and stops while the clock is paused, while
a buzz waits for its verdict and while a question's answers are in but not
shown. Music plays nothing by default; each moment can play any of the
app's music.

| Moment | When | The app's music made for it |
| --- | --- | --- |
| `lobbyMusic` | Before the first slide, while the buzzers register. | `music.lobby`, `music.lounge` |
| `betweenMusic` | On billboards, explanations, the ends of rounds and the leaderboard, and once a question's answer is shown. | `music.lounge`, `music.lobby` |
| `clockMusic` | While a question's clock runs. | `music.thinking`, `music.race` |
| `buildUpMusic` | While the final ranking builds up to the winner. | `music.drumroll` |
| `winnerMusic` | Once the final ranking shows the winner. | `music.victory` |

A quiz file whose sound file is not a sound in its media folder does not
play, and the editor lists the problem (`soundMedia`).

### Welcome screen

```json
"welcome": { "on": true, "heading": "Friday quiz", "logo": "media/logo.png", "intro": "media/intro.mp4", "introSound": true, "footer": "Teams of four, we start at eight" }
```

The screen the show opens on (spec SF-3), before the buzzers register. The
projector shows the heading by the logo, the intro picture or video in the
middle and the footer on a strip, over the theme's welcome background, and
the Director plays the `lobbyMusic` (or the intro video plays its own
sound, `introSound`). Buzzers pressed meanwhile do not register, so the room
can be handed its buzzers first; the quizmaster's Next goes on to the
registration. Starting
the show over goes back to the registration. A value that does not read
reads as its default, so a quiz always opens and plays.

| Field | Type | Meaning |
| --- | --- | --- |
| `on` | true/false | The show opens on the welcome screen (default false: on the registration). What the screen shows is kept while it is off. |
| `heading` | text | The text on top, by the logo; the quiz's `title` when empty (default). |
| `logo` | text or `null` | A picture by the heading, `media/<name>` (default none). |
| `intro` | text or `null` | A picture, or a video that plays over and over, in the middle of the screen, `media/<name>` (default none). |
| `introSound` | true/false | The intro video plays with its own sound, such as a clip with music, at the music volume and in place of the `lobbyMusic` (default false: muted, and the music plays). Nothing for a picture. |
| `footer` | text | A text on a strip at the bottom; no strip when empty (default). |

A quiz file whose logo is not a picture, or whose intro is neither a
picture nor a video, in its media folder does not play, and the editor
lists the problem (`welcomeMedia`).

### Pronunciation list

```json
"pronunciations": [{ "word": "Connery", "sayAs": "Koneri" }, { "word": "Sean Connery", "sayAs": "Šón Koneri" }]
```

Words or phrases the voice reads wrongly, such as foreign names, each with
how to say it, written as it sounds in the quiz's language (spec SN-10).
Everything the voice reads goes through the list: questions (their `readAs`
too), answers, the right answer said after the reveal, and section and
explanation slides with their text boxes; the voice's clips are rendered
with it, so a change renders them again.

- A `word` is found only as a whole word: no letter or digit right before
  or after it, so `Connery` is not found inside `Conneryho`. An inflected
  form needs an entry of its own.
- Small and capital letters match alike (`connery` finds `Connery`), but a
  word of one letter or all in capitals is found only as written (`NATO`
  is not `nato`, `A` is not the word `a`). Accents matter (`Dvořák` is not
  `Dvorak`), however they are encoded. The spaces of a phrase match any
  run of spaces, and every apostrophe (`'`, `’`) any other.
- Where two entries start at one place the longest wins, and each place is
  replaced once: what an entry says is not looked up again. Of two entries
  for one word the first wins.
- `sayAs` is said as written. An entry with an empty `sayAs` changes nothing.

An entry that is not an object with the texts `word` and `sayAs`, or whose
`word` is blank, is left out on reading and listed under File › Info
(`valueUnread`, such as `pronunciations.2`); the rest are kept. More than 200
entries, or a text over 80 characters, keep the quiz from being saved
(`tooManyPronunciations`, `textTooLong`) but not from being played.

## Spreadsheets

Questions can also be written in a spreadsheet and imported into a quiz
(spec QZ-8), with a column per field under a heading in English or
Czech; an export writes a quiz back under the headings of the app's
language. A sheet without a question column is refused. `quiz_core::sheet` turns rows into
slides and back, `quiz-file` reads and writes the files.

**Files.** Import reads `.xlsx`, `.xlsm`, `.xls`, `.ods` (every visible
sheet) and `.csv`, up to 50 MB (unpacked), 10,000 rows over all sheets and
200 columns. A CSV file is UTF-8 or UTF-16 with a byte order mark,
else UTF-8, else Windows-1250; its separator is the one an Excel `sep=;`
first line names, else whichever of `;`, tab and `,` the headings row uses
most. As in a workbook, the headings are the first row with a filled cell:
blank lines and rows of bare separators above them are skipped. Export writes UTF-8 with a byte order mark
and CRLF line ends, separated by `;` when the app is in Czech and `,` in
English, as Excel expects in those locales. A sheet cannot say that a
question has answers but none correct (a fastest-finger question can), so
the export names the rows of such questions: imported again, their first
answer is correct.

**Cell values.** A workbook cell that is no text is read as text in one
fixed wording, Czech for dates, as Czech Excel turns a typed `17.11.1989`
or `Pravda` into a date or a flag. It is not always what Excel shows: a
number keeps a decimal point (`30`, `1.5`, also an answer typed `3,14` in
Czech Excel, which comes in as `3.14`; type such an answer with a leading
`'` to keep the comma), a percentage its stored value (`71 %` comes in as
`0.71`, as the cell's number format is not read), a date `17.11.1989`, a
time `10:30` (`10:30:15` with seconds, so a score `2:1` comes in as
`02:01`), a date and time `17.11.1989 10:30`, a duration `25:30`, a flag
`PRAVDA` or `NEPRAVDA` in a Czech quiz and `TRUE` or `FALSE` in an English
one (the quiz's language, File › Quiz settings). A date's own display
format is not read, so a typed `1.2` that Excel made a date comes in as
`1.2.2026`; type such answers with a leading `'`. An error, and a formula
with no value saved, are empty. A question, answer or notes cell that is
a flag, a date or time, or a number that is no whole number gets an import
note naming its column, row and value, so the author can check it.

**Sheets and rows.** The headings are in a sheet's first row with values,
a CSV file's first line. A heading is known whatever its case, accents,
spaces and dashes (`Odpověď 1`, `odpoved1` and `ODPOVĚĎ-1` are one
heading, as are `Background video` and `BACKGROUND-VIDEO`), in either
language. A sheet without a question column is skipped; with more than
one sheet of questions, each is a round that a billboard with the sheet's
name opens. Each row with a value is a slide. Only the question column is
needed; a column left out or a cell left empty takes the default, so a
sheet of questions and answers is a quiz to finish in the editor.
File › Import shows an example sheet, its headings and types taken from
`sheet::sheet_words` (`SHEET_WORDS` in `Constants.ts`).

| English | Czech | Value |
| --- | --- | --- |
| `Type` | `Typ` | The slide type (below); `Question` for a question, which an empty cell also means. |
| `Question` | `Otázka` | The text. |
| `Answer 1`-`Answer 6` | `Odpověď 1`-`Odpověď 6` | Answers. `[Paris]` marks a right one, and every answer in brackets is right; with none marked, the first is right and the answers are shuffled. With a right one marked, answers keep their columns up to the last one filled: an empty cell between filled ones is an empty answer, so the others keep their letters; with none marked, empty cells are skipped. |
| `Notes` | `Poznámky` | Notes for the quizmaster. |
| `Answer time` | `Čas na odpověď` | Seconds, 0 to 3600; 20 when empty. |
| `Points`, `Points at end` | `Body`, `Body na konci` | Points (10 when empty), falling from the start to the end value when both are given. |
| `Penalty` | `Srážka za chybu` | Points taken for a wrong answer (either sign); none when empty. |
| `Picture` | `Obrázek` | The slide's picture. |
| `Sound`, `Video` | `Zvuk`, `Video` | The slide's sound and video. |
| `Background`, `Background video` | `Pozadí`, `Video na pozadí` | The slide's background (a picture or video; a video in the second). |
| `Category` | `Kategorie` | The name of one of the quiz's categories, in any case: the slide takes on its look, but keeps a background of its own. A name the quiz has no category of is listed in the notes, so categories are made in the quiz before importing. Export writes the name of the slide's category. |
| `Read as` | `Jak přečíst` | How the voice says a question when it reads it out (`readAs`). |

The columns from `Type` to `Points` are the basic ones: an export and the
template always write them, the others only when a slide has a value in
them.

**Types.** Known in either language as headings are: `Section`/`Sekce`
a billboard (the first line of the text is its title, the rest its
text), `Explanation`/`Vysvětlení`, `End of round`/`Konec kola`,
`Results`/`Výsledky` (the final results), `Question`/`Otázka` and
`Fastest finger`/`Rychlá odpověď`. An unknown type is listed in the notes
and the row read as if it had none. A row with no type and with text or
answers is a question, and a row with only media a billboard. A question
with 2 to 4 answers is everyone answers on the A-D buttons; with none,
one or more than four, or the type `Fastest finger`, it is fastest finger,
the big button buzzing and the answer said aloud with none or more than
four (`Button::buzzes_in`). Export, the template and the File › Import
guide write a type on every row, `Question` on every question that is
not `Fastest finger`, so authors learn one way; an empty type stays
accepted.

**Media.** A cell names a file, relative to the sheet or as a full path;
a file not found there is looked for by its name next to the sheet. A file
taken from outside the sheet's folder (a full path, or one with `..`) is
listed in the import's notes. A network or device path
(`\\server\share\…`, `\\?\…`, `\\.\…`, `\??\…`) is never read, as
Windows would contact the server just to look; only its name is looked for
next to the sheet. The file is copied into the quiz. Settings follow in braces,
separated by `;`: `intro.mp4{start-at=00:00:05;loop=false}`. Times are
`hh:mm:ss`, `mm:ss` or seconds, with a fraction; flags are `true`/`false`,
`yes`/`no` or `1`/`0`.

| Setting | On | Value |
| --- | --- | --- |
| `start-at`, `stop-at` | sound, video | The part that plays. |
| `loop` | sound, video, background video | Flag. |
| `volume` | sound, video | 0 to 100. |
| `silent` | video, background video | Flag. |
| `speed` | video | 25 to 250 (%). |
| `effect` | video | `blur`, `mosaic` or `none`. |
| `intro-pause` | video | Seconds before it starts (1 by default, as in the editor). |
| `sync-with-quiz` | background video | Flag: holds with the show. |
| `autoplay` | video | Flag: starts by itself or waits for Play video. |
| `plays` | sound | `on-slide`, `with-clock` (questions) or `on-demand`. |
| `gain` | sound | Loudness gain in dB. |
| `replay`, `replay-start-at`, `replay-stop-at`, `replay-delay` | sound, video on a question | The part played again after the reveal, and the seconds before it. |

Export leaves the answer time, points and penalty empty where they are
the defaults, writes only the settings that differ from these defaults, every
picture, sound and video a cell names (no other type of file) next to the CSV file under its own name (numbered
when another file has it; the welcome screen's, the quiz sounds', the
categories' and free-layout pictures have no column and stay in the quiz),
and the right answers in brackets, so an exported quiz
imports as it was, except that every right answer comes back with all of
the points (the sheet has no column for a share) and a section title on
several lines comes back on one: the first line of a section's cell is its
title, so export joins the title's lines with spaces. A cell a spreadsheet program would run as a formula
(starting with a tab, or after any spaces with `=`, `@`, or `+` or `-` not
followed by just a number, also full-width) gets a leading `'`, so it opens
as text; the import takes it off.
So does a wrong answer that is itself in brackets (after any `'`s it
starts with), so it does not come back as a right one.

**What is left out.** Columns the app does not know, a second column
with the same heading, answers on a slide that is no question, a picture
next to a video, media a slide cannot have and files that are not there
are left out, and the import lists each with the rows it came up in. A
text longer than its [length](#text-lengths) is imported whole, and the
editor lists it to shorten before the quiz is saved.

## Playback notes

- Pictures and videos are shown by the system's web view (WebView2 on
  Windows, WebKit on macOS and Linux). On Linux, WebKit plays media through
  GStreamer and needs its plugins for MP3, M4A and MP4 (see tauri-apps/tauri
  issue 3725). The `.deb` recommends `gstreamer1.0-plugins-good`, `-bad` and
  `gstreamer1.0-libav`; with the AppImage, install them yourself.
- Media play without a click: Tauri's web view library (wry) allows
  autoplay by default, so a video with sound on the projector starts by
  itself. To verify on each OS with the installers.

### Free layout

A `billboard`, `question` or `explanation` slide may place what it shows
anywhere on the 1920 x 1080 stage, as on a presentation slide. `layout`
lists the objects drawn, each over those before it:

```json
"layout": [
  { "x": 0, "y": 0, "w": 1920, "h": 160, "kind": "part", "part": "timer" },
  { "x": 960, "y": 200, "w": 860, "h": 420, "kind": "part", "part": "question" },
  { "x": 100, "y": 200, "w": 800, "h": 450, "kind": "part", "part": "media" },
  { "x": 110, "y": 730, "w": 1700, "h": 180, "kind": "part", "part": "answers" },
  { "x": 100, "y": 660, "w": 800, "h": 60, "kind": "picture", "file": "media/logo.png" },
  { "x": 960, "y": 640, "w": 860, "h": 70, "kind": "text", "text": "Hint: it is on a river", "style": { "italic": true } }
]
```

| Field | Type | Meaning |
| --- | --- | --- |
| `x`, `y` | number | The object's top left corner, in stage pixels from the stage's top left. At least 24 pixels of the object stay on the stage. |
| `w`, `h` | number | Its width and height, 24 to the stage's. A value out of range is brought into it when the file opens; fractions are rounded. |
| `kind` | `part`, `picture`, `text` | What it is. |
| `part` | text | `part` only: one of the slide's own parts, whose content stays in the slide's fields. A question has `timer` (the bar with the clock and points), `question`, `media` (its `picture` or `video`) and `answers` (all of them as one block); a billboard `title`, `media` and `text`; an explanation `explained` (the question it explains, with its right answers), `media` and `text`. A part the list leaves out is drawn in a fixed default frame for the slide's type (on a question all above y 910), under the rest; one listed twice, or one of another type, is not drawn. |
| `file` | media path | `picture` only: a picture of the formats `picture` takes, drawn whole within the frame. |
| `text` | text | `text` only: at most as long as a slide's text; empty or missing is an empty box, which shows nothing on the projector. |
| `style` | text style | `text` only, optional: its look over the theme's font, colour and size of a slide's text. It keeps to the left of its frame unless `align` is set. |

Texts that do not fit their frame are drawn smaller until they do, down to
the floor of other texts (spec QZ-13). On a question the buzz bar of a
fastest-finger question (150 pixels high) and the joker strip (96 pixels)
slide in over the stage's foot: the answers are drawn clear of them, 20
pixels above, cut to fit there or lifted when that would leave less than
half of them. On a question that is not fastest-finger the joker strip
comes in only while a team plays its joker, so only then do answers placed
that low move up. The editor shades the band (the joker strip's when the
quiz gives jokers), offers the line 20 pixels above it as a guide, and
stops the answers there as they are moved, so they are saved where they
are drawn. The spreadsheet export (CSV) has no column for a layout: a
quiz exported and imported again is laid out by its slides' types. A slide has at most 40 objects. An
object that does not read (an unknown `kind` or `part`, a missing field other than a text box's `text`) is
left out when the file opens and listed under File › Info; `layout` on an
`endOfRound` or `final` slide is dropped the same way. The editor's Reset
layout removes `layout`. A slide that changes type keeps its pictures and
text boxes, gives a part's frame to the new type's part that is for the
same (a billboard's title is a question's question), and lists the new
type's other parts over the rest in their default frames.

## Versioning

| Version | Change |
| --- | --- |
| 1 | First version. |
| 2 | Adds `explanation` slides and, later within version 2, the quiz `theme` (builds from before that drop it when they save). Version 1 files read as version 2 unchanged. |
| 3 | `background` becomes an object with video options; sounds get `part`, `gainDb` and `replay`. Version 1 and 2 files read as version 3 unchanged. Later within version 3, a `fastestFinger` question may have up to 6 answers instead of 4; earlier builds list such a question as a problem. |
| 4 | Adds `final` slides. Version 1 to 3 files read as version 4 unchanged. Later within version 4, videos get `introPauseMs`, `volume`, `speed`, `part`, `effect` and `replay`; a video without them plays as before. Later still, slides get `style`; builds before it show the theme's look and drop the style when they save. |
| 5 | A question's `correct` becomes a list of right answers, each with a `share` of the points. A version 1 to 4 question with `correct: n` reads as `[{ "answer": n, "share": 100 }]`, and one without as `[]`. Later within version 5, the quiz gets `categories` and slides `category`; builds before it drop them when they save, and the slides keep the look they took on. Later still, a slide's `style` gets `timer`; builds before it draw a ring and drop it when they save. Later still, the quiz gets `settings`; builds before it play as with the defaults and drop them when they save. Later still, `settings` gets `nextAfterReveal`, `nextAfterRevealDelayS`, `runClockOut`, `changeAnswer`, `oneBuzz`, `noAnswerPenalty`, `hideAnswer`, `hideBuzzPoints` and `jokers`; builds before it play as with the defaults and drop them when they save. Later still, the quiz gets `sounds`; builds before it play their own sounds and drop it when they save. Later still, `settings` gets `answerChart`; builds before it show the counts only and drop it when they save. Later still, the quiz gets `welcome`; builds before it open on the registration and drop it when they save. Later still, `settings` gets `startOnNext`; builds before it always wait for Next and drop it when they save. Later still, `settings` gets `language`, `readAloud`, `voice` and `clockAfterReading`; builds before it read nothing out and drop them when they save. Later still, `settings` gets `voiceSpeed` and a question `readAs`; builds before it read at the voice's own pace and the question as written, and drop them when they save. Later still, texts have [longest lengths](#text-lengths); a longer text in a file written before plays, and the editor lists it to shorten before saving. Later still, `settings` gets `readCorrectAnswer` and `readInfoSlides`; builds before it read neither and drop them when they save. Later still, the quiz gets `pronunciations`; builds before it read words as written, list the field under File › Info as not read, and drop it when they save. |
| 6 | Slides may have a free [`layout`](#free-layout). Only a quiz that has one is written as version 6, so apps from before it refuse it rather than show its slides without the pictures and texts placed on them; a quiz without one is still written as version 5. Version 1 to 5 files read as version 6 unchanged. |

Fields may be added within a version as long as older files keep their
meaning; readers ignore fields they do not know. Anything else (a new slide
type, a changed meaning, a rule that refuses files that used to play) needs
the next `schemaVersion` and a migration that opens older files unchanged.
Readers keep a quiz in the current version, so saving an older file writes
the current one.

Quizzes are not kept in quiz files alone: a show's session folder keeps its
copy (`quiz.json`), and its journal keeps every quiz the show took as edited
since it began (a `takeQuiz` line, `docs/design.md`). Both are read as a
file is (`Quiz::read_value`), so a migration must read them too: a journal
written by an older app has to resume after an update.

Builds of the editor within version 4 kept a few fields when a slide changed
type that its new type cannot play: a `picture` or `video` on a `final` or
`endOfRound` slide, and `sound.start: withClock`, `sound.replay`,
`video.replay` and `video.effect` on a slide that is not a question. Readers
drop them, and a sound that waited for the clock plays when the slide opens,
so such a file opens and plays; saving writes it without them. The editor
lists what it dropped under File › Info and shows the quiz as unsaved until
it is saved.

These limits were added within version 2, before that rule was kept, so a
version 1 or 2 file may break them. The editor opens such a file and lists
each problem; the show plays it once it is fixed and saved.

| Limit | An older file that breaks it |
| --- | --- |
| Media names work on every system (the name rules above). | In a `.quiz` file, the editor gives each such file the closest name that fits (`what?.png` becomes `what_.png`, with `-2` added if that name is taken) and points the slides to it; the quiz shows as unsaved until it is saved. A plain `quiz.json` is left as written and the names are listed. |
| An `everyone` question has at most 4 answers, one per answer button. | Listed; remove answers or make it `fastestFinger`, which allows 6. |
| `points`, `pointsEnd` and `penalty` within 100000, `timeLimitS` at most 3600. | Listed; the editor keeps new values within range. |
