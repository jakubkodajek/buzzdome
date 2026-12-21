// The quiz's pronunciation list (`Quiz.pronunciations`): words the voice
// reads wrongly, such as foreign names, and how to say them instead. Every
// text the voice reads goes through `pronounce` (`read-aloud.ts`), so the
// list applies to titles, questions, answers and info slides alike.
//
// Matching: a whole word or phrase only (no letter or digit right before or
// after it, so "Connery" is not found inside "Conneryho"; a sign at its
// start or end may touch anything, so "%" is found in "50%"), in either case but not without accents ("Dvořák" is not
// "Dvorak", which sounds different), any run of spaces in a phrase matching
// any other and any apostrophe any other. A word of one letter ("A") or in
// capitals ("NATO") is found only as written, so the entry "A" leaves the
// word "a" alone. Where two entries could
// start at one place the longest wins, and each place is replaced once:
// what an entry puts in is never matched again. An inflected form needs an
// entry of its own.

import type { Pronunciation } from "../types";

/** One pass over a text for a whole list: the pattern of every entry, longest first, and what each says. */
interface Matcher {
  pattern: RegExp;
  /** The entry each capture group of `pattern` stands for, by its index in the list. */
  entries: number[];
}

const matchers = new WeakMap<readonly Pronunciation[], Matcher | null>();

/**
 * The word as the list compares two entries, the same way `pronounce`
 * finds it (`Pronunciation::key` in quiz-core says it alike): NFC, no
 * outer spaces, a run of spaces as one, any apostrophe as "'", and small
 * letters unless it is one letter or in capitals.
 */
export function keyOf(word: string): string {
  const text = word.normalize("NFC").replace(INVISIBLE, "").replace(SPACES, " ").trim().replace(ANY_APOSTROPHE, "'");
  return caseSensitive(text) ? text : text.toLowerCase();
}

/** U+FEFF, an invisible mark some editors put in: no part of a word. */
const INVISIBLE = /\uFEFF/gu;
/** Runs of white space as Rust's `char::is_whitespace` knows it (`\s` without U+FEFF, with U+0085). */
const SPACES = /[\s\u0085]+/gu;

/** Whether `entry` says anything in place of its word: a word and a way to say it, neither blank. */
export function pronounces(entry: Pronunciation): boolean {
  return entry.word.trim() !== "" && entry.sayAs.trim() !== "";
}

const APOSTROPHES = "'’‘ʼ";
const ANY_APOSTROPHE = new RegExp(`[${APOSTROPHES}]`, "gu");

/** Whether `word` is found only as written: one letter, or capitals. */
function caseSensitive(word: string): boolean {
  // Letters as Rust's `char::is_alphabetic` knows them, Roman numeral signs ("Ⅳ") too.
  const letters = [...word].filter((c) => /\p{Alphabetic}/u.test(c));
  return letters.length === 1 || (letters.length >= 2 && letters.every((c) => c !== c.toLowerCase() && c === c.toUpperCase()));
}

/** `c` as the pattern finds it: in either case unless `exact`, any apostrophe for one. */
function charPattern(c: string, exact: boolean): string {
  if (APOSTROPHES.includes(c)) return `[${APOSTROPHES}]`;
  const lower = c.toLowerCase();
  const upper = c.toUpperCase();
  if (!exact && lower !== upper && [...lower].length === 1 && [...upper].length === 1) return `[${lower}${upper}]`;
  // Any sign by its code ("-" in "Jean-Luc" escaped as "\-" is no valid pattern with the `u` flag).
  return /[\p{L}\p{N}]/u.test(c) ? c : `\\u{${c.codePointAt(0)?.toString(16) ?? "0"}}`;
}

/** `source` as a pattern, or null when it is none: a word the list cannot find is passed over, never thrown during a show. */
function patternOf(source: string, flags: string): RegExp | null {
  try {
    return new RegExp(source, flags);
  } catch {
    return null;
  }
}

/**
 * The word as the pattern finds it: its spaces any run of spaces, a letter
 * or digit at its start or end not beside another (the pattern has no `i` flag: each letter is matched in either case
 * itself, or as written for `caseSensitive` words).
 */
function wordPattern(word: string): string {
  const text = word.normalize("NFC").trim();
  const exact = caseSensitive(text);
  const body = text
    .split(/[\s\u0085]+/u)
    .map((part) => [...part].map((c) => charPattern(c, exact)).join(""))
    .join("[\\s\\u0085]+");
  const edge = (c: string | undefined) => (c === undefined || !/[\p{L}\p{N}]/u.test(c) ? "" : "[\\p{L}\\p{N}]");
  const chars = [...text];
  const before = edge(chars[0]);
  const after = edge(chars[chars.length - 1]);
  const whole = `${before ? `(?<!${before})` : ""}${body}${after ? `(?!${after})` : ""}`;
  // A capital letter alone that starts a sentence before a word in small letters ("A co?") is the word "a", not the letter;
  // elsewhere ("Vitamin A obsahuje") it is the letter.
  if (chars.length === 1 && /\p{Lu}/u.test(chars[0])) {
    const starts = "(?:^|[.!?…]\\s*)";
    return `(?:(?<=${starts})${whole}(?![ \\t]+\\p{Ll})|(?<!${starts})${whole})`;
  }
  return whole;
}

function matcherOf(dictionary: readonly Pronunciation[]): Matcher | null {
  const cached = matchers.get(dictionary);
  if (cached !== undefined) return cached;
  // Longest first, so "Sean Connery" is found before "Connery"; the first of two alike wins.
  const used = dictionary
    .map((entry, index) => ({ entry, index, length: entry.word.trim().length }))
    .filter(({ entry }) => pronounces(entry))
    .sort((a, b) => b.length - a.length || a.index - b.index);
  // An entry whose pattern does not build (none should) is left out, not the whole list.
  const found = used.filter(({ entry }) => patternOf(wordPattern(entry.word), "u") !== null);
  const pattern = found.length === 0 ? null : patternOf(found.map(({ entry }) => `(${wordPattern(entry.word)})`).join("|"), "gu");
  const matcher = pattern === null ? null : { pattern, entries: found.map(({ index }) => index) };
  matchers.set(dictionary, matcher);
  return matcher;
}

/** The entry of `dictionary` a match of its matcher found: the one whose group took part. */
function entryOf(matcher: Matcher, groups: readonly (string | undefined)[]): number {
  const group = groups.findIndex((found) => found !== undefined);
  return matcher.entries[group];
}

/** `text` as the voice is to say it: each word of `dictionary` found in it said as its `sayAs`, written as it stands. */
export function pronounce(text: string, dictionary: readonly Pronunciation[]): string {
  const matcher = matcherOf(dictionary);
  if (!matcher || text === "") return text;
  return text.normalize("NFC").replace(matcher.pattern, (...args: unknown[]) => {
    const groups = args.slice(1, 1 + matcher.entries.length) as (string | undefined)[];
    return dictionary[entryOf(matcher, groups)].sayAs.trim();
  });
}

/**
 * How many times each entry of `dictionary` is found in `texts`, as
 * `pronounce` finds them (a place counts for the longest entry there), by
 * its index in the list. An entry that says nothing yet counts as if it did,
 * so the quizmaster sees a word is found before writing how to say it.
 */
export function occurrences(texts: readonly string[], dictionary: readonly Pronunciation[]): number[] {
  // Only the words the texts may have go into the pattern: with a list of 200, most are found nowhere,
  // and one long pattern tried at every place of every text is what makes typing in the list slow.
  const may = mayHave(texts);
  const counted = dictionary.map((entry) =>
    entry.word.trim() === "" || !may(entry.word) ? { word: "", sayAs: "" } : { ...entry, sayAs: entry.sayAs.trim() || entry.word },
  );
  const matcher = matcherOf(counted);
  const counts = dictionary.map(() => 0);
  if (!matcher) return counts;
  for (const text of texts) {
    for (const match of text.normalize("NFC").matchAll(matcher.pattern)) counts[entryOf(matcher, match.slice(1))]++;
  }
  return counts;
}

/** The texts run together, in small letters and in capitals, without spaces, each apostrophe alike. */
const loosely = new WeakMap<readonly string[], { lower: string; upper: string }>();

/**
 * Whether `texts` may have `word` anywhere: false only when no form of it
 * the pattern could find is there (in either case, any spaces, any
 * apostrophe), so leaving such a word out of the pattern changes no count.
 */
function mayHave(texts: readonly string[]): (word: string) => boolean {
  let all = loosely.get(texts);
  if (!all) {
    const joined = squeezed(texts.join("\u0000"));
    all = { lower: joined.toLowerCase(), upper: joined.toUpperCase() };
    loosely.set(texts, all);
  }
  const { lower, upper } = all;
  return (word) => {
    const one = squeezed(word);
    return lower.includes(one.toLowerCase()) || upper.includes(one.toUpperCase());
  };
}

/** `text` composed (NFC), without white space, each apostrophe as "'". */
function squeezed(text: string): string {
  return text.normalize("NFC").replace(/[\s\u0085\uFEFF]+/gu, "").replace(ANY_APOSTROPHE, "'");
}

/** Endings of Czech cases, longest first, after a word's stem. */
const CZECH_ENDINGS = ["ovi", "ova", "ovo", "ovou", "ově", "ého", "ému", "ou", "em", "ho", "mu", "ům", "ech", "ách", "m", "a", "e", "ě", "u", "y", "i", "o", "ů", "í"];

/**
 * Other forms of `word` that `texts` have, which its entry does not find
 * ("Conneryho" for "Connery", "Goetha" for "Goethe"): words that start
 * with it, or with it less a last vowel, and go on, as written there, each
 * once, at most `most`. A word of one letter or a phrase has none.
 */
export function otherForms(texts: readonly string[], word: string, most = 3): string[] {
  const text = word.normalize("NFC").trim();
  if ([...text].length < 3 || /\s/u.test(text)) return [];
  const stem = text.replace(/[aeiouyáéěíóúůý]$/iu, "");
  // The word's stem with a Czech ending, not any longer word ("Bach" is not "Bacharach").
  const written = (part: string) => [...part].map((c) => charPattern(c, false)).join("");
  // "Connery" + "ho", "Goeth(e)" + "a"
  const pattern = patternOf(`(?<!\\p{L})(?:${written(text)}|${written(stem)})(?:${CZECH_ENDINGS.join("|")})(?!\\p{L})`, "gu");
  if (!pattern) return [];
  const found = new Set<string>();
  for (const one of texts) {
    for (const match of one.normalize("NFC").matchAll(pattern)) {
      if (match[0].toLowerCase() !== text.toLowerCase()) found.add(match[0]);
      if (found.size >= most) return [...found];
    }
  }
  return [...found];
}

/** `otherForms` worked out once for each word of one set of texts. */
const formsOf = new WeakMap<readonly string[], Map<string, string[]>>();

/** `otherForms(texts, word)`, kept for the same `texts` while rows are typed in. */
export function knownForms(texts: readonly string[], word: string): string[] {
  let known = formsOf.get(texts);
  if (!known) {
    known = new Map();
    formsOf.set(texts, known);
  }
  let found = known.get(word);
  if (!found) {
    found = otherForms(texts, word);
    known.set(word, found);
  }
  return found;
}

/**
 * The entries of a pasted list, one a line: the word, then a tab (as a
 * spreadsheet's two columns paste), " = " or ";", then how to say it. A
 * line with no word is passed over. Null for a text of one line with none
 * of those: it is one word, typed into its field as it is.
 */
export function pastedEntries(text: string): Pronunciation[] | null {
  const lines = text.split(/\r?\n/).filter((line) => line.trim() !== "");
  const split = (line: string) => line.match(/^(.*?)(?:\t|\s=\s|;)(.*)$/u);
  if (lines.length < 2 && !(lines.length === 1 && split(lines[0]))) return null;
  return lines.flatMap((line) => {
    const parts = split(line);
    const word = (parts ? parts[1] : line).trim();
    const sayAs = (parts ? parts[2] : "").trim();
    return word === "" ? [] : [{ word, sayAs }];
  });
}

/**
 * A pasted list (`pastedEntries`) as the list takes it: each word and way
 * to say it cut at `longest` characters (code points, as Rust counts), with how many lines had no word
 * (`skipped`) and how many entries were cut (`cut`). Null as for
 * `pastedEntries`.
 */
export function pastedList(text: string, longest: number): { entries: Pronunciation[]; skipped: number; cut: number } | null {
  const entries = pastedEntries(text);
  if (!entries) return null;
  const lines = text.split(/\r?\n/).filter((line) => line.trim() !== "").length;
  const cut = entries.filter((entry) => charCount(entry.word) > longest || charCount(entry.sayAs) > longest).length;
  return {
    entries: entries.map((entry) => fitted(entry, longest)),
    skipped: lines - entries.length,
    cut,
  };
}

/** Whether a field of `entry` is at `longest` characters, so more typed there was not taken. */
export function atLimit(entry: Pronunciation, longest: number): boolean {
  return charCount(entry.word) >= longest || charCount(entry.sayAs) >= longest;
}

/** `entry` with its word and way to say it cut at `longest` characters (code points), as a pasted list is taken. */
export function fitted(entry: Pronunciation, longest: number): Pronunciation {
  return { word: firstChars(entry.word, longest), sayAs: firstChars(entry.sayAs, longest) };
}

/**
 * Whether a field may change from `before` to `after`: a change that makes
 * a field longer than `longest` characters (code points, as Rust counts
 * them) is not, but one that shortens a field already too long (an entry
 * from a file) is.
 */
export function fits(before: Pronunciation, after: Pronunciation, longest: number): boolean {
  const ok = (was: string, now: string) => charCount(now) <= longest || charCount(now) <= charCount(was);
  return ok(before.word, after.word) && ok(before.sayAs, after.sayAs);
}

/** Characters (code points) of `text`, as Rust's limits count them (`TextLimit::too_long`). */
function charCount(text: string): number {
  return [...text].length;
}

/** The first `n` characters (code points) of `text`, never half an emoji. */
function firstChars(text: string, n: number): string {
  return [...text].slice(0, n).join("");
}
