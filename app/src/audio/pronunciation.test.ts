import { describe, expect, it } from "vitest";
import type { Pronunciation } from "../types";
import { atLimit, fits, fitted, keyOf, occurrences, otherForms, pastedEntries, pastedList, pronounce } from "./pronunciation";

const entry = (word: string, sayAs: string): Pronunciation => ({ word, sayAs });

describe("pronounce", () => {
  const dictionary = [entry("Connery", "Koneri"), entry("Sean Connery", "Šón Koneri"), entry("Dvořák", "Dvoržák")];

  it("says a word of the list as written for it, whatever its case", () => {
    expect(pronounce("Kdo hrál s Connerym? Connery!", dictionary)).toBe("Kdo hrál s Connerym? Koneri!");
    expect(pronounce("CONNERY a connery", dictionary)).toBe("Koneri a Koneri");
  });

  it("finds only a whole word, not one inside another", () => {
    expect(pronounce("Conneryho film", dictionary)).toBe("Conneryho film");
    expect(pronounce("XConnery 2Connery Connery2", dictionary)).toBe("XConnery 2Connery Connery2");
    expect(pronounce("(Connery), „Connery“ a Connery.", dictionary)).toBe("(Koneri), „Koneri“ a Koneri.");
  });

  it("tells accents apart but not the case of an accented letter", () => {
    expect(pronounce("Dvorak a DVOŘÁK", dictionary)).toBe("Dvorak a Dvoržák");
    // A word composed differently (e + combining caron) is the same word.
    expect(pronounce("Dvořák", dictionary)).toBe("Dvoržák");
  });

  it("finds the longest entry first and replaces each place once", () => {
    expect(pronounce("Sean Connery, tedy Connery", dictionary)).toBe("Šón Koneri, tedy Koneri");
    expect(pronounce("Sean   Connery", dictionary)).toBe("Šón Koneri");
    // What an entry says is not looked up again.
    expect(pronounce("Bond", [entry("Bond", "Bond James"), entry("James", "Džejms")])).toBe("Bond James");
  });

  it("finds a phrase with signs in it as written", () => {
    expect(pronounce("Jazyk C++ a C#", [entry("C++", "cé plus plus"), entry("C#", "sí šárp")])).toBe("Jazyk cé plus plus a sí šárp");
  });

  it("changes nothing with an empty list or entries that say nothing yet", () => {
    expect(pronounce("Connery", [])).toBe("Connery");
    expect(pronounce("Connery", [entry("Connery", "  "), entry(" ", "nic")])).toBe("Connery");
    expect(pronounce("", dictionary)).toBe("");
  });

  it("takes the first of two entries for one word", () => {
    expect(pronounce("Goethe", [entry("Goethe", "Gété"), entry("goethe", "Góte")])).toBe("Gété");
  });
});

describe("occurrences", () => {
  it("finds a word written with other spaces, apostrophes, accents composed or case, among many found nowhere", () => {
    const missing = Array.from({ length: 150 }, (_, i) => entry(`Slovo${i}`, "x"));
    const dictionary = [...missing, entry("Sean Connery", "Šón"), entry("O'Neill", "Ounýl"), entry("Dvořák", "Dvoržák"), entry("NATO", "nato")];
    const texts = ["SEAN   CONNERY a Sean\tConnery", "O’Neill", "Dvor\u030Cák", "NATO, nato"];
    expect(occurrences(texts, dictionary).slice(150)).toEqual([2, 1, 1, 1]);
    expect(occurrences(texts, dictionary).slice(0, 150).every((n) => n === 0)).toBe(true);
  });

  it("counts each entry where pronounce finds it, the longest at a place", () => {
    const dictionary = [entry("Connery", "Koneri"), entry("Sean Connery", ""), entry("Conery", "Koneri")];
    expect(occurrences(["Sean Connery hrál Bonda.", "Connery, connery", "Conneryho"], dictionary)).toEqual([2, 1, 0]);
    expect(occurrences(["Connery"], [])).toEqual([]);
    expect(occurrences(["Connery"], [entry("", "Koneri")])).toEqual([0]);
  });
});

describe("otherForms", () => {
  it("finds the forms of a word that its entry does not", () => {
    expect(otherForms(["Film se Seanem", "Role Conneryho byla", "Connery"], "connery")).toEqual(["Conneryho"]);
    expect(otherForms(["Báseň od Goetha a Goethovi", "Goethe"], "Goethe")).toEqual(["Goetha", "Goethovi"]);
    expect(otherForms(["Connery"], "Connery")).toEqual([]);
    expect(otherForms(["Bacharach a Bachovi", "Olomouc a Ole", "nikdo"], "Bach")).toEqual(["Bachovi"]);
    expect(otherForms(["Olomouc", "nikdo"], "Ole")).toEqual([]);
    expect(otherForms(["nikdo a Nikeovi"], "Nike")).toEqual(["Nikeovi"]);
    expect(otherForms(["Praha"], "")).toEqual([]);
    // A phrase has none.
    expect(otherForms(["Sean Connery"], "Sean Connery")).toEqual([]);
  });
});

describe("matching", () => {
  it("finds a word with any apostrophe, and a sign after a number", () => {
    expect(pronounce("Rock’n’roll a rock'n'roll", [entry("rock'n'roll", "rokenrol")])).toBe("rokenrol a rokenrol");
    expect(pronounce("Ujel 5 km, má 50%", [entry("km", "kilometrů"), entry("%", "procent")])).toBe("Ujel 5 kilometrů, má 50procent");
    expect(pronounce("Bach2 a 12", [entry("2", "dva")])).toBe("Bach2 a 12");
  });

  it("finds a word of one letter or in capitals only as written", () => {
    expect(pronounce("A a B a Áčko", [entry("A", "Á")])).toBe("A a B a Áčko");
    expect(pronounce("Odpověď A. A co B?", [entry("A", "Á")])).toBe("Odpověď Á. A co B?");
    expect(pronounce("NATO a Nato", [entry("NATO", "Nato")])).toBe("Nato a Nato");
    expect(pronounce("goethe a GOETHE", [entry("Goethe", "Géte")])).toBe("Géte a Géte");
  });

  it("finds a phrase across a next-line mark (U+0085) as its key counts it a space, both ways", () => {
    expect(keyOf("Sean\u0085Connery")).toBe(keyOf("Sean Connery"));
    expect(pronounce("Hrál Sean\u0085Connery.", [entry("Sean Connery", "Šón Koneri")])).toBe("Hrál Šón Koneri.");
    expect(pronounce("Hrál Sean Connery.", [entry("Sean\u0085Connery", "Šón Koneri")])).toBe("Hrál Šón Koneri.");
  });
});

describe("pastedEntries", () => {
  it("reads a pasted list a line an entry, by tab, ' = ' or ';'", () => {
    expect(pastedEntries("Connery\tKoneri\r\nGoethe = Géte\nBach;Bach\n\n  \tnic")).toEqual([entry("Connery", "Koneri"), entry("Goethe", "Géte"), entry("Bach", "Bach")]);
    expect(pastedEntries("Connery\nGoethe")).toEqual([entry("Connery", ""), entry("Goethe", "")]);
    expect(pastedEntries("Connery\tKoneri")).toEqual([entry("Connery", "Koneri")]);
  });

  it("leaves a single word to be typed", () => {
    expect(pastedEntries("Sean Connery")).toBeNull();
    expect(pastedEntries("a-b")).toBeNull();
  });
});

describe("pastedList", () => {
  it("cuts long words to the field's limit and counts lines with no word", () => {
    const long = "x".repeat(90);
    expect(pastedList(`Connery\tKoneri\n\tnic\n${long}\tdlouhé\n = jen čtení`, 80)).toEqual({
      entries: [entry("Connery", "Koneri"), entry("x".repeat(80), "dlouhé")],
      skipped: 2,
      cut: 1,
    });
    expect(pastedList("Sean Connery", 80)).toBeNull();
    // Cut by characters, never inside an emoji.
    const emoji = "😀".repeat(81);
    expect(pastedList(`${emoji}\tx\ny\tz`, 80)?.entries[0].word).toBe("😀".repeat(80));
  });

  it("tells a field at its limit", () => {
    expect(atLimit(entry("x".repeat(80), ""), 80)).toBe(true);
    expect(atLimit(entry("Connery", "x".repeat(80)), 80)).toBe(true);
    expect(atLimit(entry("x".repeat(79), "Koneri"), 80)).toBe(false);
    expect(atLimit(entry("😀".repeat(79), "Koneri"), 80)).toBe(false);
    expect(fitted(entry("😀".repeat(81), "Koneri"), 80)).toEqual(entry("😀".repeat(80), "Koneri"));
    expect(fits(entry("", ""), entry("😀".repeat(80), "Koneri"), 80)).toBe(true);
    expect(fits(entry("Connery", "x".repeat(80)), entry("Connery", "x".repeat(81)), 80)).toBe(false);
    // An entry already too long (from a file) can be shortened, and its other field edited.
    expect(fits(entry("x".repeat(90), ""), entry("x".repeat(89), ""), 80)).toBe(true);
    expect(fits(entry("x".repeat(90), ""), entry("x".repeat(90), "y"), 80)).toBe(true);
  });
});

describe("signs in an entry", () => {
  it("finds a word with any sign in it, and never throws", () => {
    for (const sign of [..."-/'’.()[]+?*&\"!#$%,:;<=>@\\^_`{|}~"]) {
      const word = `Jean${sign}Luc`;
      expect(() => pronounce(`Hraje ${word} a Jean Luc.`, [entry(word, "Žan Lik")])).not.toThrow();
      expect(pronounce(`Hraje ${word}.`, [entry(word, "Žan Lik")])).toBe(sign === "." ? "Hraje Žan Lik." : `Hraje Žan Lik.`);
      expect(() => otherForms([`${word}ovi`], word)).not.toThrow();
    }
    expect(pronounce("Saint-Saëns a Rolls-Royce", [entry("Saint-Saëns", "Sen Sans"), entry("Rolls-Royce", "Rols Rojs")])).toBe("Sen Sans a Rols Rojs");
  });
});

describe("keyOf", () => {
  it("compares two words as quiz-core's Pronunciation::key does", async () => {
    const { default: cases } = (await import("./pronunciation-keys.json")) as { default: { a: string; b: string; same: boolean; keyA: string; keyB: string }[] };
    expect(cases.length).toBeGreaterThan(5);
    for (const { a, b, same, keyA, keyB } of cases) {
      expect(keyOf(a) === keyOf(b), `${a} / ${b}`).toBe(same);
      // The very keys Rust's `Pronunciation::key` gives (quiz-core reads the same file).
      expect([keyOf(a), keyOf(b)]).toEqual([keyA, keyB]);
    }
  });

  it("reads an entry 'A' as the letter but where it starts a sentence before a word", () => {
    expect(pronounce("Vitamin A obsahuje. A co B?\nVitamin A\nobsahuje", [entry("A", "Á")])).toBe("Vitamin Á obsahuje. A co B?\nVitamin Á\nobsahuje");
  });
});
