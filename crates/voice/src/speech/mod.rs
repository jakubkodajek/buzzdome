//! Writes a question's text the way it is said, before the voice model
//! reads it: numbers, dates, times, ordinals, Roman numerals, units and
//! abbreviations become words of the quiz's language. The model reads
//! digits and symbols on its own only in part (it said "1945" as "de roce
//! 45" and "-5 °C" as "pět doce" in our test, `docs/design.md` 1.8), so
//! the app writes them out. What these rules get wrong, a question's
//! "read as" text says instead (`quiz_core::Question::read_as`).
//!
//! Czech has cases and genders that rules alone cannot always tell: a
//! number takes the gender of the unit after it, an ordinal the ending of
//! the word after it, and everything is in the nominative but for the day
//! and month of a date.

mod counted;
use counted::Case;
mod czech;
mod english;

use quiz_core::QuizLanguage;

/// The grammatical gender a Czech number or ordinal agrees with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Gender {
    Masculine,
    Feminine,
    Neuter,
}

/// The case and gender of a Czech ordinal: "druhá světová válka", "do
/// druhé světové války", "po druhé světové válce"; a date's day and
/// month are in the masculine genitive ("prvního ledna").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Form {
    Nominative(Gender),
    Genitive(Gender),
    Locative(Gender),
    /// "s druhým místem", "před druhou světovou válkou"; a feminine
    /// accusative ends the same ("za druhou světovou válku").
    Instrumental(Gender),
    /// The plural of "léta": "devadesátá léta", "devadesátých let" (and
    /// "v devadesátých letech"), "s devadesátými lety".
    PluralNominative,
    PluralGenitive,
    PluralInstrumental,
}

impl Form {
    const DATE: Form = Form::Genitive(Gender::Masculine);
}


/// Czech nouns after which an ordinal is in the genitive too: "v druhé
/// polovině devatenáctého století", "na přelomu osmnáctého a devatenáctého
/// století".
const CZECH_GENITIVE_NOUNS: &[&str] = &[
    "polovina", "poloviny", "polovině", "polovinu", "polovinou", "konec", "konce", "konci", "koncem", "začátek", "začátku", "začátkem", "počátek",
    "počátku", "počátkem", "přelom", "přelomu", "přelomem", "průběhu", "let", "letech", "léta", "lety", "letům", "umělec", "umělce", "umělci", "vítěz",
    "vítěze", "vítězem", "vítězi", "autor", "autora", "autorem", "autorovi", "účastník", "účastníka", "hrdina", "hrdinu", "rekord", "dějiny", "dějinách",
    "dějin", "historie", "historii", "události", "osobnost", "osobnosti", "malíř", "malíře", "malířem", "spisovatel", "spisovatele", "skladatel",
    "skladatele", "básník", "básníka", "hráč", "hráče", "hráčem", "diabetes", "výročí", "mistr", "mistra", "mistrem", "šampion", "šampiona",
];

/// A month in the genitive, after a day: "1. máje" is "prvního máje".
const CZECH_MONTHS_GENITIVE: &[&str] =
    &["ledna", "února", "března", "dubna", "května", "máje", "června", "července", "srpna", "září", "října", "listopadu", "prosince"];

/// Czech nouns that end as a feminine one does in the locative or
/// genitive, but are not: "ve druhém kole", "do třetího dne".
const CZECH_NOT_FEMININE: &[&str] = &["místě", "kole", "díle", "roce", "patře", "poločase", "zápase", "pokuse", "měsíci", "stupni", "dni", "dne", "pořadí", "turnaji"];

/// Czech words before "sv." that are no noun it belongs to: "Kdo byl sv.
/// Václav?", "sv. Anežka a sv. Václav".
const CZECH_NOT_NOUNS: &[&str] = &[
    "a", "i", "nebo", "ale", "je", "byl", "byla", "bylo", "jsou", "byli", "to", "jako", "kde", "kdo", "co", "že", "než", "jak", "který", "která", "se",
    "zvaný", "zvaná",
];

/// Czech feminine nouns whose ending does not show it ("druhá část").
const CZECH_FEMININE: &[&str] = &["část", "noc", "píseň", "báseň", "věc", "loď", "řeč", "kost", "daň", "moc", "myš", "zeď", "tvář", "obec", "čtvrť", "paměť", "síť", "smrt"];

/// Words that join two ordinals that agree with the same noun: "v
/// osmnáctém a devatenáctém století".
const CZECH_JOINS: &[&str] = &["a", "až", "nebo", "i", "či", "-", "–"];

/// Queens' names, so that "Alžběta II." is "druhá" and "Karla IV." is
/// "čtvrtého" (a king's name ending in "a" is in the genitive).
const CZECH_QUEENS: &[&str] = &[
    "Alžběta", "Kateřina", "Marie", "Anna", "Viktorie", "Isabela", "Markéta", "Eliška", "Ludmila", "Kristýna", "Johana", "Žofie", "Blanka", "Terezie",
];

/// Czech words before a phone number, lowercased: after one of them, with
/// "na" between ("Volejte na +420 …"), or with no word before, a "+"
/// number's groups are read apart ("Tel. +420 777 123 456"); after any
/// other word they are one signed amount ("Rozdíl je +1 234 567").
const CZECH_PHONE_WORDS: &[&str] = &[
    "tel", "telefon", "telefonu", "telefonem", "mobil", "mobilu", "mobilem", "fax", "faxu", "faxem", "volejte", "zavolejte", "volat", "zavolat", "kontakt", "infolinka", "infolinku",
    "infolinky", "infolince", "linka", "linku", "linky", "lince",
];

/// Words for a number, lowercased, which name a phone number only after a
/// phone word or one of `CZECH_PHONE_KINDS` ("telefonní číslo", "Tel. č.");
/// alone they name any number ("Číslo +1 234 567 je velké").
const CZECH_NUMBER_WORDS: &[&str] = &["číslo", "čísla", "čísle", "číslem", "č"];

/// Words that make a number a phone's: "telefonní číslo +420 …".
const CZECH_PHONE_KINDS: &[&str] = &["telefonní", "telefonního", "telefonním", "mobilní", "mobilního", "mobilním", "faxové", "faxového", "kontaktní", "kontaktního", "kontaktním"];

/// Words that join a second phone number to one read apart: "+420 … nebo +420 …".
const CZECH_PHONE_JOINS: &[&str] = &["nebo", "či", "a"];

/// Czech words after which a Roman numeral is a number: "Epizoda IV" is
/// "epizoda čtyři".
const CZECH_COUNTED: &[&str] = &["Epizoda", "Díl", "Část", "Kapitola", "Řada", "Série", "Kolo", "Ročník", "Apollo", "Rocky", "Fantasy", "Impossible", "Žalm", "Bowl", "Saturn"];

/// Kings' names in the genitive ("Karla IV." is "čtvrtého"); any other
/// name in "-a" is a woman's or a thing's ("Hlava XXII.").
const CZECH_KINGS_GENITIVE: &[&str] = &[
    "Karla", "Václava", "Ludvíka", "Jindřicha", "Přemysla", "Otakara", "Leopolda", "Josefa", "Františka", "Ferdinanda", "Rudolfa", "Zikmunda",
    "Vladislava", "Filipa", "Fridricha", "Viléma", "Jana", "Lva", "Pia", "Benedikta", "Klementa", "Pavla", "Alexandra", "Petra", "Ivana", "Eduarda",
    "Edwarda", "Jakuba", "Bořivoje", "Boleslava", "Vratislava", "Soběslava", "Albrechta", "Maxmiliána", "Ramesse", "Mikuláše", "Matyáše", "Řehoře",
    "Inocence", "Bonifáce", "Jiřího", "Konstantina", "Oty", "Richarda", "Roberta", "Gustava", "Kristiána", "Haralda", "Olafa", "Urbana", "Sixta",
    "Napoleona", "Břetislava", "Julia", "Alfonsa", "Spytihněva", "Jaroslava", "Kazimíra", "Štěpána", "Oldřicha", "Vladimíra", "Mehmeda", "Sulejmana",
    "Ptolemaia", "Amenhotepa", "Thutmose", "Lothara", "Ondřeje", "Bély", "Celestýna",
];

/// Small words inside a name after an initial ("L. van Beethoven").
const NAME_PARTICLES: &[&str] = &["van", "von", "de", "da", "di", "du", "der", "den", "la", "le", "del"];

/// Whether a Roman numeral after `word` is a number it counts ("Kapitola
/// XL", "kapitola XL.", "Super Bowl LVII").
fn is_czech_counted(word: &str) -> bool {
    CZECH_COUNTED.iter().any(|counted| counted.to_lowercase() == word.to_lowercase())
}

/// Nouns a number names rather than counts ("Otázka 1 zní", "Tým 2 vede").
const CZECH_LABELS: &[&str] = &[
    "otázka", "otázky", "otázce", "otázku", "odpověď", "odpovědi", "kolo", "kola", "kole", "tým", "týmu", "týmem", "skupina", "skupiny", "skupině", "číslo",
    "čísla", "kapitola", "kapitoly", "strana", "straně", "stranu", "díl", "dílu", "část", "části", "série", "epizoda", "varianta", "hra", "hry", "stůl",
    "stolu", "level", "úroveň", "verze", "sezóna", "sezona", "snímek", "snímku", "hráč", "hráče", "bod", "příklad", "úkol", "úkolu", "typ", "typu",
    "číslem", "čísle", "číslu",
];

/// Words after a capital letter that is also a Czech word ("A", "V", "S")
/// that show it names the letter: "A jako Adam", "Typ V nebo W", "Kolo S je".
const LETTER_FOLLOWERS: &[&str] = &["jako", "nebo", "či", "a", "i", "je", "jsou", "byl", "byla", "bylo", "má", "mají", "znamená", "značí", "označuje", "platí", "až", "ani"];

/// Small words a capital letter labels ("vitamín C", "plán B", "velké A"):
/// a dot after the letter there ends a sentence.
const LABELLED_BY_A_LETTER: &[&str] = &["vitamín", "vitamin", "vitamínu", "plán", "tým", "týmu", "velké", "malé", "písmene", "hepatitida", "známka", "nota", "tón", "tónina", "chromozom", "metro", "lince", "linka"];

/// Words before two letters with a dash that make them a pair, not a range
/// ("Zápas A - B", "osa X - Y", "vazba C-H").
const PAIRED_BY: &[&str] = &["zápas", "zápasu", "utkání", "duel", "vazba", "vazby", "vazbu", "osa", "osy", "osu", "graf", "grafu", "souřadnice", "mezi", "spoj", "spojení", "trasa", "trasy", "linka", "lince"];

/// The order of a Czech capital letter in the alphabet, for letter ranges.
fn letter_rank(c: char) -> usize {
    "AÁBCČDĎEÉĚFGHIÍJKLMNŇOÓPQRŘSŠTŤUÚŮVWXYÝZŽ".chars().position(|letter| letter == c).unwrap_or(0)
}

/// Words after a capital "A" or "I" that show it is the conjunction ("tenis
/// A tak podobně", "I to se počítá").
const AFTER_THE_CONJUNCTION: &[&str] = &[
    "tak", "to", "pak", "proto", "také", "taky", "přece", "ještě", "už", "co", "kdo", "když", "jak", "proč", "tedy", "potom", "zase", "navíc", "hlavně", "právě", "ten", "ta", "ty", "ti",
];

/// Words after which a capital letter and a dot end a sentence ("Správně
/// C. Další"); elsewhere, as after "je", the dot is an initial's ("Kdo je
/// J. Lennon?").
const ENDS_ON_A_LETTER: &[&str] = &["písmeno", "písmenem", "odpověď", "správně", "zní", "varianta", "možnost", "řada", "linka", "lince", "metro", "známka"];

/// Club prefixes after an ordinal: "1. FC" is "první FC".
const CZECH_CLUBS: &[&str] = &["FC", "FK", "SK", "SC", "AC", "BK", "HC", "TJ", "MFK", "SFC"];

/// Capital words that are spelled out though they have a vowel.
const CZECH_SPELLED: &[&str] = &["DNA", "RNA", "ODS", "HIV", "USA", "OSN", "EU"];

/// Abbreviations with a vowel that text in capitals keeps in capitals
/// (besides those spelled and those with no vowel).
const KEPT_IN_CAPITALS: &[&str] = &["NSDAP", "FBI", "CIA", "NATO", "UNESCO", "UEFA", "FIFA", "NASA", "WWI", "WWII", "ABBA", "IKEA", "OPEC", "UNICEF", "ISBN"];

/// Common words of two letters that text in capitals reads as words; any
/// other such word stays in capitals, as an abbreviation ("THE UK", "IQ A
/// EQ"), as it was written.
const SHORT_WORDS: &[&str] = &[
    // English
    "AN", "AS", "AT", "BE", "BY", "DO", "GO", "HE", "IF", "IN", "IS", "IT", "ME", "MY", "NO", "OF", "OH", "ON", "OR", "SO", "TO", "UP", "WE",
    // Czech
    "AŽ", "AŤ", "ČI", "CO", "DO", "HO", "JÁ", "JE", "JÍ", "JI", "KE", "KO", "LI", "MÁ", "MĚ", "MÉ", "MI", "MU", "MY", "NA", "NE", "NÍ", "OB", "OD", "ON",
    "PO", "SE", "SI", "TA", "TÉ", "TĚ", "TI", "TO", "TU", "TY", "UŽ", "VE", "VY", "ZA", "ZE", "ÚL", "ŽE", "KU", "JO",
    // English
    "HI", "OX",
];

/// The `SHORT_WORDS` that are no Czech words: Czech text keeps them in
/// capitals ("IT", "IS").
const ENGLISH_ONLY_SHORT_WORDS: &[&str] = &["AN", "AS", "AT", "BE", "GO", "HE", "IF", "IN", "IS", "IT", "ME", "OF", "OR", "SO", "UP", "WE", "HI", "OX", "OH"];

/// Abbreviations of three letters with a vowel that text in capitals
/// keeps in capitals ("BBC OR ITV?", "THE CEO OF IBM").
const SHORT_ABBREVIATIONS: &[&str] = &[
    "ITV", "RAF", "CEO", "CFO", "CTO", "ESA", "UFO", "ČEZ", "IČO", "USB", "IBM", "SAS", "ČSOB", "ČSA", "ČSÚ", "NKÚ", "ÚOHS", "ČVUT", "VUT", "VŠE", "FAMU",
    "DAMU", "AMU", "MUNI", "NBA", "UFC", "ATP", "WTA", "IOC", "OECD", "MMA", "HBO", "ABC", "AOL", "IMDB", "EMI", "UPS", "HDMI", "ADHD", "AIDS", "ISO",
    "EET", "ČEPS", "SAAB", "OSA", "EHF", "IIHF", "UEFA", "UNO", "EKG", "EEG", "ICQ", "SUV", "API", "URL", "ZOH", "SOS", "ATM", "USSR", "UAE", "VIP",
    "NCAA", "WWE", "ESPN", "NYC", "UCLA", "MIT", "UTC",
    // BF525: more that read as words if lower-cased.
    "NSA", "MRI", "DIY", "IRS", "DMV", "LOH", "EPA", "FAQ", "IOU", "ASAP", "NOAA", "OSVČ", "DIČ", "AMD", "UNHCR", "UNEP", "IAEA", "FIA", "FIS", "FIBA",
    "FIVB", "ISU", "IBU", "UCI", "AFC", "EFL", "IPO", "DUI", "AMC", "ADAC", "NASCAR", "MOMA", "SUSE", "OPEC",
];


/// How many of a unit there are, which picks its word: one, two to four
/// (Czech has a form of its own for them), more, or a decimal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Count {
    One,
    Few,
    Many,
    Fraction,
}

impl Count {
    fn of(n: u64) -> Count {
        match n {
            1 => Count::One,
            2..=4 => Count::Few,
            _ => Count::Many,
        }
    }
}

/// A unit or currency written after a number (or a currency before it):
/// its Czech gender and words by `Count`, and its English words.
struct Unit {
    symbol: &'static str,
    gender: Gender,
    czech: [&'static str; 4],
    english: [&'static str; 2],
    /// Written before the number too ("$5").
    prefix: bool,
    /// Money: "3,50 Kč" is "tři koruny padesát".
    money: bool,
}

const fn unit(symbol: &'static str, gender: Gender, czech: [&'static str; 4], english: [&'static str; 2]) -> Unit {
    Unit { symbol, gender, czech, english, prefix: false, money: false }
}

const fn money(symbol: &'static str, gender: Gender, czech: [&'static str; 4], english: [&'static str; 2]) -> Unit {
    Unit { symbol, gender, czech, english, prefix: false, money: true }
}

const fn currency(symbol: &'static str, gender: Gender, czech: [&'static str; 4], english: [&'static str; 2]) -> Unit {
    Unit { symbol, gender, czech, english, prefix: true, money: true }
}

use Gender::{Feminine as F, Masculine as M, Neuter as N};

/// The units, a longer symbol before one it starts with.
const UNITS: &[Unit] = &[
    unit("km/h", M, ["kilometr za hodinu", "kilometry za hodinu", "kilometrů za hodinu", "kilometru za hodinu"], ["kilometre per hour", "kilometres per hour"]),
    unit("km²", M, ["čtvereční kilometr", "čtvereční kilometry", "čtverečních kilometrů", "čtverečního kilometru"], ["square kilometre", "square kilometres"]),
    unit("km2", M, ["čtvereční kilometr", "čtvereční kilometry", "čtverečních kilometrů", "čtverečního kilometru"], ["square kilometre", "square kilometres"]),
    unit("m/s", M, ["metr za sekundu", "metry za sekundu", "metrů za sekundu", "metru za sekundu"], ["metre per second", "metres per second"]),
    unit("m²", M, ["čtvereční metr", "čtvereční metry", "čtverečních metrů", "čtverečního metru"], ["square metre", "square metres"]),
    unit("m2", M, ["čtvereční metr", "čtvereční metry", "čtverečních metrů", "čtverečního metru"], ["square metre", "square metres"]),
    unit("m³", M, ["krychlový metr", "krychlové metry", "krychlových metrů", "krychlového metru"], ["cubic metre", "cubic metres"]),
    unit("m3", M, ["krychlový metr", "krychlové metry", "krychlových metrů", "krychlového metru"], ["cubic metre", "cubic metres"]),
    unit("cm²", M, ["čtvereční centimetr", "čtvereční centimetry", "čtverečních centimetrů", "čtverečního centimetru"], ["square centimetre", "square centimetres"]),
    unit("cm2", M, ["čtvereční centimetr", "čtvereční centimetry", "čtverečních centimetrů", "čtverečního centimetru"], ["square centimetre", "square centimetres"]),
    unit("°C", M, ["stupeň Celsia", "stupně Celsia", "stupňů Celsia", "stupně Celsia"], ["degree Celsius", "degrees Celsius"]),
    unit("°F", M, ["stupeň Fahrenheita", "stupně Fahrenheita", "stupňů Fahrenheita", "stupně Fahrenheita"], ["degree Fahrenheit", "degrees Fahrenheit"]),
    unit("°", M, ["stupeň", "stupně", "stupňů", "stupně"], ["degree", "degrees"]),
    unit("%", N, ["procento", "procenta", "procent", "procenta"], ["percent", "percent"]),
    unit("mph", F, ["míle za hodinu", "míle za hodinu", "mil za hodinu", "míle za hodinu"], ["mile per hour", "miles per hour"]),
    unit("km", M, ["kilometr", "kilometry", "kilometrů", "kilometru"], ["kilometre", "kilometres"]),
    unit("cm", M, ["centimetr", "centimetry", "centimetrů", "centimetru"], ["centimetre", "centimetres"]),
    unit("mm", M, ["milimetr", "milimetry", "milimetrů", "milimetru"], ["millimetre", "millimetres"]),
    unit("min", F, ["minuta", "minuty", "minut", "minuty"], ["minute", "minutes"]),
    unit("mg", M, ["miligram", "miligramy", "miligramů", "miligramu"], ["milligram", "milligrams"]),
    unit("ml", M, ["mililitr", "mililitry", "mililitrů", "mililitru"], ["millilitre", "millilitres"]),
    unit("kg", M, ["kilogram", "kilogramy", "kilogramů", "kilogramu"], ["kilogram", "kilograms"]),
    unit("kW", M, ["kilowatt", "kilowatty", "kilowattů", "kilowattu"], ["kilowatt", "kilowatts"]),
    unit("dkg", M, ["dekagram", "dekagramy", "dekagramů", "dekagramu"], ["decagram", "decagrams"]),
    unit("dl", M, ["decilitr", "decilitry", "decilitrů", "decilitru"], ["decilitre", "decilitres"]),
    unit("GB", M, ["gigabajt", "gigabajty", "gigabajtů", "gigabajtu"], ["gigabyte", "gigabytes"]),
    unit("MB", M, ["megabajt", "megabajty", "megabajtů", "megabajtu"], ["megabyte", "megabytes"]),
    unit("Hz", M, ["hertz", "hertzy", "hertzů", "hertzu"], ["hertz", "hertz"]),
    unit("ha", M, ["hektar", "hektary", "hektarů", "hektaru"], ["hectare", "hectares"]),
    unit("hod.", F, ["hodina", "hodiny", "hodin", "hodiny"], ["hour", "hours"]),
    unit("sek.", F, ["sekunda", "sekundy", "sekund", "sekundy"], ["second", "seconds"]),
    unit("m", M, ["metr", "metry", "metrů", "metru"], ["metre", "metres"]),
    unit("g", M, ["gram", "gramy", "gramů", "gramu"], ["gram", "grams"]),
    unit("l", M, ["litr", "litry", "litrů", "litru"], ["litre", "litres"]),
    unit("t", F, ["tuna", "tuny", "tun", "tuny"], ["tonne", "tonnes"]),
    unit("h", F, ["hodina", "hodiny", "hodin", "hodiny"], ["hour", "hours"]),
    unit("s", F, ["sekunda", "sekundy", "sekund", "sekundy"], ["second", "seconds"]),
    unit("W", M, ["watt", "watty", "wattů", "wattu"], ["watt", "watts"]),
    unit("V", M, ["volt", "volty", "voltů", "voltu"], ["volt", "volts"]),
    unit("ft", F, ["stopa", "stopy", "stop", "stopy"], ["foot", "feet"]),
    unit("in.", M, ["palec", "palce", "palců", "palce"], ["inch", "inches"]),
    unit("lbs", F, ["libra", "libry", "liber", "libry"], ["pound", "pounds"]),
    unit("lb", F, ["libra", "libry", "liber", "libry"], ["pound", "pounds"]),
    unit("oz", F, ["unce", "unce", "uncí", "unce"], ["ounce", "ounces"]),
    unit("mi", F, ["míle", "míle", "mil", "míle"], ["mile", "miles"]),
    unit("yd", M, ["yard", "yardy", "yardů", "yardu"], ["yard", "yards"]),
    unit("tis.", M, ["tisíc", "tisíce", "tisíc", "tisíce"], ["thousand", "thousand"]),
    unit("mil.", M, ["milion", "miliony", "milionů", "milionu"], ["million", "million"]),
    unit("mld.", F, ["miliarda", "miliardy", "miliard", "miliardy"], ["billion", "billion"]),
    money("Kč", F, ["koruna", "koruny", "korun", "koruny"], ["Czech crown", "Czech crowns"]),
    money("CZK", F, ["koruna", "koruny", "korun", "koruny"], ["Czech crown", "Czech crowns"]),
    money("EUR", N, ["euro", "eura", "eur", "eura"], ["euro", "euros"]),
    money("USD", M, ["dolar", "dolary", "dolarů", "dolaru"], ["dollar", "dollars"]),
    money("GBP", F, ["libra", "libry", "liber", "libry"], ["pound", "pounds"]),
    currency("€", N, ["euro", "eura", "eur", "eura"], ["euro", "euros"]),
    currency("$", M, ["dolar", "dolary", "dolarů", "dolaru"], ["dollar", "dollars"]),
    currency("£", F, ["libra", "libry", "liber", "libry"], ["pound", "pounds"]),
];

/// Units that are also words ("s" is "with"): one only when no word comes
/// after it ("za 5 s." but "v roce 1989 s Václavem").
const AMBIGUOUS_UNITS: &[&str] = &["s", "V", "ha", "mi"];

/// Units read only when asked for after "kolik" ("Kolik A teče?"): after a
/// number a capital "A" more often names a class or a group ("5 A").
const ASKED_UNITS: &[Unit] = &[unit("A", M, ["ampér", "ampéry", "ampérů", "ampéru"], ["ampere", "amperes"])];

/// Units that count other units: "5 mil. Kč".
const SCALES: &[&str] = &["tis.", "mil.", "mld."];

/// English words that count other units: "$1 million".
const ENGLISH_SCALES: &[&str] = &["thousand", "million", "billion", "trillion"];

/// A common fraction, as a sign or as written with a slash, and its words
/// alone and after a whole number ("2½" is "dva a půl").
struct Fraction {
    sign: char,
    written: &'static str,
    czech: [&'static str; 2],
    english: [&'static str; 2],
}

const FRACTIONS: &[Fraction] = &[
    Fraction { sign: '½', written: "1/2", czech: ["půl", "a půl"], english: ["a half", "and a half"] },
    Fraction { sign: '⅓', written: "1/3", czech: ["jedna třetina", "a jedna třetina"], english: ["a third", "and a third"] },
    Fraction { sign: '¼', written: "1/4", czech: ["jedna čtvrtina", "a jedna čtvrtina"], english: ["a quarter", "and a quarter"] },
    Fraction { sign: '¾', written: "3/4", czech: ["tři čtvrtiny", "a tři čtvrtiny"], english: ["three quarters", "and three quarters"] },
];

/// An abbreviation and what it stands for.
struct Abbreviation {
    short: &'static str,
    long: &'static str,
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Its dot also ends a sentence when the next one starts after it.
    Plain,
    /// Said inside a sentence ("např.", "e.g."): its dot never ends one.
    Inner,
    /// Only before a number ("r. 1945" is "roku", "obr. 3" is "obrázek").
    BeforeNumber,
    /// "nám.": only after "na" or a name in "-é" ("Václavské nám."), or
    /// first before a name ("Nám. Míru"): "patří nám." is a word.
    Square,
    /// Only after a name ("Brueghel st." is "starší"); its dot ends a
    /// sentence as a plain one's does.
    AfterName,
    /// A stem that takes the ending of the word after it ("tzv. válka" is
    /// "takzvaná válka").
    Gendered,
    /// "sv.": a stem before a saint's name, which after another word is in
    /// the genitive ("katedrála sv. Víta" is "svatého Víta").
    Saint,
    /// A title before a name, never the end of a sentence.
    Title,
    /// "St." after a name ("Main St.", "Broad St. Station"), which first
    /// or after "Mount" is "Saint".
    Street,
    /// Only after an ordinal ("3. tis." is "třetí tisíciletí"); after a
    /// number it is a unit ("5 tis. lidí").
    AfterOrdinal,
}

const fn abbr(short: &'static str, long: &'static str) -> Abbreviation {
    Abbreviation { short, long, kind: Kind::Plain }
}

const fn inner(short: &'static str, long: &'static str) -> Abbreviation {
    Abbreviation { short, long, kind: Kind::Inner }
}

const fn title(short: &'static str, long: &'static str) -> Abbreviation {
    Abbreviation { short, long, kind: Kind::Title }
}

/// The abbreviations, a longer one before one it starts with.
const CZECH_ABBREVIATIONS: &[Abbreviation] = &[
    abbr("př. n. l.", "před naším letopočtem"),
    abbr("př.n.l.", "před naším letopočtem"),
    abbr("n. l.", "našeho letopočtu"),
    abbr("n.l.", "našeho letopočtu"),
    abbr("př. Kr.", "před Kristem"),
    abbr("po Kr.", "po Kristu"),
    inner("např.", "například"),
    Abbreviation { short: "tzv.", long: "takzvan", kind: Kind::Gendered },
    Abbreviation { short: "c. k.", long: "císařsko-královsk", kind: Kind::Gendered },
    Abbreviation { short: "sv.", long: "svat", kind: Kind::Saint },
    abbr("atd.", "a tak dále"),
    abbr("apod.", "a podobně"),
    abbr("atp.", "a tak podobně"),
    abbr("aj.", "a jiné"),
    inner("tj.", "to jest"),
    inner("tzn.", "to znamená"),
    inner("mj.", "mimo jiné"),
    inner("resp.", "respektive"),
    inner("popř.", "popřípadě"),
    abbr("cca", "cirka"),
    inner("č. p.", "číslo popisné"),
    inner("č.", "číslo"),
    inner("str.", "strana"),
    Abbreviation { short: "obr.", long: "obrázek", kind: Kind::BeforeNumber },
    abbr("stol.", "století"),
    Abbreviation { short: "tis.", long: "tisíciletí", kind: Kind::AfterOrdinal },
    Abbreviation { short: "pol.", long: "polovin", kind: Kind::AfterOrdinal },
    Abbreviation { short: "r.", long: "roku", kind: Kind::BeforeNumber },
    abbr("m n. m.", "metrů nad mořem"),
    inner("hl. m.", "hlavní město"),
    inner("ul.", "ulice"),
    Abbreviation { short: "nám.", long: "náměstí", kind: Kind::Square },
    inner("vs.", "versus"),
    Abbreviation { short: "st.", long: "starší", kind: Kind::AfterName },
    Abbreviation { short: "ml.", long: "mladší", kind: Kind::AfterName },
    title("MUDr.", "doktor"),
    title("JUDr.", "doktor"),
    title("PhDr.", "doktor"),
    title("RNDr.", "doktor"),
    title("Dr.", "doktor"),
    title("Mgr.", "magistr"),
    title("Ing.", "inženýr"),
    title("prof.", "profesor"),
    title("doc.", "docent"),
    title("Bc.", "bakalář"),
];

const ENGLISH_ABBREVIATIONS: &[Abbreviation] = &[
    inner("e.g.", "for example"),
    inner("i.e.", "that is"),
    abbr("etc.", "et cetera"),
    inner("vs.", "versus"),
    inner("approx.", "approximately"),
    Abbreviation { short: "No.", long: "number", kind: Kind::BeforeNumber },
    title("Mr.", "Mister"),
    title("Mrs.", "Missus"),
    title("Ms.", "Miz"),
    Abbreviation { short: "Jr.", long: "Junior", kind: Kind::AfterName },
    Abbreviation { short: "Dr.", long: "Drive", kind: Kind::Street },
    title("Dr.", "Doctor"),
    title("Prof.", "Professor"),
    title("Mt.", "Mount"),
    Abbreviation { short: "St.", long: "Street", kind: Kind::Street },
    title("St.", "Saint"),
];

/// The Czech month names in the genitive, as a date's month is written.
const CZECH_MONTHS: [&str; 12] = ["ledna", "února", "března", "dubna", "května", "června", "července", "srpna", "září", "října", "listopadu", "prosince"];

const ENGLISH_MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// Words that tell a score follows ("skončil 3:2", "vyhráli 112–108",
/// "won 3-1"), as written: a closed list, so "setkání" or "výsledky let"
/// stay ranges.
const SCORE_WORDS: &[&str] = &[
    "skončil", "skončila", "skončilo", "skončili", "skončily", "končí", "skončí", "vyhrál", "vyhrála", "vyhrálo", "vyhráli", "vyhrály", "vyhraje",
    "vyhrají", "vyhrává", "vyhrávají", "prohrál", "prohrála", "prohrálo", "prohráli", "prohrály", "prohraje", "prohrává", "porazil", "porazila",
    "porazilo", "porazili", "porazily", "porazí", "remizoval", "remizovala", "remizovali", "remíza", "remíze", "remízou", "výhra", "výhrou", "výhře",
    "prohra", "prohrou", "penalty", "výsledek", "výsledkem", "skóre", "skórem", "zápas", "zápase", "utkání",
    "set", "setu", "sety", "setech", "won", "wins", "win", "lost", "lose", "loses", "beat", "beats", "score", "scored", "final", "defeated", "drew",
    "vyhrával", "vyhrávala", "vyhrávalo", "vyhrávali", "prohrával", "prohrávala", "prohrávalo", "prohrávali", "prohrávají", "remízu", "remízy",
    "výsledku", "zvítězil", "zvítězila", "zvítězilo", "zvítězili", "porážka", "porážkou", "porážce", "ended", "scoreline", "draw", "drawn",
];

/// Male saints' names in the genitive or accusative, which end in "-a"
/// like a female saint's name: "zavraždil sv. Václava", "Karneval sv.
/// Marka" are "svatého" (a closed list; any other name in "-a" after a
/// verb stays "svatá": "žila sv. Anežka"). Rulers' names in the genitive
/// (`CZECH_KINGS_GENITIVE`) count too, so a name is listed only once.
const MALE_SAINTS: &[&str] = &[
    "Víta", "Marka", "Ducha", "Martina", "Vojtěcha", "Prokopa", "Floriána", "Šebestiána", "Michala", "Valentýna", "Valentina", "Antonína", "Augustina", "Cyrila", "Huberta", "Kryštofa", "Patrika", "Šimona", "Norberta", "Wolfganga", "Gotharda", "Jeronýma", "Klimenta",
];

/// Whether `name` is a male saint's name in the genitive or accusative.
fn is_male_saint(name: &str) -> bool {
    MALE_SAINTS.contains(&name) || CZECH_KINGS_GENITIVE.contains(&name)
}

/// Saints' names (and places named after one) after "St.": "St. George",
/// "Paris St. Germain", "St. Petersburg" (a closed list: before any other
/// word "St." stays as written).
const ENGLISH_SAINTS: &[&str] = &[
    "George", "Louis", "Petersburg", "Germain", "Paul", "Paul's", "Peter", "Peter's", "John", "John's", "James", "James's", "Mary", "Mary's", "Patrick",
    "Patrick's", "Andrew", "Andrews", "Lucia", "Kitts", "Helena", "Helens", "Ives", "Clair", "Laurent", "Moritz", "Tropez", "Michael", "Mark", "Mark's",
    "Luke", "Matthew", "Thomas", "Francis", "Nicholas", "Valentine", "Valentine's", "Augustine", "Anne", "Catherine", "Joseph", "Albans", "David",
    "David's", "Denis", "Vincent", "Lawrence", "Martin", "Stephen", "Stephen's", "Bernard", "Christopher", "Elmo", "Jude", "Benedict", "Joan", "Teresa",
    "Anthony", "Francis's", "Pancras", "Bartholomew", "Moritz's", "Barts", "Kilda", "Malo", "Gallen", "Gotthard", "Pölten", "Vitus", "Wenceslas",
    "Nick", "Elias", "Columba", "Cuthbert", "Dunstan", "Edmund", "Edmunds", "Olaf", "Brigid", "Brendan", "Agnes", "Cecilia", "Lucy", "Margaret",
    "Kevin", "Etienne", "Denis's",
];

/// Words before "3/4" that make it one of so many ("Otázka 3/4", "Page
/// 1/2"), not a fraction.
const FRACTION_LABELS: &[&str] = &[
    "otázka", "otázky", "otázek", "kolo", "kola", "strana", "strany", "stran", "část", "části", "díl", "dílu", "díly", "bod", "body", "bodů", "snímek",
    "epizoda", "epizody", "skóre", "question", "questions", "round", "rounds", "page", "pages", "part", "episode", "slide", "score", "points",
];

/// Nouns a fraction before them measures, in the genitive after it ("1/2
/// litru", "3/4 hrnku") or in English ("1/2 cup"): with a unit, what makes
/// "n/m" a quantity (`says_a_quantity`).
const QUANTITY_NOUNS: &[&str] = &[
    "litru", "litrů", "hrnku", "hrnky", "lžíce", "lžičky", "sklenice", "láhve", "kila", "kilogramu", "metru", "kilometru", "míle", "palce", "hodiny",
    "minuty", "dne", "týdne", "měsíce", "roku", "století", "cesty", "pizzy", "dortu", "koláče", "chleba", "bochníku", "jablka", "tabulky", "dávky",
    "cup", "cups", "inch", "inches", "mile", "miles", "hour", "hours", "pound", "pounds", "pint", "pints", "gallon", "gallons", "litre", "liter",
    "teaspoon", "tablespoon", "ounce", "ounces", "dozen", "pizza", "cake", "loaf",
];

/// Czech words a number after names, in a text in capitals ("KOLO 2.
/// OTÁZKA 5."): the number is a count, and its dot ends the sentence.
const CZECH_LABELS_IN_CAPITALS: &[&str] = &[
    "kolo", "otázka", "tým", "stůl", "číslo", "třída", "skupina", "úkol", "kategorie", "hráč", "bod", "snímek", "hra", "sada", "téma", "okruh", "družstvo",
];

/// Words that name a sports club after "TJ" ("TJ. SOKOL PRAHA"), where
/// "TJ." is no "to jest".
const CZECH_CLUB_NAMES: &[&str] =
    &["SOKOL", "SLAVOJ", "SLAVIA", "SPARTA", "SPARTAK", "LOKOMOTIVA", "DUKLA", "BANÍK", "JISKRA", "TATRAN", "VIKTORIA", "DYNAMO", "START", "SLOVAN"];

/// Makers whose models are a number and capitals ("Škoda 1000 MB", "Tatra
/// 815 V"), which are not units.
const CZECH_MAKERS: &[&str] = &["Škoda", "Tatra", "Praga", "Zetor", "Jawa", "Avia", "Liaz", "Karosa", "Aero", "Walter", "Velorex", "Wikov", "Laurin"];

/// Czech words that start a sentence, never a name after a title ("Má
/// titul Ing. Pak odešel.").
const CZECH_SENTENCE_STARTS: &[&str] = &[
    "Pak", "Potom", "Poté", "Tak", "Ten", "Ta", "To", "Ale", "A", "I", "Je", "Jsou", "Byl", "Byla", "Bylo", "Kdo", "Co", "Kde", "Kdy", "Proč", "Jak",
    "On", "Ona", "Oni", "Dnes", "Teď", "Nyní", "Také", "Později", "Nakonec", "Tam", "Zde", "Proto", "Však", "Když", "Jeho", "Její", "Má", "Měl", "Měla",
];

/// Words that start an English sentence after a name's "Jr." ("Robert
/// Downey Jr. He played Iron Man"), which keeps its full stop then.
const ENGLISH_SENTENCE_STARTS: &[&str] = &[
    "He", "She", "It", "They", "We", "I", "You", "Who", "What", "Which", "When", "Where", "Why", "How", "His", "Her", "Their", "This", "That", "The",
    "Then", "After", "Later", "In", "On", "At", "As", "But", "Also",
];

/// Words that start an English sentence before an amount ("Roughly 6 371
/// km", "About 1 250 dollars"): after any other word in capitals a number
/// names something, and its groups stay apart.
const ENGLISH_STARTS_BEFORE_AMOUNTS: &[&str] = &[
    "Roughly", "About", "Around", "Over", "Nearly", "Almost", "Some", "Exactly", "Only", "Just", "Approximately", "Under", "More", "Less", "Fewer",
    "The", "A", "An", "It", "There", "In", "Of", "At", "With", "By", "For", "Its", "Their", "Up", "From", "Between", "Precisely", "Circa",
];

/// English words after which a number of one space group counts ("81 365
/// fans", "1 250 dollars").
const ENGLISH_AMOUNT_NOUNS: &[&str] = &[
    "people", "fans", "dollars", "euros", "pounds", "spectators", "inhabitants", "residents", "seats", "visitors", "soldiers", "students", "copies",
    "troops", "employees", "members", "species", "islands", "lakes", "votes", "kilometres", "kilometers", "metres", "meters", "miles", "feet", "tonnes",
];

/// Words that may follow a score ("vyhráli 3:1 doma", "won 2-1 at home");
/// any other word after the numbers makes them a range of it ("3-4 hodiny").
const AFTER_A_SCORE: &[&str] = &[
    "a", "i", "pro", "nad", "s", "se", "v", "ve", "na", "po", "proti", "doma", "venku", "u", "and", "at", "in", "over", "against", "for", "after", "with",
    "on", "to", "away", "home",
];

/// Counted words after English numbers with a dash, which make them a
/// range ("lost 5-3 times") and not a score.
const ENGLISH_COUNTED_AFTER_A_RANGE: &[&str] = &[
    "times", "years", "months", "weeks", "days", "hours", "minutes", "seconds", "games", "matches", "points", "goals", "sets", "rounds", "laps", "runs",
];

/// Words that may follow a dash score whose first number is the smaller
/// ("prohráli 1-3 doma"): any other ("5-6 po sobě", "2-3 a někdy 4") makes
/// it a range.
const AFTER_A_RISING_SCORE: &[&str] = &["nad", "proti", "doma", "venku", "at", "over", "against", "away", "home"];

/// Words before a version number ("Verze 1.9.0", "Python 3.12").
const VERSION_WORDS: &[&str] = &[
    "verze", "verzi", "verzí", "version", "windows", "python", "ios", "android", "macos", "java", "php", "ubuntu", "firefox", "chrome", "linux",
];

/// English words a number names rather than counts ("Room 3 100 words").
const ENGLISH_LABELS: &[&str] = &[
    "Room", "room", "Page", "page", "No", "no", "Number", "number", "Flight", "flight", "Top", "top", "Apollo", "Route", "route", "Bus", "bus", "Gate",
    "gate", "Platform", "platform", "Chapter", "chapter", "Question", "question", "Level", "level", "Track", "track", "Team", "team",
];

/// English words after which a Roman numeral is a number ("World War II",
/// "Rocky V"), not a ruler's ordinal ("Henry VIII").
const ENGLISH_COUNTED: &[&str] = &[
    "War", "Part", "Chapter", "Act", "Volume", "Book", "Episode", "Phase", "Bowl", "Type", "Class", "Stage", "Level", "Grade", "Article", "Apollo", "Round",
    "Section", "Quarter", "Season", "Series", "Game", "Day", "Week", "Question", "Rocky", "Fantasy", "Mark", "Formula", "Psalm", "Saturn",
];

/// Rulers' names, after which even a single "I" or "V" is an ordinal
/// ("Elizabeth I", "George V").
const ENGLISH_RULERS: &[&str] = &[
    "Elizabeth", "George", "Henry", "Edward", "Richard", "William", "Charles", "James", "Mary", "Louis", "Peter", "Catherine", "John", "Pius", "Leo",
    "Philip", "Frederick", "Alexander", "Nicholas", "Napoleon", "Ivan", "Paul", "Gregory", "Benedict", "Francis", "Anne",
];

/// Words of a name after which "I", "V" or "X" is a letter, not a numeral.
const ENGLISH_PARTICLES: &[&str] = &["van", "von", "de", "da", "di", "del", "della", "du", "le", "la"];

/// English words before a time written with a dot ("at 7.30").
const ENGLISH_TIME_WORDS: &[&str] = &["at", "from", "until", "till", "to", "by", "before", "after", "around"];

/// Czech academic degrees in capitals, without their dot: never spelled out (`Reader::spelled`).
const CZECH_DEGREES: &[&str] = &["MGR", "MVDR", "MDDR", "MUDR", "JUDR", "PHDR", "RNDR", "PHARMDR", "THDR", "PAEDDR", "ICDR", "BC", "ING", "DOC", "PROF", "DR", "CSC", "DRSC", "PHD"];

/// Czech words before a time written with a dot ("v 7.30").
const CZECH_TIME_WORDS: &[&str] = &["v", "ve", "od", "do", "kolem", "okolo", "před", "po", "mezi", "až"];

/// The forms of "hodina" after a time ("20.15 hodin", "v 1.00 hodinu").
const CZECH_HOUR_WORDS: &[&str] = &["hodin", "hodiny", "hodina", "hodině", "hodinách", "hodinám", "hodinu", "hodinou"];

/// Czech labels before a time written "H.MM" with no hour's word ("Začátek
/// 19.30", "Sraz: 8.30"): the number is a time of day after them. Not
/// "čas", which a race's time follows ("Čas 9.58").
const CZECH_TIME_LABELS: &[&str] = &[
    "začátek", "začátky", "konec", "sraz", "start", "otevřeno", "zavřeno", "odjezd", "odjezdy", "příjezd", "odlet", "přílet", "výkop", "zahájení",
    "ukončení", "vstup", "začíná", "začínáme", "začínají", "končí", "končíme", "otevíráme", "zavíráme", "kdy", "termín", "program",
    "hrajeme", "budíček", "po-pá", "po–pá", "po-ne", "po–ne", "so-ne", "so–ne",
];

/// Parts of the day around a time ("3.15 odpoledne", "večer 7.30").
const CZECH_PARTS_OF_DAY: &[&str] = &["ráno", "dopoledne", "odpoledne", "večer", "odp", "dop"];

/// The longest number read as one (below a million million); longer ones
/// are read digit by digit, as a phone number is.
const MAX_DIGITS: usize = 12;

/// `text` written as it is said in `language`.
pub fn spoken(text: &str, language: QuizLanguage) -> String {
    spoken_in(text, language, false)
}

/// `text` as `spoken` says it, as the answer to a question that asks when
/// (`asks_when`): there a Czech "9.00 - 17.00" is a range of times of day.
pub fn spoken_in(text: &str, language: QuizLanguage, answers_when: bool) -> String {
    spoken_answer(text, language, answers_when, false)
}

/// `text` as `spoken_in` says it, as one answer of a list whose other
/// answers are Roman numerals (`among_numerals`: "Karel IV;;Jiří V",
/// "III;;IV;;V"): there a one-letter numeral reads as they do, an ordinal
/// after a name and as written alone, not as a letter.
pub fn spoken_answer(text: &str, language: QuizLanguage, answers_when: bool, among_numerals: bool) -> String {
    let expanded = expand_abbreviations(&unshouted(text, language), language);
    Reader { chars: expanded.chars().collect(), language, answers_when, among_numerals, out: String::new() }.read()
}

/// Whether `word` (in small letters) is a form of a measure's word after a
/// number: "sekundy", "metrů", "bodu", "korun", "stupňů". Whole forms only,
/// so "metro", "Eurovize" and "bodovací" are not (BF541); the instrumental
/// singular ("metrem", "minutou") follows only "1" and is left out.
fn is_measure_word(word: &str) -> bool {
    const MASCULINE: &[&str] = &["metr", "centimetr", "milimetr", "kilometr", "gram", "kilogram", "litr", "bod", "dolar", "volt"];
    const MASCULINE_ENDINGS: &[&str] = &["", "u", "y", "ů", "ech", "ům"];
    const FEMININE: &[&str] = &["sekund", "vteřin", "minut", "korun", "libr", "tun"];
    const FEMININE_ENDINGS: &[&str] = &["", "a", "y", "u", "ách", "ám", "ami"];
    const OTHER: &[&str] = &[
        "procent", "procenta", "procento", "procentech", "procentům", "procentu", "procenty", "eur", "euro", "eura", "eurech", "eurům", "eury", "liber", "stupeň", "stupně", "stupňů", "stupních", "stupňům",
        "promile",
    ];
    let inflected = |stems: &[&str], endings: &[&str]| stems.iter().any(|stem| word.strip_prefix(stem).is_some_and(|ending| endings.contains(&ending)));
    OTHER.contains(&word) || inflected(MASCULINE, MASCULINE_ENDINGS) || inflected(FEMININE, FEMININE_ENDINGS)
}

/// Whether `word` (in small letters) is an English measure's word after a
/// number: "fell to 1.21 dollars", "stands at 19.19 seconds" (BF549).
fn is_english_measure_word(word: &str) -> bool {
    const WORDS: &[&str] = &[
        "second", "seconds", "minute", "minutes", "dollar", "dollars", "pound", "pounds", "euro", "euros", "cent", "cents", "pence", "metre", "metres", "meter", "meters",
        "kilometre", "kilometres", "kilometer", "kilometers", "mile", "miles", "inch", "inches", "foot", "feet", "yard", "yards", "kilogram", "kilograms", "gram", "grams", "litre",
        "litres", "liter", "liters", "point", "points", "percent", "degree", "degrees", "volt", "volts", "bar", "tonne", "tonnes", "ton", "tons",
    ];
    WORDS.contains(&word)
}

/// Whether a Czech question asks when ("Kdy je otevřeno?", "V kolik
/// začíná?", "Od kolika hodin?"), so its answers' "H.MM" are times of day.
pub fn asks_when(question: &str, language: QuizLanguage) -> bool {
    if language != QuizLanguage::Cs {
        return false;
    }
    let lower = question.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphabetic()).filter(|word| !word.is_empty()).collect();
    // "V kolik začíná?", "Od kolika hodin?"; not "V kolika metrech?" or "Do kolika bodů?" (BF542).
    words.contains(&"kdy")
        || words.windows(2).any(|pair| matches!(pair, ["v", "kolik"]))
        || words.windows(3).any(|three| matches!(three, ["v" | "ve" | "od" | "do", "kolika", "hodin" | "hod"]))
        || words.windows(3).any(|three| matches!(three, ["kolik", "je" | "bylo" | "bude", "hodin"]))
        || words.iter().any(|word| ["otevřeno", "otevírací", "otvírací", "zavřeno"].contains(word))
}

/// A capital letter written alone as it is said: in Czech by its Czech
/// name ("B" is "bé", "W" "dvojité vé"), otherwise as written.
pub fn letter_named(letter: &str, language: QuizLanguage) -> String {
    let mut chars = letter.chars();
    match (chars.next(), chars.next(), language) {
        (Some('W'), None, QuizLanguage::Cs) => "dvojité vé".into(),
        (Some(c), None, QuizLanguage::Cs) if !"ÁÉÍÓÚŮÝĚ".contains(c) => czech::letter_name(c).map_or_else(|| letter.to_string(), str::to_owned),
        _ => letter.to_string(),
    }
}

/// The letter of answer `index` (from 0) as it is said, alone: Czech
/// letters are written as they sound, so that "A" is not read as "a".
pub fn letter(index: usize, language: QuizLanguage) -> &'static str {
    const CZECH: [&str; 6] = ["Á", "Bé", "Cé", "Dé", "É", "Ef"];
    const ENGLISH: [&str; 6] = ["A", "B", "C", "D", "E", "F"];
    let letters = match language {
        QuizLanguage::Cs => &CZECH,
        QuizLanguage::En => &ENGLISH,
    };
    letters.get(index).copied().unwrap_or("")
}

/// The words that say answer `index` (from 0) was the right one, its
/// letter last: "Správná odpověď je za Bé".
pub fn right_answer(index: usize, language: QuizLanguage) -> String {
    let letter = letter(index, language);
    match language {
        QuizLanguage::Cs => format!("Správná odpověď je za {letter}"),
        QuizLanguage::En => format!("The right answer is {letter}"),
    }
}

/// The words before the right answers when several were right, each then
/// said after its letter.
pub fn right_answers(language: QuizLanguage) -> &'static str {
    match language {
        QuizLanguage::Cs => "Správné odpovědi jsou:",
        QuizLanguage::En => "The right answers are:",
    }
}

/// The form of a Czech ordinal between `before` (a preposition sets the
/// case) and `after` (its ending tells the gender), by rules of thumb
/// that hold for most nouns and adjectives after them.
fn ordinal_form(before: Option<&str>, after: &str) -> Form {
    let preposition = before.map(str::to_lowercase);
    let is = |list: &[&str]| preposition.as_deref().is_some_and(|word| list.contains(&word));
    let takes = |case: Case| preposition.as_deref().is_some_and(|word| counted::takes(word, case));
    let after = after.to_lowercase();
    let ends = |endings: &[&str]| endings.iter().any(|end| after.ends_with(end));
    match after.as_str() {
        // "devadesátá léta", "v devadesátých letech", "od šedesátých let", "s osmdesátými lety"
        "léta" => return Form::PluralNominative,
        "let" | "letech" => return Form::PluralGenitive,
        "lety" => return Form::PluralInstrumental,
        _ => {}
    }
    // "18. narozeniny", "2. volby": a plural with the ending "-é" ("-í"),
    // as the feminine genitive has.
    if ["narozeniny", "jmeniny", "prázdniny", "volby", "hry", "noviny", "kalhoty", "brýle", "dveře", "vánoce", "velikonoce"].contains(&after.as_str())
        && !takes(Case::Locative)
        && !takes(Case::Genitive)
    {
        return Form::Genitive(Gender::Feminine);
    }
    if CZECH_MONTHS_GENITIVE.contains(&after.as_str()) {
        // "Na 1. máje"
        return Form::Genitive(Gender::Masculine);
    }
    if ends(&["ou"]) {
        // "před druhou světovou válkou", "za druhou světovou válku"
        return Form::Instrumental(Gender::Feminine);
    }
    // An adjective shows its case: "1. českém filmu", "3. největším městě",
    // "2. letních hrách", "1. českého krále".
    let noun = ["problém", "systém", "emblém", "teorém", "harém"].contains(&after.as_str());
    if ends(&["ého", "ího"]) {
        return Form::Genitive(Gender::Masculine);
    }
    if ends(&["ém"]) && !noun && takes(Case::Locative) {
        return Form::Locative(Gender::Masculine);
    }
    if ends(&["ím"]) && after.chars().count() > 4 {
        return if takes(Case::Locative) { Form::Locative(Gender::Masculine) } else { Form::Instrumental(Gender::Masculine) };
    }
    if ends(&["ých", "ích"]) && after.chars().count() > 4 {
        return Form::PluralGenitive;
    }
    if ends(&["ými", "ími"]) && after.chars().count() > 5 {
        return Form::PluralInstrumental;
    }
    let not_feminine = CZECH_NOT_FEMININE.contains(&after.as_str());
    if takes(Case::Locative) {
        // "o 3. místo": a neuter noun in "-o" is no locative, but the accusative.
        // ("ve 3. o 3.", "V 5. vyhrál": a short word or a verb after it is no noun; the
        // locative stays, as main reads it.)
        let verb = after.chars().count() >= 3 && after.ends_with('l');
        let noun = after.chars().count() >= 3 && !verb;
        if after.ends_with('o') && noun {
            return Form::Nominative(Gender::Neuter);
        }
        if ends(&["ech", "ách"]) {
            return Form::PluralGenitive;
        }
        // "na 3. pokus": a noun ending in a consonant is no locative, but the accusative.
        // ("V 19. st." is an abbreviation, no noun: the locative stays.)
        if noun && after.ends_with(|c: char| c.is_alphabetic() && !"aáeéěiíoóuůyý".contains(c)) && !not_feminine {
            return Form::Nominative(gender_before(&after));
        }
        // "ve druhém kole", "ve čtrnáctém století", "po druhé světové válce"
        return Form::Locative(if not_feminine || ends(&["ém", "u", "í"]) || !ends(&["é", "e", "ě", "i"]) { Gender::Masculine } else { Gender::Feminine });
    }
    if takes(Case::Genitive) || is(CZECH_GENITIVE_NOUNS) {
        // "do druhého kola", "od devatenáctého století", "do druhé světové války"
        return Form::Genitive(if !not_feminine && ends(&["é", "y", "e", "ě", "i"]) && !ends(&["ého"]) { Gender::Feminine } else { Gender::Masculine });
    }
    if ends(&["em", "ým"]) && takes(Case::Instrumental) {
        // "s druhým místem", but "2. tým tabulky" and "1. dojem"
        return Form::Instrumental(Gender::Masculine);
    }
    Form::Nominative(gender_before(&after))
}

/// The gender a Czech ordinal before `word` takes, by how the word ends:
/// a rule of thumb that holds for most nouns and adjectives.
fn gender_before(word: &str) -> Gender {
    let word = word.to_lowercase();
    if word.ends_with("ie") || CZECH_FEMININE.contains(&word.as_str()) {
        return Gender::Feminine;
    }
    match word.chars().last() {
        Some('a' | 'á') => Gender::Feminine,
        Some('o' | 'é' | 'í' | 'e' | 'ě') => Gender::Neuter,
        _ => Gender::Masculine,
    }
}

/// Whether `token` is an ordinal as written: "19." or "XIX.".
fn is_ordinal_token(token: &str) -> bool {
    token.strip_suffix('.').is_some_and(|number| !number.is_empty() && number.chars().all(|c| c.is_ascii_digit() || "IVXLCDM".contains(c)))
}

/// The word a Czech ordinal before `rest` agrees with, when the word after
/// it is in small letters: that word, or the noun past another ordinal
/// joined to it ("18. a 19. století") and past an adjective whose ending
/// shows no gender ("2. nejvyšší hora").
fn agreeing_word(rest: &[char]) -> Option<String> {
    let first = next_word(rest).filter(|word| word.starts_with(char::is_lowercase))?;
    let text: String = rest.iter().collect();
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let mut k = 0;
    while let Some(token) = tokens.get(k) {
        if CZECH_JOINS.contains(token) && tokens.get(k + 1).is_some_and(|next| is_ordinal_token(next)) {
            k += 2;
            continue;
        }
        let word: String = token.chars().take_while(|c| c.is_alphabetic()).collect();
        if word.ends_with("ší") || matches!(word.as_str(), "první" | "třetí" | "tisící") {
            // "je 2. nejdelší?": no noun follows to agree with; the
            // ordinal stays masculine.
            if word.chars().count() < token.chars().count() || tokens.get(k + 1).is_none() {
                return Some(String::new());
            }
            k += 1;
            continue;
        }
        return Some(if word.starts_with(char::is_lowercase) { word } else { first });
    }
    Some(first)
}

/// Whether `c` is a Czech vowel in capitals.
fn is_czech_vowel(c: char) -> bool {
    "AÁEÉĚIÍOÓUÚŮYÝ".contains(c)
}

/// Whether a word in capitals reads as an abbreviation even in text all in
/// capitals: one spelled or kept, or of two to five letters with no vowel
/// ("SSSR", "HTTPS").
fn is_abbreviation(word: &str, language: QuizLanguage) -> bool {
    let letters = word.chars().count();
    let vowel = |c: char| if language == QuizLanguage::Cs { is_czech_vowel(c) } else { "AEIOUY".contains(c) };
    let syllabic = language == QuizLanguage::Cs && has_syllabic_consonant(word);
    CZECH_SPELLED.contains(&word) || KEPT_IN_CAPITALS.contains(&word) || ((2..=5).contains(&letters) && !word.chars().any(vowel) && !syllabic)
}

/// Whether a Czech word in capitals with no vowel is a word all the same:
/// an R or L between consonants carries its syllable ("VLK", "KRK",
/// "PRST", "ČTVRŤ", "CHRT", "SMRŽ", "SLZ"), but not one at its end ("ČR",
/// "SSSR"). The acronyms that look like such words are spelled: a closed
/// list ("KLDR", "PLC", "CRM", "SRPŠ", "DRS").
fn has_syllabic_consonant(word: &str) -> bool {
    const SPELLED: &[&str] = &[
        "KLDR", "SRN", "ČLR", "MLB", "WRC", "PLR", "MLR", "BLR", "SRPŠ", "SLD", "PRG", "BRQ", "DLC", "DRS", "CRP", "SLK", "VLC", "MLS", "PLC", "CRM", "TLS",
        "SLR", "DPH", "SPZ",
    ];
    if SPELLED.contains(&word) {
        return false;
    }
    let letters: Vec<char> = word.chars().collect();
    // "CLS" is no word: a syllabic L comes after none of C, Q, W or X.
    letters.windows(3).any(|three| {
        let after = if three[1] == 'L' { !"CQWX".contains(three[0]) } else { three[1] == 'R' };
        after && !is_czech_vowel(three[0]) && !is_czech_vowel(three[2])
    })
}

/// Whether a name in capitals keeps its capital after the title `short`
/// ("DR. HOUSE", "ST. LOUIS", "MR. SMITH"): every English title and "Dr.",
/// but no Czech degree ("MUDR.", "ING."), which stays as written there.
fn names_in_capitals(short: &str, language: QuizLanguage) -> bool {
    language == QuizLanguage::En || short == "Dr."
}

/// Words that follow a title without being a name ("ZKRATKA DR. ZNAMENÁ",
/// "MR. A MRS.", "MUDR. NEBO MVDR.", "MS. IS"), beside the words that start a
/// Czech sentence (`CZECH_SENTENCE_STARTS`). English question words may be
/// names ("DR. WHO", "DR. NO").
const NOT_NAMES_AFTER_TITLE: &[&str] = &[
    "ZNAMENÁ", "ZNAMENAJÍ", "NEBO", "ČI", "ALE", "JE", "JSOU", "SE", "IS", "ARE", "WAS", "AND", "OR", "BUT", "MEANS", "STANDS", "FOR", "HE", "SHE", "IT",
    "THEY", "WE", "THE", "THIS", "THAT", "THEN", "IN", "ON", "AT", "AS", "ALSO",
];

/// Whether the word at the start of `rest` joins two titles ("MR. AND MRS.").
fn joins_titles(rest: &[char]) -> bool {
    next_word(rest).is_some_and(|word| ["A", "AND", "OR", "NEBO", "ČI"].contains(&word.to_uppercase().as_str()))
}

/// Whether the word at the start of `rest`, after a title written otherwise
/// than in its own case ("DR. HOUSE", "MS."), is a name the title goes with:
/// there is one, and it is no word that starts a sentence or joins
/// ("ZNAMENÁ", "NEBO"), unless another title and a name follow the join.
fn names_someone(rest: &[char]) -> bool {
    // "DR. (HOUSE)", "Dr. „House“": the name in brackets or quotes.
    let opening = |c: &char| matches!(c, '(' | '"' | '„' | '“' | '«' | '»');
    let spaces = rest.iter().take_while(|c| is_space(**c)).count();
    if spaces > 0 && rest.get(spaces).is_some_and(opening) {
        // The whole run of brackets and quotes at once ("DR. ((„HOUSE"), the spaces between them too.
        let marks = rest[spaces..].iter().take_while(|c| is_space(**c) || opening(c)).count();
        let unbracketed: Vec<char> = rest[..spaces].iter().chain(&rest[spaces + marks..]).copied().collect();
        return names_someone(&unbracketed);
    }
    let Some(word) = next_word(rest) else { return false };
    let upper = word.to_uppercase();
    // "MR. AND MRS. SMITH", "MR. A MRS. SMITHOVI": a title joined to one before a name.
    if joins_titles(rest) {
        let after_join = rest.iter().take_while(|c| is_space(**c)).count() + word.chars().count();
        let Some(title) = next_word(&rest[after_join..]) else { return false };
        let after_title = after_join + rest[after_join..].iter().take_while(|c| is_space(**c)).count() + title.chars().count();
        return ["MR", "MRS", "MS", "DR"].contains(&title.to_uppercase().as_str()) && rest.get(after_title) == Some(&'.') && names_someone(&rest[after_title + 1..]);
    }
    let among = |list: &[&str]| list.iter().any(|other| other.to_uppercase() == upper);
    word.starts_with(char::is_uppercase) && !among(NOT_NAMES_AFTER_TITLE) && !among(CZECH_SENTENCE_STARTS)
}

/// `text` in small letters when it is written all in capitals (more than
/// two words, or a word of five letters or more), each sentence then
/// starting with a capital: the voice reads such words letter by letter.
/// Roman numerals before a dot or at the end, abbreviations
/// (`is_abbreviation`) and the English "I" stay.
fn unshouted(text: &str, language: QuizLanguage) -> String {
    let words: Vec<&str> = text.split(|c: char| !c.is_alphabetic()).filter(|word| word.chars().count() >= 2).collect();
    // "PLNÝ KRB", "KRK A HRB": two words of three letters that read as words.
    let long_words = words.iter().filter(|word| word.chars().count() >= 3).count();
    let a_word = words.iter().any(|word| {
        let syllabic = language == QuizLanguage::Cs && has_syllabic_consonant(word) && word.chars().count() >= 3;
        syllabic || (word.chars().count() >= 4 && !is_abbreviation(word, language))
    });
    let shouting = !text.chars().any(char::is_lowercase) && (words.len() >= 3 || words.iter().any(|word| word.chars().count() >= 5) || (long_words >= 2 && a_word));
    if !shouting {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut starts_sentence = true;
    let mut name_next = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if !c.is_alphabetic() {
            // "2. KOLO", "2. SVĚTOVÁ", "80. LET": the dot of an ordinal starts
            // no sentence; "BYLO JICH 12. KOLIK" does.
            let digits = chars[..i].iter().rev().take_while(|c| c.is_ascii_digit()).count();
            let first = chars[..i - digits.min(i)].iter().all(|c| is_space(*c));
            let next: String = chars[i + 1..].iter().skip_while(|c| is_space(**c)).take_while(|c| c.is_alphabetic()).collect::<String>().to_lowercase();
            let question = ["který", "která", "které", "jaký", "jaká", "jaké", "kdy", "kde", "kdo", "co", "proč"].contains(&next.as_str());
            // An adjective after the number agrees ("ZAČALA 2. SVĚTOVÁ VÁLKA", "VE 2.
            // SVĚTOVÉ VÁLCE"), but not after a count ("JE JICH 5. DALŠÍ OTÁZKA",
            // "MĚSÍCŮ JE 12. POSLEDNÍ JE PROSINEC" end a sentence).
            let before: String = chars[..i - digits.min(i)].iter().rev().skip_while(|c| is_space(**c)).take_while(|c| c.is_alphabetic()).collect::<String>().chars().rev().collect::<String>().to_lowercase();
            let after_preposition = ["v", "ve", "na", "po", "za", "do", "od", "o", "z", "ze", "k", "ke", "před", "během", "s", "se", "mezi", "pro", "u", "přes"].contains(&before.as_str());
            // A number after "JE", "JSOU", "TO" is said as it is: "KRAJŮ JE 14. NEJMENŠÍ".
            let counted = ["je", "jsou", "bylo", "byly", "byli", "bude", "budou", "to", "jich", "celkem"].contains(&before.as_str());
            // "KOLO 2. OTÁZKA 5.", "TÝM 4. VYHRÁL": a number after a label names it,
            // and its dot ends the sentence.
            let labelled = CZECH_LABELS_IN_CAPITALS.contains(&before.as_str());
            // "ZBÝVAJÍ 3. POSLEDNÍ KOLO ZAČÍNÁ", "SKONČIL 3. NEJLEPŠÍ BYL NOR": a word that
            // often starts a sentence agrees only after a preposition or first.
            let starts_one = next.starts_with("nej") || ["další", "poslední", "jediný", "jediná", "jediné", "každý", "každá", "každé", "celý", "celá", "celé"].contains(&next.as_str());
            let agrees = !labelled
                && (!question
                    && (first || after_preposition || (!counted && !starts_one))
                    && ["á", "é", "ý", "í", "ých", "ého", "ém", "ou"].iter().any(|end| next.ends_with(end))
                    || [
                    "let", "léta", "letech", "letům", "století", "kolo", "kola", "kole", "kolem", "místo", "místa", "místě", "místem", "ročník", "ročníku",
                    "díl", "dílu", "dílem", "část", "části", "série", "sérii", "řada", "řadě", "liga", "lize", "ligu", "třída", "třídě", "otázka", "otázku",
                    "otázce", "pokus", "pokusu", "patro", "patře", "minuta", "minutě", "minutu", "výročí", "sjezd", "symfonie", "symfonii",
                    "pol", "stol", "tis", "polovina", "poloviny", "polovině", "polovinu",
                ]
                .contains(&next.as_str())
                // "HUDBA 60. A 70. LET": an ordinal joined to the next one.
                || (["a", "až", "i", "nebo"].contains(&next.as_str()) && {
                    let after: Vec<char> = chars[i + 1..].iter().skip_while(|c| is_space(**c)).skip_while(|c| c.is_alphabetic()).skip_while(|c| is_space(**c)).copied().collect();
                    let digits = after.iter().take_while(|c| c.is_ascii_digit()).count();
                    digits > 0 && after.get(digits) == Some(&'.')
                }));
            // "KAREL IV. ZALOŽIL", "XX. STOLETÍ": a Roman numeral's dot starts no sentence
            // either, unless a question follows.
            let numeral: String = chars[..i].iter().rev().take_while(|c| c.is_alphabetic()).collect::<String>().chars().rev().collect();
            let roman = c == '.'
                && numeral.chars().count() >= 2
                && roman_value(&numeral).is_some()
                && (i == numeral.chars().count() || is_space(chars[i - numeral.chars().count() - 1]))
                && !next.is_empty()
                && !question;
            let ordinal = c == '.' && ((digits > 0 && digits <= 3 && (first || agrees)) || roman);
            if matches!(c, '.' | '!' | '?') && !ordinal {
                starts_sentence = true;
            }
            if c.is_ascii_digit() {
                starts_sentence = false;
            }
            out.push(c);
            i += 1;
            continue;
        }
        // "SV. VÁCLAV", "TZV. SAMETOVÁ", "PŘ. N. L.", "DR. HOUSE": an abbreviation as it is
        // written in small letters, then expanded as there; never spelled.
        let table = if language == QuizLanguage::Cs { CZECH_ABBREVIATIONS } else { ENGLISH_ABBREVIATIONS };
        let known = (i == 0 || !chars[i - 1].is_alphanumeric())
            .then(|| {
                table.iter().find(|abbreviation| {
                    let short: Vec<char> = abbreviation.short.chars().collect();
                    abbreviation.short.ends_with('.')
                        && abbreviation.short != "No."
                        // "TJ. SOKOL PRAHA" is a club; "SAVCI, TJ. OBRATLOVCI" is "to jest".
                        && (abbreviation.short != "tj." || next_word(chars.get(i + 3..).unwrap_or_default()).is_none_or(|word| !CZECH_CLUB_NAMES.contains(&word.to_uppercase().as_str())))
                        && short.iter().take_while(|c| c.is_alphabetic()).count() >= 2
                        && chars.get(i..i + short.len()).is_some_and(|written| written.iter().zip(&short).all(|(a, b)| a.to_lowercase().eq(b.to_lowercase())))
                        && chars.get(i + short.len()).is_none_or(|c| !c.is_alphanumeric())
                })
            })
            .flatten();
        if let Some(abbreviation) = known {
            let title = table.iter().any(|other| other.short == abbreviation.short && other.kind == Kind::Title);
            let degree = !names_in_capitals(abbreviation.short, language) && title;
            // "DR.", "THE DOCTOR IS CALLED DR.", "ZKRATKA DR. ZNAMENÁ DOKTOR.": a title with
            // no name after it stays as written, as main reads it (BF529).
            let short_len = abbreviation.short.chars().count();
            // "TURNAJ ATP.", "HODINA AJ.", "HRAJE ZA TJ.": in capitals these are acronyms far
            // more often; kept as written, never expanded (BF548, `expand_abbreviations`).
            if ["atp.", "aj.", "tj.", "mj."].contains(&abbreviation.short) {
                out.extend(&chars[i..i + short_len]);
                starts_sentence = false;
                i += short_len;
                continue;
            }
            if title && !degree && !names_someone(&chars[i + short_len..]) {
                out.extend(&chars[i..i + short_len]);
                starts_sentence = false;
                i += short_len;
                continue;
            }
            if degree {
                // "MUDR.", "RNDR. PHDR.": a Czech degree in capitals stays in capitals, as main
                // reads it, and is never expanded (`expand_abbreviations`).
                out.extend(&chars[i..i + abbreviation.short.chars().count()]);
            } else {
                out.push_str(&if starts_sentence { capitalized(abbreviation.short) } else { abbreviation.short.to_string() });
            }
            starts_sentence = false;
            // "DR. HOUSE", "MR. SMITH": the name after an English title keeps its capital.
            // A Czech degree ("MUDR.", "JUDR.", "ING.") gives no capital to the word after
            // it, so it stays as written, as main reads it: in capitals a word after a
            // degree cannot be told from a name ("ZKRATKA JUDR. ZNAMENÁ", "MUDR. NEBO MVDR.").
            name_next = names_in_capitals(abbreviation.short, language)
                && table.iter().any(|other| other.short == abbreviation.short && other.kind == Kind::Title)
                && !joins_titles(&chars[i + short_len..]);
            i += abbreviation.short.chars().count();
            continue;
        }
        let word: String = chars[i..].iter().take_while(|c| c.is_alphabetic()).collect();
        // "MR. BEAN", "MS. MARVEL" in Czech text: written as in small letters ("Mr.
        // Bean", as the Czech reader leaves it), the name after it with its capital (BF524).
        if language == QuizLanguage::Cs && chars.get(i + word.chars().count()) == Some(&'.') && ["MR", "MRS", "MS"].contains(&word.as_str()) {
            // With no name after it ("ZKRATKA MR. ZNAMENÁ PAN."), as written (BF529).
            let named = names_someone(&chars[i + word.chars().count() + 1..]);
            out.push_str(&if named { capitalized(&word.to_lowercase()) } else { word.clone() });
            out.push('.');
            starts_sentence = false;
            name_next = named && !joins_titles(&chars[i + word.chars().count() + 1..]);
            i += word.chars().count() + 1;
            continue;
        }
        // "MVDR.", "PHARMDR.": another Czech degree, with its dot, stays as written; its dot
        // ends no sentence ("MUDR. A MVDR. SE LIŠÍ").
        if language == QuizLanguage::Cs && chars.get(i + word.chars().count()) == Some(&'.') && CZECH_DEGREES.contains(&word.as_str()) {
            out.push_str(&word);
            out.push('.');
            starts_sentence = false;
            i += word.chars().count() + 1;
            continue;
        }
        let end = i + word.chars().count();
        // "HENRY VIII HAD", "KOLO III:": a Roman numeral of I, V and X stays as written.
        let numeral = roman_value(&word).is_some()
            && (chars.get(end).is_none_or(|c| *c == '.') || (word.chars().count() >= 2 && word.chars().all(|c| "IVX".contains(c)) && chars.get(end).is_none_or(|c| !c.is_alphanumeric())));
        // "4K", "S24", "A380": a letter glued to digits stays as written.
        // ("1980S" is a decade, as "1980s".)
        let decade = word == "S" && i > 0 && chars[i - 1].is_ascii_digit();
        let glued = !decade && word.chars().count() <= 2 && ((i > 0 && chars[i - 1].is_ascii_digit()) || chars.get(end).is_some_and(char::is_ascii_digit));
        let lower = word.to_lowercase();
        // "1 KG" is a unit; "MR", "DR" are titles.
        let after_number = chars[..i].iter().rev().find(|c| **c != ' ').is_some_and(char::is_ascii_digit);
        // "IPHONE 5 S" is a letter, not seconds.
        // "APOLLO 11 V ROCE": a unit that is also a one-letter word only before no word ("230 V.").
        // "230 V A PROUD": a conjunction after it is no noun, so the letter is the unit.
        let word_follows = next_word(&chars[end..]).is_some_and(|next| !["A", "I", "NEBO", "ALE", "ČI", "AND", "OR"].contains(&next.as_str()));
        let unit = UNITS
            .iter()
            .filter(|_| after_number)
            .find(|unit| unit.symbol != "s" && unit.symbol.to_lowercase() == lower && !(["v", "k", "z", "a", "o", "u", "i"].contains(&lower.as_str()) && word_follows));
        let title = language == QuizLanguage::En && ["MR", "MRS", "MS", "DR", "JR"].contains(&word.as_str());
        let spaced = i > 0 && is_space(chars[i - 1]);
        // "S NOVÝM MENU": the preposition before an instrumental; "9,58 S.": seconds at the
        // end after a decimal. After a whole number ("IPHONE 5 S?") it is a letter, as typed.
        let decimal_before = {
            let before: Vec<char> = chars[..i].iter().rev().skip_while(|c| is_space(**c)).copied().collect();
            let digits = before.iter().take_while(|c| c.is_ascii_digit()).count();
            digits > 0 && matches!(before.get(digits), Some(',' | '.')) && before.get(digits + 1).is_some_and(char::is_ascii_digit)
        };
        // The word before the number: "IPHONE 5 S", "THE 5 S" name a model.
        let model = {
            let before: Vec<char> = chars[..i].iter().rev().skip_while(|c| is_space(**c)).skip_while(|c| c.is_ascii_digit()).skip_while(|c| is_space(**c)).copied().collect();
            let word: String = before.iter().take_while(|c| c.is_alphabetic()).collect::<String>().chars().rev().collect();
            ["THE", "IPHONE", "GALAXY", "MODEL", "PIXEL", "NOKIA", "XPERIA", "XBOX", "PLAYSTATION", "MOTO", "REDMI", "IPAD", "OCTAVIA", "FABIA", "SUPERB"].contains(&word.as_str())
        };
        let preposition = word == "S"
            && match next_word(&chars[end..]) {
                None => !after_number || decimal_before || !model,
                Some(next) => ["OU", "EM", "ÍM", "ÝM", "MI"].iter().any(|ending| next.ends_with(ending)),
            };
        let small = if let Some(unit) = unit {
            unit.symbol.to_string()
        } else if word.chars().count() == 1 && after_number && spaced && !preposition && (chars[end..].iter().find(|c| !is_space(**c)).is_none_or(|c| !c.is_alphanumeric()) || !["A", "I", "O", "U", "V", "Z", "K"].contains(&word.as_str())) {
            // "IPHONE 5 S", "TŘÍDA 3 B", "TŘÍDA 3 A": a letter after a number.
            word.clone()
        } else if title {
            capitalized(&lower)
        } else if language == QuizLanguage::En && word == "US" && {
            // "TELL US THE CAPITAL": the pronoun after a verb that takes one.
            let previous: String = chars[..i].iter().rev().skip_while(|c| is_space(**c)).take_while(|c| c.is_alphabetic()).collect::<String>().chars().rev().collect();
            ["TELL", "GIVE", "LET", "SHOW", "HELP", "JOIN", "ASK", "SEND", "BRING", "CALL", "LEAVE", "TEACH", "REMIND", "WITH", "ABOUT"].contains(&previous.as_str())
        } {
            lower
        } else if numeral
            || glued
            || is_abbreviation(&word, language)
            || (language == QuizLanguage::En && word == "I")
            || (word.chars().count() == 2 && !SHORT_WORDS.contains(&word.as_str()))
            // "KDO JE IT EXPERT?": in Czech an English-only short word is an
            // abbreviation and stays as written, as main reads it (BF489).
            || (language == QuizLanguage::Cs && ENGLISH_ONLY_SHORT_WORDS.contains(&word.as_str()))
            || SHORT_ABBREVIATIONS.contains(&word.as_str())
            // "PHARMDR.", "MVDR.": a Czech degree with its dot stays as written, as main reads it.
            || (language == QuizLanguage::Cs && chars.get(end) == Some(&'.') && CZECH_DEGREES.contains(&word.as_str()))
            // "R.U.R.": dotted initials.
            || (word.chars().count() == 1 && chars.get(end) == Some(&'.') && chars.get(end + 1).is_some_and(|c| c.is_uppercase()))
            || (word.chars().count() == 1 && i >= 2 && chars[i - 1] == '.' && chars[i - 2].is_uppercase())
            // "TEAM A VS. TEAM B", "CORRECT ANSWER: A", "TÝM A.": a letter that names a team
            // or an answer stays as written, as main reads it.
            || (word.chars().count() == 1 && {
                let before: Vec<char> = chars[..i].iter().rev().skip_while(|c| is_space(**c)).copied().collect();
                let previous: String = before.iter().take_while(|c| c.is_alphabetic()).collect::<String>().chars().rev().collect();
                // "A, B, C NEBO D?", "C) PRAHA": letters listed, or one marking an answer.
                let single_at = |token: &[char]| token.len() == 1 || (token.len() >= 2 && token[0].is_alphabetic() && !token[1].is_alphabetic());
                let after: Vec<char> = chars[end..].iter().skip_while(|c| is_space(**c) || **c == ',').copied().collect();
                let listed = (before.first() == Some(&',') && single_at(&before.iter().skip(1).skip_while(|c| is_space(**c)).copied().collect::<Vec<_>>()))
                    || (chars.get(end) == Some(&',') && single_at(&after))
                    || ["NEBO", "OR", "ČI"].contains(&previous.as_str())
                    || (next_word(&chars[end..]).is_some_and(|next| ["NEBO", "OR", "ČI"].contains(&next.as_str()))
                        && next_words(&chars[end..], 2).get(1).is_some_and(|word| word.chars().count() == 1));
                // "ZNAČKA DRASLÍKU JE K", "ZAČÍNÁ NA PÍSMENO S.": a letter that ends the text or
                // a clause is no preposition.
                // (Not after a number: "9,58 S." is seconds. A dot ends it only at the text's
                // end: "OTÁZKA Č. 5" is an abbreviation.)
                let rest: Vec<char> = chars[end..].iter().copied().filter(|c| !is_space(*c)).collect();
                let after_a_word = spaced && chars[..i].iter().rev().find(|c| !is_space(**c)).is_some_and(|c| c.is_alphabetic());
                let ends_clause = !after_number
                    && after_a_word
                    && match rest.first() {
                        None | Some('?' | '!' | ',' | ';' | ':') => true,
                        Some('.') => rest.len() == 1,
                        _ => false,
                    };
                before.first() == Some(&':')
                    || chars.get(end) == Some(&')')
                    || ends_clause
                    || listed
                    || ["TEAM", "TÝM", "TÝMU", "TÝMEM", "SKUPINA", "SKUPINY", "GROUP", "ANSWER", "ODPOVĚĎ", "PLAN", "PLÁN", "TYP", "TYPE", "VARIANTA", "OPTION", "MOŽNOST"]
                        .contains(&previous.as_str())
            })
        {
            word.clone()
        } else {
            lower
        };
        out.push_str(&if starts_sentence || std::mem::take(&mut name_next) { capitalized(&small) } else { small });
        starts_sentence = false;
        i = end;
    }
    out
}

fn is_space(c: char) -> bool {
    c.is_whitespace()
}

/// Whether the text after `rest` starts a new sentence: it ends there,
/// or a capital letter comes after the spaces.
fn sentence_ends(rest: &[char]) -> bool {
    match rest.iter().position(|c| !is_space(*c)) {
        None => true,
        Some(at) => at > 0 && rest[at].is_uppercase(),
    }
}

/// The word that starts after the spaces at the start of `rest`, if any.
fn next_word(rest: &[char]) -> Option<String> {
    let start = rest.iter().position(|c| !is_space(*c))?;
    if start == 0 {
        return None;
    }
    let word: String = rest[start..].iter().take_while(|c| c.is_alphabetic()).collect();
    (!word.is_empty()).then_some(word)
}

/// Up to `count` words after the spaces at the start of `rest`, each
/// followed only by a space; a mark ends them ("2 góly, 3 ...").
fn next_words(rest: &[char], count: usize) -> Vec<String> {
    let mut words = Vec::new();
    let mut at = 0;
    while words.len() < count {
        let start = at + rest[at..].iter().take_while(|c| is_space(**c)).count();
        if start == at {
            break;
        }
        let word: String = rest[start..].iter().take_while(|c| c.is_alphabetic()).collect();
        if word.is_empty() {
            break;
        }
        at = start + word.chars().count();
        words.push(word);
    }
    words
}

fn expand_abbreviations(text: &str, language: QuizLanguage) -> String {
    let table = match language {
        QuizLanguage::Cs => CZECH_ABBREVIATIONS,
        QuizLanguage::En => ENGLISH_ABBREVIATIONS,
    };
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    'scan: while i < chars.len() {
        if i == 0 || !chars[i - 1].is_alphanumeric() {
            for abbreviation in table {
                let Some(end) = matches_at(&chars, i, abbreviation.short) else { continue };
                if chars.get(end).is_some_and(|c| c.is_alphanumeric()) {
                    continue;
                }
                // "turnajů ATP.", "Hraje za TJ.", "Král popu MJ.", "ČJ a AJ.": in capitals within
                // a text in small letters these are acronyms (K1); a text all in capitals has
                // them in small letters by now (`unshouted`).
                let written: Vec<char> = chars[i..end].iter().copied().filter(|c| c.is_alphabetic()).collect();
                if ["atp.", "aj.", "tj.", "mj."].contains(&abbreviation.short) && written.len() >= 2 && written.iter().all(|c| c.is_uppercase()) {
                    continue;
                }
                let rest = &chars[end..];
                let mut long = abbreviation.long.to_string();
                let word_after = next_word(rest).unwrap_or_default();
                let after_a_word = out.trim_end().ends_with(char::is_alphabetic);
                let previous: String = out.trim_end().chars().rev().take_while(|c| c.is_alphabetic()).collect::<Vec<_>>().into_iter().rev().collect();
                // "5th" before "St.": the word before with its digits.
                let previous_token: String = out.trim_end().chars().rev().take_while(|c| c.is_alphanumeric()).collect::<Vec<_>>().into_iter().rev().collect();
                // "obr. 3" and "obr. č. 3"
                let number_after = rest.iter().find(|c| !is_space(**c)).is_some_and(char::is_ascii_digit) || word_after == "č";
                // "3. tis.", "III. tis.": an ordinal right before.
                let after_ordinal = out.split_whitespace().last().is_some_and(is_ordinal_token);
                match abbreviation.kind {
                    Kind::BeforeNumber if !number_after => continue,
                    // "number" only after a word it numbers ("Question no. 7", "Chanel No. 5",
                    // "Who is No. 1?"); at the start, after "?", "!" or ":", and after "yes or",
                    // "said" or "oh" it is the word "no" ("Is it true? No. 3 points lost.",
                    // "Oh no. 3 goals", "The answer is no. 10 people came"), as main reads it.
                    Kind::BeforeNumber
                        if abbreviation.short == "No."
                            && (!after_a_word
                                || ["or", "said", "say", "says", "oh", "still", "yes", "answered"].contains(&previous.to_lowercase().as_str())
                                || (chars[i] == 'n' && ["answer", "is", "was"].contains(&previous.to_lowercase().as_str()))) =>
                    {
                        continue
                    }
                    Kind::AfterOrdinal if !after_ordinal => continue,
                    // "V 1. pol. 15. století" is "v první polovině", "do 2. pol." "do druhé
                    // poloviny"; after any other word it stays as written.
                    Kind::AfterOrdinal if abbreviation.short == "pol." => {
                        let preposition = out.split_whitespace().rev().nth(1).unwrap_or_default().to_lowercase();
                        if ["v", "ve"].contains(&preposition.as_str()) {
                            long.push('ě');
                        } else if ["z", "ze", "od", "do", "během", "konce", "konec", "začátku", "průběhu"].contains(&preposition.as_str()) {
                            long.push('y');
                        } else {
                            continue;
                        }
                    }
                    // "v r. 1357" is "v roce".
                    Kind::BeforeNumber if abbreviation.short == "r." && ["v", "ve"].contains(&previous.to_lowercase().as_str()) => long = "roce".into(),
                    Kind::Square
                        if !(previous.to_lowercase() == "na"
                            || (previous.starts_with(char::is_uppercase) && names_a_square(&previous))
                            || (previous.is_empty() && word_after.starts_with(char::is_uppercase))) =>
                    {
                        continue
                    }
                    // "Brueghel st.", but "Tým St. Louis Blues".
                    Kind::AfterName if !is_name(&previous) || (abbreviation.short.starts_with(char::is_lowercase) && chars[i].is_uppercase()) => continue,
                    // "Main St.", "Broad St. Station", "Elm Dr. now", "5th St.", "The E St.
                    // Band": a street's name, a number or a letter before, and after it
                    // the end, a mark, a small word or a street's word. Before any other
                    // capital it stays as written ("Baker St. Irregulars"), as a saint's
                    // name after it is "Saint" ("Paris St. Germain").
                    Kind::Street
                        if !(is_name(&previous) || is_numbered(&previous_token) || (abbreviation.short == "St." && is_one_capital(&previous)))
                            || ["Mount", "Mister", "Missus", "Doctor", "Miss", "Saint", "Lake", "Port", "Fort", "Yves", "Old", "Visit", "Miz", "Cape", "Isle", "Which", "What", "Is", "In", "On", "At", "The", "And", "Of", "Was"]
                                .contains(&previous.as_str())
                            || ENGLISH_SAINTS.contains(&word_after.as_str())
                            || !(word_after.is_empty()
                                || word_after.starts_with(char::is_lowercase)
                                || ["Station", "Journal", "Bridge", "No", "Market", "Mall", "Crash", "Band"].contains(&word_after.as_str())) =>
                    {
                        continue
                    }
                    // "St." is "Saint" only before a saint's name ("St. George", "Paris St.
                    // Germain"); anywhere else it stays as written.
                    Kind::Title if abbreviation.short == "St." && !ENGLISH_SAINTS.contains(&word_after.as_str()) => break,
                    // "MUDr. Jan Novák", "doc. Ing. Svoboda": a title only before a name (or
                    // another title); with none after ("Zkratka JUDr. znamená", the answers
                    // "MUDr.;;JUDr.") it stays as written, as main reads it. Main's own
                    // English titles ("Mr.", "Mrs.", "Dr.") are read as before.
                    // "MUDR.", "RNDR. PHDR.": a Czech degree written all in capitals stays as
                    // written, as main reads it (BF518).
                    Kind::Title
                        if !names_in_capitals(abbreviation.short, language)
                            && chars[i..].iter().take(abbreviation.short.chars().count()).filter(|c| c.is_alphabetic()).all(|c| c.is_uppercase()) =>
                    {
                        continue
                    }
                    // "Má titul Ing. Pak odešel.": a word that starts a sentence is no name.
                    Kind::Title if language == QuizLanguage::Cs && CZECH_SENTENCE_STARTS.contains(&word_after.as_str()) => continue,
                    // Written otherwise than in its own case ("DR.", "MS.", "MT."), a title goes
                    // only with a name after it ("DR. HOUSE"); at the end, or before a word that
                    // starts a sentence ("He has MS.", "ZKRATKA DR. ZNAMENÁ"), it stays as written,
                    // as main reads it (BF529). Main's own English titles written as such ("Mr.",
                    // "Mrs.", "Dr.") are read as before.
                    Kind::Title
                        if matches_as_written(&chars, i, abbreviation.short).is_none() && !names_someone(rest) =>
                    {
                        continue
                    }
                    Kind::Title
                        if !(word_after.starts_with(char::is_uppercase)
                            || word_after == "et"
                            // "doc. dr. Novák": before another title.
                            || (language == QuizLanguage::Cs && ["dr", "ing", "mgr", "mudr", "judr", "phdr", "rndr", "prof", "doc", "bc"].contains(&word_after.as_str())))
                            && !(language == QuizLanguage::En && ["Mr.", "Mrs.", "Dr."].contains(&abbreviation.short) && matches_as_written(&chars, i, abbreviation.short).is_some()) =>
                    {
                        continue
                    }
                    // "v ul. Národní", "ul. 28. října": "ulice" only before its name or number.
                    // After a preposition it stays as written ("v ul. Národní" is not "v ulice").
                    Kind::Inner
                        if abbreviation.short == "ul."
                            && (!(word_after.starts_with(char::is_uppercase) || number_after) || counted::is_preposition(&previous.to_lowercase())) =>
                    {
                        continue
                    }
                    // "tzv. zlatou generací": an instrumental or accusative in "-ou".
                    Kind::Gendered if word_after.ends_with("ou") => long.push_str("ou"),
                    Kind::Gendered => long.push_str(czech::ending(gender_before(&word_after))),
                    // "2. sv. válka" is "druhá světová válka".
                    Kind::Saint if word_after.starts_with("válk") || word_after.starts_with("válc") => {
                        long = "světov".into();
                        long.push_str(if word_after.ends_with('u') { "ou" } else if word_after.ends_with('a') { "á" } else { "é" });
                    }
                    // "sv. 3" is a volume.
                    Kind::Saint if number_after => long = "svazek".into(),
                    // The name shows the case: "sv. Václav" is "svatý", "sv.
                    // Ludmily" "svaté"; "sv. Víta" and "sv. Jiří" after a noun
                    // ("katedrála sv. Víta") "svatého", else "svatá Ludmila",
                    // "svatý Jiří".
                    Kind::Saint => {
                        let lower = previous.to_lowercase();
                        // "Kdy žila sv. Anežka": a past tense is no noun.
                        let past = ["il", "al", "ěl", "yl", "ila", "ala", "ěla", "yla", "ilo", "alo", "ili", "ali"].iter().any(|end| lower.ends_with(end));
                        let after_a_noun = after_a_word && !past && !CZECH_NOT_NOUNS.contains(&lower.as_str());
                        long.push_str(match word_after.chars().last() {
                            // "Sv. Cecílie je", "kostel sv. Marie"
                            Some('e') if word_after.ends_with("ie") => if after_a_noun { "é" } else { "á" },
                            // "o sv. Václavu", "ke sv. Janu", "se sv. Václavem"
                            Some('u') if ["o", "v", "ve", "na", "po", "při"].contains(&lower.as_str()) => "ém",
                            Some('u') if ["k", "ke", "proti", "díky", "kvůli"].contains(&lower.as_str()) => "ému",
                            _ if word_after.ends_with("em") && ["s", "se", "za", "před", "nad", "pod", "mezi"].contains(&lower.as_str()) => "ým",
                            Some('y' | 'i') => "é",
                            // "sv. Trojice", "kostel sv. Rodiny"-like feminine names in "-ice".
                            _ if word_after.ends_with("ice") => "é",
                            Some('e' | 'ě') => "ého",
                            // "Sv. Pavla Římská žila", "sv. Jana z Arku": a woman's name.
                            Some('a') if !after_a_noun && feminine_after(&next_words(rest, 3)) => "á",
                            Some('a' | 'í') if after_a_noun || is_male_saint(&word_after) => "ého",
                            Some('a') => "á",
                            _ => "ý",
                        });
                    }
                    _ => {}
                }
                // "No. 10 is" at the start of an English sentence is "Number".
                let starts_sentence = language == QuizLanguage::En && (out.trim_end().is_empty() || out.trim_end().ends_with(['.', '!', '?']));
                // "ROKU 753 PŘ. N. L.": written in capitals, capitalised only where a sentence starts.
                let in_capitals = matches_as_written(&chars, i, abbreviation.short).is_none();
                // ("VE 14. STOL.": an ordinal's dot starts none.)
                let first = out.trim_end().is_empty() || (out.trim_end().ends_with(['.', '!', '?']) && !after_ordinal);
                if chars[i].is_uppercase() && (!in_capitals || first) && (!abbreviation.short.starts_with(char::is_uppercase) || starts_sentence || in_capitals) {
                    long = capitalized(&long);
                }
                out.push_str(&long);
                // "Václavské nám. Kdo" ends one, "na nám. Míru" does not.
                let named = names_a_square(&previous);
                // "King Jr. Day": in English a name's "Jr." ends only the text.
                let english_name = abbreviation.kind == Kind::AfterName && language == QuizLanguage::En;
                let ends_sentence = (matches!(abbreviation.kind, Kind::Plain | Kind::AfterName | Kind::AfterOrdinal) && !english_name && abbreviation.short != "pol.")
                    || (english_name && (rest.iter().all(|c| is_space(*c)) || ENGLISH_SENTENCE_STARTS.contains(&word_after.as_str())))
                    || (abbreviation.kind == Kind::Street && rest.iter().all(|c| is_space(*c)))
                    || (abbreviation.kind == Kind::Square && named);
                if ends_sentence && abbreviation.short.ends_with('.') && sentence_ends(rest) {
                    out.push('.');
                }
                i = end;
                continue 'scan;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Whether the words after a saint's name in "-a" ("Sv. Pavla Římská žila",
/// "sv. Jana z Arku") show her a woman: a feminine adjective or past tense
/// right after the name, or "z Arku".
fn feminine_after(words: &[String]) -> bool {
    match words {
        [_, next, ..] if next.ends_with("ská") || next.ends_with("cká") || next.ends_with("la") && next.chars().count() > 3 => true,
        [_, from, place, ..] => from == "z" && place == "Arku",
        _ => false,
    }
}

/// Whether `word` names a square before "nám.": "Václavské", "Karlovo",
/// "Palackého", "Husovo", "Staroměstském"; not a verb ("Chybí nám.",
/// "Bylo nám.").
fn names_a_square(word: &str) -> bool {
    ["é", "ém", "ovo", "ino", "ého", "ní", "ího"].iter().any(|end| word.ends_with(end))
}

/// Where `short` ends when it is written at `at`, its first letter in
/// either case.
fn matches_at(chars: &[char], at: usize, short: &str) -> Option<usize> {
    matches_as_written(chars, at, short).or_else(|| matches_in_capitals(chars, at, short))
}

/// "PŘ. N. L.", "TZV.", "DR.": an abbreviation with a dot written all in
/// capitals, its first word of two letters or more ("R." stays a letter).
fn matches_in_capitals(chars: &[char], at: usize, short: &str) -> Option<usize> {
    let expected: Vec<char> = short.chars().collect();
    if !short.ends_with('.') || expected.iter().take_while(|c| c.is_alphabetic()).count() < 2 || short == "No." {
        return None;
    }
    let written = chars.get(at..at + expected.len())?;
    let capitals = written.iter().filter(|c| c.is_alphabetic()).all(|c| c.is_uppercase());
    // "3,6 MJ. Kolik": after a number a short one is a unit; and the words
    // around are in capitals too ("TJ. CELKEM", "SV. VÁCLAV"), or none follows.
    let after_number = chars[..at].iter().rev().find(|c| !c.is_whitespace()).is_some_and(char::is_ascii_digit);
    let next: String = chars[at + expected.len()..].iter().skip_while(|c| !c.is_alphabetic() && !c.is_ascii_digit()).take_while(|c| c.is_alphabetic()).collect();
    let in_capitals = next.chars().all(char::is_uppercase);
    if (after_number && !short.contains(' ')) || !in_capitals {
        return None;
    }
    written.iter().zip(&expected).all(|(a, b)| a.to_lowercase().eq(b.to_lowercase())).then_some(at + expected.len()).filter(|_| capitals)
}

fn matches_as_written(chars: &[char], at: usize, short: &str) -> Option<usize> {
    let mut i = at;
    for (n, expected) in short.chars().enumerate() {
        let found = *chars.get(i)?;
        let same = if n == 0 { found.to_lowercase().eq(expected.to_lowercase()) } else { found == expected };
        if !same {
            return None;
        }
        i += 1;
    }
    Some(i)
}

fn capitalized(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

/// A number as written: whole, with a decimal part, or a run of digits
/// that is read one by one.
#[derive(Debug, Clone, PartialEq)]
enum Number {
    Whole(u64),
    Decimal(u64, String),
    Digits(String),
}

impl Number {
    fn count(&self) -> Count {
        match self {
            Number::Whole(n) => Count::of(*n),
            Number::Decimal(..) => Count::Fraction,
            Number::Digits(_) => Count::Many,
        }
    }

    /// Its whole part; none for digits read one by one.
    fn value(&self) -> Option<u64> {
        match self {
            Number::Whole(n) | Number::Decimal(n, _) => Some(*n),
            Number::Digits(_) => None,
        }
    }
}

struct Reader {
    chars: Vec<char>,
    language: QuizLanguage,
    /// The text answers a question that asks when (`asks_when`).
    answers_when: bool,
    /// The text is an answer among Roman numerals (`spoken_answer`).
    among_numerals: bool,
    out: String,
}

impl Reader {
    fn read(mut self) -> String {
        let mut i = 0;
        while i < self.chars.len() {
            i = self.step(i);
        }
        self.out
    }

    fn at(&self, i: usize) -> Option<char> {
        self.chars.get(i).copied()
    }

    fn starts_word(&self, i: usize) -> bool {
        i == 0 || !self.chars[i - 1].is_alphanumeric()
    }

    fn is_czech(&self) -> bool {
        self.language == QuizLanguage::Cs
    }

    /// Reads what starts at `i`, and says where the next thing starts.
    fn step(&mut self, i: usize) -> usize {
        let c = self.chars[i];
        let digit_after = self.at(i + 1).is_some_and(|c| c.is_ascii_digit());
        if c.is_ascii_digit() && self.starts_word(i) {
            return self.number(i, None);
        }
        if matches!(c, '-' | '−' | '–') && digit_after && (i == 0 || matches!(self.chars[i - 1], ' ' | '(' | '/' | '\u{a0}')) {
            self.out.push_str("minus ");
            return i + 1;
        }
        if let Some(currency) = UNITS.iter().find(|unit| unit.prefix && unit.symbol.starts_with(c)) {
            let digit = if self.at(i + 1) == Some(' ') { i + 2 } else { i + 1 };
            if self.at(digit).is_some_and(|c| c.is_ascii_digit()) {
                return self.number(digit, Some(currency));
            }
        }
        if let Some(fraction) = FRACTIONS.iter().find(|fraction| fraction.sign == c) {
            self.out.push_str(self.fraction_words(fraction, 0));
            return i + 1;
        }
        if let Some(next) = self.sign(i) {
            return next;
        }
        if let Some(next) = self.asked_unit(i) {
            return next;
        }
        if c.is_uppercase() && self.starts_word(i) && self.is_czech() {
            if let Some(next) = self.day_range(i) {
                return next;
            }
        }
        if c.is_uppercase() && self.starts_word(i) && self.is_czech() {
            if let Some(next) = self.spelled(i) {
                return next;
            }
        }
        if c.is_ascii_uppercase() && self.starts_word(i) {
            if let Some(next) = self.roman(i) {
                return next;
            }
        }
        let after_letter_word = c.is_lowercase() && self.word_before(i).is_some_and(|word| ["písmeno", "písmenem", "písmenko", "hláska", "hlásku", "hláskou"].contains(&word.to_lowercase().as_str()));
        if (c.is_uppercase() || "bcdfghjlmnpqrtwxy".contains(c) || after_letter_word) && self.starts_word(i) && self.is_czech() {
            if let Some(next) = self.lone_letter(i) {
                return next;
            }
        }
        if let Some(next) = self.operator(i) {
            return next;
        }
        self.out.push(c);
        i + 1
    }

    /// A Czech capital letter standing alone at `i`, said by its Czech name
    /// ("G jako GUMA" is "gé jako GUMA", "Odpověď C" is "odpověď cé"): the
    /// voice would say it as an English letter. Before digits too ("vitamín
    /// B12", "F1"), and a dash to another one is "až" ("A-D", "A - D").
    /// Left as written: a one-letter word at the start of a sentence ("V
    /// Brně", "A to je vše", "K mostu"), a letter after a number ("230 V"),
    /// and one glued to more ("O'Brien", "H2O"). Where it ends.
    fn lone_letter(&mut self, i: usize) -> Option<usize> {
        let c = self.chars[i];
        // "Á", "É": a Czech vowel the voice says as it is.
        if "ÁÉÍÓÚŮÝĚ".contains(c) {
            return None;
        }
        let name = czech::letter_name(c.to_uppercase().next()?)?;
        let mut end = i + 1;
        let digits = self.digits(end).1;
        // "O'Brien", "H2O", "C++", "N/m²", "I/35", "E-mail", "C\u{30c}R": part of more
        // ("O-kroužek" is "ó-kroužek").
        let glued_at = |chars: &[char], at: usize| {
            chars.get(at).is_some_and(|c| {
                c.is_alphanumeric()
                    || matches!(c, '\'' | '’' | '_' | '&' | '/' | '+' | '#' | '\u{300}'..='\u{36f}')
                    || (*c == '-' && at > 0 && matches!(chars[at - 1], 'E' | 'e') && chars.get(at + 1).is_some_and(|c| c.is_lowercase()))
            })
        };
        if (digits > end && glued_at(&self.chars, digits)) || (digits == end && glued_at(&self.chars, end)) {
            return None;
        }
        // "Ph.D.", "4.B", ":D", "AT&T", "?q=", "<b>", "kg·m": glued to what is before it,
        // but "A-D" and "(A)" are not.
        let opening = |c: char| is_space(c) || matches!(c, '(' | '[' | '{' | '„' | '"' | '\u{201c}' | '\'' | '‚');
        if i > 0 && !opening(self.chars[i - 1]) && !(matches!(self.chars[i - 1], '-' | '–') && i > 1 && (self.chars[i - 2].is_uppercase() || self.chars[i - 2].is_ascii_digit())) {
            return None;
        }
        let back: Vec<char> = self.chars[..i].iter().rev().copied().filter(|c| !is_space(*c)).take(3).collect();
        let before = back.first().copied();
        // "230 V", "4. B", "20 ° C": after a number or a degree.
        if before.is_some_and(|c| c.is_numeric() || matches!(c, '°' | '⁻') || (c == '.' && back.get(1).is_some_and(|c| c.is_numeric()))) {
            return None;
        }
        // "n. m.", "N. M.", "n. l.": above sea level, of our era.
        let dot_at = self.chars[..i].iter().rposition(|c| !is_space(*c));
        let after_n = dot_at.is_some_and(|k| {
            self.chars[k] == '.' && k >= 1 && matches!(self.chars[k - 1], 'n' | 'N') && (k < 2 || !self.chars[k - 2].is_alphabetic())
        });
        let before_ml = matches!(c, 'N' | 'n') && self.at(end) == Some('.') && self.at(end + 1) == Some(' ') && matches!(self.at(end + 2), Some('M' | 'm' | 'L' | 'l')) && self.at(end + 3) == Some('.');
        if (after_n && matches!(c, 'M' | 'L')) || before_ml {
            return None;
        }
        let sentence_start = before.is_none_or(|c| matches!(c, '.' | '!' | '?' | ':' | '"' | '(' | '\u{201e}' | '\u{201c}' | '\n'));
        let word_after = if self.at(end) == Some(' ') { next_word(&self.chars[end..]) } else { None };
        let then = self.at(self.past_space(end)).filter(|_| self.at(end) == Some(' '));
        let word_before = self.word_before(i);
        // "V Brně", "A to je vše", "S tebou", "LOH A ZOH", "Bar U Lípy", "Z 80S": a Czech
        // word of one letter before what it joins, but "A jako Adam", "Typ A nebo B",
        // "Kolo V je" name the letter.
        let names_letter = word_after.as_deref().is_some_and(|word| LETTER_FOLLOWERS.contains(&word));
        let in_capitals = word_before.as_deref().is_some_and(|word| word.chars().any(char::is_uppercase) && !word.chars().any(char::is_lowercase));
        let after_comma = before == Some(',');
        let word = match c {
            'A' | 'I' => {
                then.is_some_and(char::is_alphanumeric)
                    && (sentence_start
                        || in_capitals
                        || (after_comma && word_after.is_some())
                        || word_after.as_deref().is_some_and(|word| word.starts_with(char::is_uppercase) || AFTER_THE_CONJUNCTION.contains(&word)))
            }
            'K' | 'O' | 'S' | 'U' | 'V' | 'Z' => then.is_some_and(char::is_alphanumeric),
            _ => false,
        };
        if word && !names_letter {
            return None;
        }
        // A small letter: "Najděte x.", "písmeno g", but not a unit after a preposition
        // or "kolik" ("v m", "kolik g"), nor one with a dot ("s. r. o.").
        let letter_word = word_before.as_deref().is_some_and(|word| ["písmeno", "písmenem", "písmenko", "hláska", "hlásku", "hláskou"].contains(&word.to_lowercase().as_str()));
        if c.is_lowercase() {
            // "v. d.", "t. r.", "p. Novák": a short form after another, or one before a name.
            let after_short = dot_at.is_some_and(|k| self.chars[k] == '.' && k >= 1 && self.chars[k - 1].is_lowercase() && (k < 2 || !self.chars[k - 2].is_alphabetic()));
            let rest_after_dot = self.chars.get(end + 1..).unwrap_or_default();
            let said_alone = rest_after_dot.iter().all(|c| is_space(*c))
                || letter_word
                || word_before.as_deref().is_some_and(|word| ["je", "na"].contains(&word.to_lowercase().as_str()));
            if after_short || (self.at(end) == Some('.') && !said_alone) {
                return None;
            }
            let unit = "mlghtb".contains(c)
                && word_before.as_deref().is_some_and(|word| ["v", "ve", "na", "za", "do", "od", "po", "při", "kolik", "o", "z", "ze", "k", "ke", "u", "s", "se"].contains(&word.to_lowercase().as_str()));
            let abbreviation = self.at(end) == Some('.') && !sentence_ends(&self.chars[end + 1..]);
            if unit || abbreviation || self.at(end) == Some(')') || digits > end {
                return None;
            }
        }
        // "D)", "B) Praha": an answer's label, as written.
        if self.at(end) == Some(')') && !matches!(before, Some('-' | '–')) {
            return None;
        }
        // "typu I", "kategorie V", "č. X", "V. KOLO": a Roman numeral the reading of
        // numerals leaves as written, so this does too (BF576).
        if "IVX".contains(c) {
            let numbered = word_before.as_deref().is_some_and(|word| ["typu", "typ", "kategorie", "č", "číslo", "třídy", "stupně", "stupeň"].contains(&word.to_lowercase().as_str()))
                || (i >= 3 && self.chars[i - 1] == ' ' && self.chars[i - 2] == '.' && self.chars[i - 3] == 'č');
            let caps_after = self.at(end) == Some('.') && next_word(&self.chars[end + 1..]).is_some_and(|word| word.chars().count() >= 2 && word.chars().all(char::is_uppercase));
            // "I–V", "Díly I - X", "I–XII": a range of Roman numerals, as written.
            let roman = |word: &[char]| !word.is_empty() && word.iter().all(|c| "IVXLCDM".contains(*c));
            let mut back = i;
            while back > 0 && self.chars[back - 1] == ' ' {
                back -= 1;
            }
            let dash_before = back > 0 && matches!(self.chars[back - 1], '-' | '–');
            let numeral_before = dash_before && {
                let mut stop = back - 1;
                while stop > 0 && self.chars[stop - 1] == ' ' {
                    stop -= 1;
                }
                let mut start = stop;
                while start > 0 && self.chars[start - 1].is_alphanumeric() {
                    start -= 1;
                }
                roman(&self.chars[start..stop])
            };
            let mut ahead = end;
            while self.at(ahead) == Some(' ') {
                ahead += 1;
            }
            let numeral_after = matches!(self.at(ahead), Some('-' | '–')) && {
                let mut start = ahead + 1;
                while self.at(start) == Some(' ') {
                    start += 1;
                }
                let mut stop = start;
                while self.at(stop).is_some_and(char::is_alphanumeric) {
                    stop += 1;
                }
                roman(&self.chars[start..stop])
            };
            if numbered || caps_after || numeral_before || numeral_after {
                return None;
            }
        }
        // "A. Lincoln", "Petr K.": an initial with its dot.
        let dotted = digits == end && self.at(end) == Some('.') && self.at(end + 1).is_none_or(|c| !c.is_alphanumeric());
        // "W" alone is "dvojité vé" ("WC" is spelled "vé cé").
        self.out.push_str(if matches!(c, 'W' | 'w') { "dvojité vé" } else { name });
        if digits > end {
            self.out.push(' ');
            return Some(self.number(end, None));
        }
        if dotted {
            end += 1;
            // "A. Lincoln", "Kdo je J. Lennon?": an initial before a name has no pause;
            // after a label or "odpověď" the letter ends its sentence ("Kolo V. Pak kolo A.").
            // "Správná odpověď je B. Paříž je …", "Vitamín C. Ten je …": a letter after an
            // answer's word in its sentence, or after a word it labels, ends it (BF572).
            let ends_after = word_before.as_deref().is_some_and(|word| {
                let word = word.to_lowercase();
                ENDS_ON_A_LETTER.contains(&word.as_str()) || CZECH_LABELS.contains(&word.as_str()) || LABELLED_BY_A_LETTER.contains(&word.as_str())
            });
            let sentence_from = self.chars[..i].iter().rposition(|c| matches!(c, '!' | '?' | '\n') || *c == '.').map_or(0, |at| at + 1);
            let sentence: String = self.chars[sentence_from..i].iter().collect::<String>().to_lowercase();
            let answered = ["odpověď", "správně", "správná", "správný", "správné", "varianta", "možnost"].iter().any(|word| sentence.contains(word));
            // "R. U. R.": another initial follows.
            let initials = self.at(end) == Some(' ') && self.at(end + 1).is_some_and(char::is_uppercase) && self.at(end + 2) == Some('.');
            if sentence_ends(&self.chars[end..]) && !initials && (ends_after || answered || c.is_lowercase() || next_word(&self.chars[end..]).is_none()) {
                self.out.push('.');
            }
            return Some(end);
        }
        // "A-D", "A – D": a range of letters.
        let dash = self.past_space(end);
        if matches!(self.at(dash), Some('-' | '–')) && (dash == end) == (self.at(dash + 1) != Some(' ')) {
            let to = self.past_space(dash + 1);
            let lone = self.at(to).is_some_and(|c| czech::letter_name(c).is_some()) && !glued_at(&self.chars, to + 1);
            // "A-B-C", "A - B - C - D": a chain of points or an order, not a range (BF571).
            // Another dash of the same form makes a chain whatever stands across it ("C - G - Am - F",
            // BF585); one of another form only with a lone letter across it ("Hlasujte – A–D", BF581).
            let form = (self.chars[dash], dash != end);
            let same_form = |at: usize| (self.chars[at], at > 0 && self.chars[at - 1] == ' ') == form;
            let lone_at = |at: Option<usize>| {
                at.is_some_and(|at| {
                    self.at(at).is_some_and(|c| czech::letter_name(c).is_some())
                        && (at == 0 || !self.chars[at - 1].is_alphanumeric())
                        && self.at(at + 1).is_none_or(|c| !c.is_alphanumeric())
                })
            };
            let dash_before = self.chars[..i].iter().rposition(|c| !is_space(*c)).filter(|at| matches!(self.chars[*at], '-' | '–'));
            let chained_before = dash_before.is_some_and(same_form) || lone_at(dash_before.and_then(|at| self.chars[..at].iter().rposition(|c| !is_space(*c))));
            let dash_after = Some(self.past_space(to + 1)).filter(|at| matches!(self.at(*at), Some('-' | '–')));
            let chained_after = dash_after.is_some_and(same_form) || lone_at(dash_after.map(|at| self.past_space(at + 1)));
            let chained = chained_before || chained_after;
            // "G-C", "C-C": only up the alphabet; "I–V", "I - X": Roman numerals, left as written.
            let last = self.at(to).unwrap_or(c);
            let rising = letter_rank(last) > letter_rank(c);
            let roman = "IVX".contains(c) && "IVX".contains(last);
            // "Zápas A - B 2:1", "osa X - Y", "vazba C-H": a pair, not a range (BF574).
            let paired = self.word_before(i).is_some_and(|word| PAIRED_BY.contains(&word.to_lowercase().as_str()))
                || {
                    // "2:1" after the pair: a score, with a digit on both sides of one colon (BF580).
                    let run: Vec<char> = self.chars.get(self.past_space(to + 1)..).unwrap_or_default().iter().take_while(|c| c.is_ascii_digit() || **c == ':').copied().collect();
                    run.iter().filter(|c| **c == ':').count() == 1 && run.first().is_some_and(char::is_ascii_digit) && run.last().is_some_and(char::is_ascii_digit)
                };
            if lone && !chained && rising && !roman && !paired {
                self.out.push_str(" až ");
                return Some(to);
            }
        }
        Some(end)
    }

    /// A Czech unit with no number after "kolik" ("Kolik km měří rovník?"):
    /// its word for many. Where it ends.
    fn asked_unit(&mut self, i: usize) -> Option<usize> {
        if !self.is_czech() || !self.starts_word(i) || self.word_before(i)?.to_lowercase() != "kolik" {
            return None;
        }
        let (unit, end) = self.unit_found(i, true)?;
        self.out.push_str(self.unit_words(unit, Count::Many));
        Some(self.after_unit(unit.symbol, end))
    }

    /// A sign said as a word, or left out, at `i`: "§", "#1", "®", or a
    /// unit's sign with no number before it ("Kolik % lidí"). Where it ends.
    fn sign(&mut self, i: usize) -> Option<usize> {
        let c = self.chars[i];
        let czech = self.is_czech();
        match c {
            '®' | '™' | '©' => {
                // Left out, and a space with it when there would be two.
                let doubled = self.at(i + 1) == Some(' ') && (self.out.is_empty() || self.out.ends_with(' '));
                return Some(i + 1 + usize::from(doubled));
            }
            '§' => {
                let word = if czech { "paragraf" } else { "section" };
                // "Paragraf § 5" says the word once.
                if self.out.trim_end().to_lowercase().ends_with(word) {
                    return Some(i + 1 + usize::from(self.at(i + 1) == Some(' ')));
                }
                self.out.push_str(word);
                if self.at(i + 1).is_some_and(|c| !is_space(c)) {
                    self.out.push(' ');
                }
                return Some(i + 1);
            }
            // "Ca²⁺", "SO₄²⁻": an ion's charge, left as written.
            '²' | '³' | '¹' | '⁰' | '⁴'..='⁹'
                if self.chars[i..].iter().find(|c| !matches!(c, '⁰' | '¹' | '²' | '³' | '⁴'..='⁹')).is_some_and(|c| matches!(c, '⁺' | '⁻')) =>
            {
                return None;
            }
            // "Cl⁻", "OH⁻", "Ca²⁺": a charge with no digit after it, left as written.
            '⁻' if !matches!(self.at(i + 1), Some('⁰' | '¹' | '²' | '³' | '⁴'..='⁹')) => return None,
            // "Slovo¹", "²³⁵U": a footnote or a mass number, left out.
            '²' | '³' | '¹' | '⁰' | '⁴'..='⁹' | '⁻' if !self.raises(i) => {
                const DIGITS: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];
                let digits: String = self.chars[i..].iter().map_while(|c| DIGITS.iter().position(|d| d == c)).map(|d| char::from(b'0' + d as u8)).collect();
                let end = i + digits.len().max(1);
                // "²³⁵U": a mass number, said before its element.
                if self.at(end).is_some_and(char::is_uppercase) {
                    let n: u64 = digits.parse().ok()?;
                    self.out.push_str(&if czech { czech::cardinal(n, None) } else { english::cardinal(n) });
                    self.out.push(' ');
                }
                return Some(end);
            }
            // "10³", "x²": a power after what it raises.
            // "10²³", "10⁻⁶": a longer power, as an ordinal.
            '²' | '³' | '¹' | '⁰' | '⁴'..='⁹' | '⁻' if self.superscript(i).is_some_and(|(_, end)| end > i + 1 || !matches!(c, '²' | '³')) => {
                let (power, end) = self.superscript(i)?;
                if !self.out.ends_with(' ') && !self.out.is_empty() {
                    self.out.push(' ');
                }
                self.out.push_str(&power);
                return Some(end);
            }
            '²' | '³' => {
                let power = match (c, czech) {
                    ('²', true) => "na druhou",
                    ('³', true) => "na třetí",
                    ('²', false) => "squared",
                    _ => "cubed",
                };
                if !self.out.ends_with(' ') && !self.out.is_empty() {
                    self.out.push(' ');
                }
                self.out.push_str(power);
                return Some(i + 1);
            }
            '√' => {
                self.out.push_str(if czech { "odmocnina z " } else { "the square root of " });
                return Some(i + 1 + usize::from(self.at(i + 1) == Some(' ')));
            }
            '#' if self.at(i + 1).is_some_and(|c| c.is_ascii_digit()) => {
                self.out.push_str(if czech { "číslo " } else { "number " });
                return Some(self.number(i + 1, None));
            }
            _ => {}
        }
        if c.is_alphanumeric() || !(i == 0 || is_space(self.chars[i - 1])) {
            return None;
        }
        // "%" only: "ve °C" would want another case.
        let (unit, end) = self.unit_at(i).filter(|(unit, _)| unit.symbol == "%")?;
        // "Uveďte v %." is "v procentech".
        let within = czech && self.word_before(i).is_some_and(|word| ["v", "ve"].contains(&word.to_lowercase().as_str()));
        self.out.push_str(if within { "procentech" } else { self.unit_words(unit, Count::Many) });
        Some(end)
    }

    /// Whether a superscript at `i` raises what is before it: a number, a
    /// variable of one letter ("x²") or a unit ("m²", "cm³").
    fn raises(&self, i: usize) -> bool {
        let word: String = self.chars[..i].iter().rev().take_while(|c| c.is_alphabetic()).collect::<Vec<_>>().into_iter().rev().collect();
        match word.chars().count() {
            0 => i > 0 && matches!(self.chars[i - 1], '0'..='9' | ')'),
            // "x²", "mc²"
            1 | 2 => word.chars().all(char::is_lowercase) || word.chars().count() == 1,
            _ => UNITS.iter().any(|unit| unit.symbol == word),
        }
    }

    /// The power written in superscript digits at `i` ("²³", "⁻⁶") in
    /// words, and where it ends.
    fn superscript(&self, i: usize) -> Option<(String, usize)> {
        const DIGITS: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];
        let negative = self.at(i) == Some('⁻');
        let start = i + usize::from(negative);
        let digits: String = self.chars[start..].iter().map_while(|c| DIGITS.iter().position(|d| d == c)).map(|d| char::from(b'0' + d as u8)).collect();
        let n: u64 = digits.parse().ok()?;
        let end = start + digits.len();
        let minus = if negative { "minus " } else { "" };
        let words = match self.language {
            QuizLanguage::Cs => format!("na {minus}{}", czech::ordinal(n, Form::Instrumental(Gender::Feminine))?),
            QuizLanguage::En => format!("to the power of {minus}{}", english::cardinal(n)),
        };
        Some((words, end))
    }

    /// An operator between numbers at `i`, said as a word: "2 + 2", "3 × 4",
    /// "3x4", "10 / 2", "8 ÷ 2". Where the next thing starts.
    fn operator(&mut self, i: usize) -> Option<usize> {
        let c = self.chars[i];
        let between = |at: Option<char>| at.is_none_or(|c| c.is_ascii_digit() || c == ' ');
        let digit = |at: Option<char>| at.is_some_and(|c| c.is_ascii_digit());
        let tight = i > 0 && digit(self.at(i - 1)) && digit(self.at(i + 1));
        let spaced = i > 1 && self.chars[i - 1] == ' ' && digit(self.at(i - 2)) && self.at(i + 1) == Some(' ') && digit(self.at(i + 2));
        let words = match c {
            // "+420 …", "+5 °C" at the start of a text too.
            '+' if (i > 0 && between(self.at(i - 1)) && between(self.at(i + 1))) || (i == 0 && digit(self.at(i + 1))) => ["plus", "plus"],
            '=' if i > 0 && between(self.at(i - 1)) && between(self.at(i + 1)) => ["rovná se", "equals"],
            '×' if i > 0 && between(self.at(i - 1)) && between(self.at(i + 1)) => ["krát", "times"],
            '&' if i > 0 && between(self.at(i - 1)) && between(self.at(i + 1)) => ["a", "and"],
            '*' | '·' | 'x' if tight || spaced => ["krát", "times"],
            '÷' if tight || spaced => ["děleno", "divided by"],
            '/' if spaced => ["děleno", "divided by"],
            // "skončil 3:2", an answer "2:1": a score, its numbers one after the other.
            ':' if tight && self.a_score(i) => {
                self.out.push_str(if self.is_czech() { " " } else { " to " });
                return Some(self.number(i + 1, None));
            }
            _ => return None,
        };
        let word = words[usize::from(!self.is_czech())];
        let before = if self.out.is_empty() || self.out.ends_with(' ') { "" } else { " " };
        let after = if self.at(i + 1) == Some(' ') { "" } else { " " };
        self.out.push_str(&format!("{before}{word}{after}"));
        // "3x4": the number after a letter does not start a word of its own.
        Some(if tight { self.number(i + 1, None) } else { i + 1 })
    }

    /// A Czech word or abbreviation spelled out letter by letter at `i`:
    /// capitals with no vowel ("ČT", "BBC"), a few others ("DNA"), capitals
    /// with dots ("R.U.R."), and initials before a name ("T. G. Masaryk").
    /// Where it ends; none for anything else.
    fn spelled(&mut self, i: usize) -> Option<usize> {
        let names = |letters: &[char]| letters.iter().map(|c| czech::letter_name(*c)).collect::<Option<Vec<_>>>().map(|names| names.join(" "));
        // "R.U.R.": capitals each with its dot.
        let dotted: Vec<char> = self.chars[i..].chunks(2).take_while(|pair| pair.len() == 2 && pair[0].is_uppercase() && pair[1] == '.').map(|pair| pair[0]).collect();
        let end = i + 2 * dotted.len();
        if dotted.len() >= 2 && self.at(end).is_none_or(|c| !c.is_alphanumeric()) {
            self.out.push_str(&names(&dotted)?);
            if sentence_ends(&self.chars[end..]) {
                self.out.push('.');
            }
            return Some(end);
        }
        // "L. van Beethoven": an initial before a particle of a name.
        if self.at(i + 1) == Some('.') && self.at(i + 2) == Some(' ') && next_word(&self.chars[i + 2..]).is_some_and(|word| NAME_PARTICLES.contains(&word.as_str())) {
            self.out.push_str(czech::letter_name(self.chars[i])?);
            return Some(i + 2);
        }
        // "T. G. Masaryk": two or more initials before a name.
        let initials: Vec<char> =
            self.chars[i..].chunks(3).take_while(|three| three.len() == 3 && three[0].is_uppercase() && three[1] == '.' && three[2] == ' ').map(|three| three[0]).collect();
        let end = i + 3 * initials.len();
        if initials.len() >= 2 && self.at(end).is_some_and(char::is_uppercase) {
            self.out.push_str(&names(&initials)?);
            self.out.push(' ');
            return Some(end);
        }
        let word: String = self.chars[i..].iter().take_while(|c| c.is_alphabetic()).collect();
        let end = i + word.chars().count();
        let beside = |at: Option<char>| at.is_some_and(|c| c.is_alphanumeric() || c == '/' || c == '&');
        if !(2..=5).contains(&word.chars().count()) || !word.chars().all(char::is_uppercase) || beside(self.at(end)) || (i > 0 && beside(self.at(i - 1))) {
            return None;
        }
        // "VÁŽÍ 5 KG": a unit in capitals after a number stays as written.
        let after_number = self.chars[..i].iter().rev().find(|c| !is_space(**c)).is_some_and(char::is_ascii_digit);
        if after_number && UNITS.iter().any(|unit| unit.symbol.to_lowercase() == word.to_lowercase()) {
            return None;
        }
        // "MGR.", "MVDR.": a Czech degree written in capitals with its dot stays as written, as main reads it.
        if self.at(end) == Some('.') && CZECH_DEGREES.contains(&word.as_str()) {
            return None;
        }
        // "MR.", "MR. BEAN": a title in capitals stays as written, as main reads it (BF534).
        if self.at(end) == Some('.') && ["MR", "MRS", "MS"].contains(&word.as_str()) {
            return None;
        }
        // A Roman numeral stays one, but "CD", "XL" or "DC" (`roman`) is spelled.
        let ordinal = self.at(end) == Some('.') && next_word(&self.chars[end + 1..]).is_some_and(|word| word.starts_with(char::is_lowercase));
        let counted = self.word_before(i).as_deref().is_some_and(is_czech_counted);
        let numeral = roman_value(&word).is_some() && (ordinal || counted || !word.contains(['L', 'C', 'D', 'M']));
        if !CZECH_SPELLED.contains(&word.as_str()) && (word.chars().any(is_czech_vowel) || numeral || has_syllabic_consonant(&word)) {
            return None;
        }
        let letters: Vec<char> = word.chars().collect();
        self.out.push_str(&names(&letters)?);
        Some(end)
    }

    /// Czech days written short with a dash between: "Po–Pá" is "pondělí
    /// až pátek". Where it ends.
    fn day_range(&mut self, i: usize) -> Option<usize> {
        const DAYS: [(&str, &str); 7] = [("Po", "pondělí"), ("Út", "úterý"), ("St", "středa"), ("Čt", "čtvrtek"), ("Pá", "pátek"), ("So", "sobota"), ("Ne", "neděle")];
        let day_at = |at: usize| {
            DAYS.iter().find(|(short, _)| {
                let short: Vec<char> = short.chars().collect();
                self.chars.get(at..at + 2) == Some(&short[..]) && self.at(at + 2).is_none_or(|c| !c.is_alphanumeric())
            })
        };
        let (_, first) = day_at(i)?;
        let dash = self.past_space(i + 2);
        if !matches!(self.at(dash), Some('-' | '–')) {
            return None;
        }
        let to = self.past_space(dash + 1);
        let (_, last) = day_at(to)?;
        // "Po - St - Pá": a list of days, not a range (BF575).
        // Only a day across the other dash makes a chain: "Po–Pá – zavřeno So–Ne" (BF581).
        let day_ends_at = |at: usize| at >= 2 && day_at(at - 2).is_some() && (at == 2 || !self.chars[at - 3].is_alphanumeric());
        let chained_before = self.chars[..i].iter().rposition(|c| !is_space(*c)).filter(|at| matches!(self.chars[*at], '-' | '–')).and_then(|at| self.chars[..at].iter().rposition(|c| !is_space(*c))).is_some_and(|at| day_ends_at(at + 1));
        let dash_after = self.past_space(to + 2);
        let chained_after = matches!(self.at(dash_after), Some('-' | '–')) && day_at(self.past_space(dash_after + 1)).is_some();
        if chained_before || chained_after {
            return None;
        }
        self.out.push_str(&format!("{first} až {last}"));
        Some(to + 2)
    }

    /// `at`, or past the one space there.
    fn past_space(&self, at: usize) -> usize {
        if self.at(at) == Some(' ') { at + 1 } else { at }
    }

    /// Whether the number at `i` is written after a "+" (`Some(true)`), or is
    /// a later group of such a number kept apart ("123" of "+420 123 456",
    /// `Some(false)`); none for any other. A "+" right after an operand, a
    /// digit or a closing bracket with or without spaces between, is a
    /// sum's plus ("1 234 567 + 2 345 678", "3+2 345 678", "(1 + 2) + 3 456
    /// 789"), so none; any other is a sign ("+420 …", "Tel.:+420 …").
    fn after_plus(&self, i: usize) -> Option<bool> {
        let mut at = i;
        let mut first = true;
        loop {
            let spaces = self.chars[..at].iter().rev().take_while(|c| is_space(**c)).count();
            at -= spaces;
            match at.checked_sub(1).map(|k| self.chars[k]) {
                Some('+') => {
                    let operand = self.chars[..at - 1].iter().rev().find(|c| !is_space(**c)).is_some_and(|c| c.is_ascii_digit() || matches!(c, ')' | ']' | '}'));
                    return (!operand).then_some(first);
                }
                Some(c) if c.is_ascii_digit() && spaces > 0 => {
                    at -= self.chars[..at].iter().rev().take_while(|c| c.is_ascii_digit()).count();
                    first = false;
                }
                _ => return None,
            }
        }
    }

    /// Whether the "+" before the number at `i` can begin a phone number:
    /// with no word before it ("+420 …", "(+420 …)"), after a phone word
    /// past spaces and punctuation ("Tel.:+420 …", "Volejte „+420 …“",
    /// "Volejte na +420 …", "Telefonní číslo +420 …"), or after a phone
    /// number read apart and a comma or "nebo" ("+420 …, +420 …").
    fn phone_before(&self, i: usize) -> bool {
        let Some(plus) = self.chars[..i].iter().rposition(|c| !is_space(*c)) else {
            return true;
        };
        self.phone_at_plus(plus)
    }

    /// `phone_before` for the "+" at `plus`.
    fn phone_at_plus(&self, plus: usize) -> bool {
        let Some(before) = self.chars[..plus].iter().rposition(|c| !is_space(*c)) else {
            return true;
        };
        let word = self.word_back(plus);
        let joined = if matches!(self.chars[before], ',' | ';') {
            Some(before)
        } else {
            word.as_ref().filter(|(word, _)| CZECH_PHONE_JOINS.contains(&word.as_str())).map(|(_, start)| *start)
        };
        if joined.is_some_and(|at| self.phone_apart_before(at)) {
            return true;
        }
        match word {
            None => true,
            Some((word, _)) if word.is_empty() => false,
            Some(_) => self.names_phone(plus),
        }
    }

    /// The word, lowercased, that ends last before `at` past spaces and
    /// punctuation, and where it starts; an empty word for a digit there,
    /// none for nothing.
    fn word_back(&self, at: usize) -> Option<(String, usize)> {
        let end = self.chars[..at].iter().rposition(|c| c.is_alphanumeric())? + 1;
        let start = self.chars[..end].iter().rposition(|c| !c.is_alphabetic()).map_or(0, |at| at + 1);
        if start == end {
            return Some((String::new(), end));
        }
        Some((self.chars[start..end].iter().collect::<String>().to_lowercase(), start))
    }

    /// Whether the words before `at` name a phone: a phone word, "na" after
    /// one ("Volejte na"), or a number word after one or after a kind of
    /// phone ("Tel. č.", "telefonní číslo", "Volejte na číslo").
    fn names_phone(&self, at: usize) -> bool {
        let Some((word, start)) = self.word_back(at) else {
            return false;
        };
        if CZECH_PHONE_WORDS.contains(&word.as_str()) {
            return true;
        }
        if word == "na" {
            return self.names_phone(start);
        }
        CZECH_NUMBER_WORDS.contains(&word.as_str())
            && (self.word_back(start).is_some_and(|(kind, _)| CZECH_PHONE_KINDS.contains(&kind.as_str())) || self.names_phone(start))
    }

    /// Whether a phone number read apart ends right before `at`: a "+" and
    /// three spaced groups at least, the last not "000", itself in a
    /// phone's place (`phone_at_plus`).
    fn phone_apart_before(&self, at: usize) -> bool {
        let mut end = at;
        let mut groups = Vec::new();
        loop {
            end -= self.chars[..end].iter().rev().take_while(|c| is_space(**c)).count();
            let digits = self.chars[..end].iter().rev().take_while(|c| c.is_ascii_digit()).count();
            if digits == 0 {
                break;
            }
            groups.push(self.chars[end - digits..end].iter().collect::<String>());
            end -= digits;
        }
        let plus = end.checked_sub(1).filter(|&k| self.chars[k] == '+');
        plus.is_some_and(|plus| groups.len() >= 3 && groups.first().is_some_and(|last| last != "000") && self.phone_at_plus(plus))
    }

    /// The digits from `i`, and where they end.
    fn digits(&self, i: usize) -> (String, usize) {
        let digits: String = self.chars.get(i..).unwrap_or_default().iter().take_while(|c| c.is_ascii_digit()).collect();
        let end = i + digits.len();
        (digits, end)
    }

    /// The number at `i` as written, with its thousands grouped by spaces
    /// or dots (Czech, "1.300.000" with two groups at least) or commas
    /// (English), and where it ends. A Czech decimal point is a comma, or a
    /// dot before one or two digits ("3.14").
    fn parse_number(&self, i: usize) -> (Number, usize) {
        let (mut whole, mut end) = self.digits(i);
        let group = if self.is_czech() { [' ', '\u{a0}', '\u{202f}', '\u{2009}'].as_slice() } else { [',', ' ', '\u{a0}', '\u{202f}', '\u{2009}'].as_slice() };
        if whole.len() <= 3 {
            let (start_whole, start_end) = (whole.clone(), end);
            let mut spaced_groups = 0;
            while self.at(end).is_some_and(|c| group.contains(&c)) {
                let spaced = self.at(end) != Some(',');
                let (next, next_end) = self.digits(end + 1);
                if next.len() != 3 {
                    break;
                }
                spaced_groups += usize::from(spaced);
                whole.push_str(&next);
                end = next_end;
            }
            // English groups by spaces only amounts: "10 000 dollars", "81 365
            // fans", "5 400 000". Groups stay apart after a label or a name
            // ("Room 3 100 words", "Boeing 747 400"), a leading zero or a "+"
            // ("Call 0800 123 456").
            if !self.is_czech() && spaced_groups > 0 {
                let before = self.word_before(i);
                let label = before.as_deref().is_some_and(|word| ENGLISH_LABELS.contains(&word));
                // "Boeing 747 400", "Catch 22 500 pages", "Name 3 100 m": a word in
                // capitals before names the number, but "Roughly 6 371 km" counts.
                let named = before.as_deref().is_some_and(|word| {
                    word.starts_with(char::is_uppercase) && (!self.starts_sentence_at(i) || !ENGLISH_STARTS_BEFORE_AMOUNTS.contains(&word))
                });
                let zero = start_whole.len() > 1 && start_whole.starts_with('0');
                let round = whole[start_whole.len()..].chars().all(|c| c == '0');
                // "+1 555 123 4567", "Ocean's 11 150 million": after a "+", or after a
                // number of up to three digits (not "2012 80 000", "UB40 500 000").
                let previous: String = self.chars[..i].iter().rev().skip_while(|c| is_space(**c)).take_while(|c| c.is_alphanumeric()).collect();
                let plus = self.chars[..i].iter().rev().find(|c| !is_space(**c)) == Some(&'+')
                    || (!round && !previous.is_empty() && previous.len() <= 3 && previous.chars().all(|c| c.is_ascii_digit()));
                // One group not "000" is an amount only before a word that counts or a
                // metric unit, or with no word before: "1 250 dollars", "81 365 fans",
                // "Roughly 6 371 km", "8 586 m"; "The 4 100 m relay", "He scored 50 100
                // times" cannot be told, so as written.
                let counts = next_word(&self.chars[end..]).is_some_and(|word| ENGLISH_AMOUNT_NOUNS.contains(&word.as_str()));
                let small_before = before.as_deref().is_none_or(|word| word.starts_with(char::is_lowercase) || ENGLISH_STARTS_BEFORE_AMOUNTS.contains(&word));
                let metric = self.unit_at(end).is_some_and(|(unit, _)| ["km", "m", "cm", "mm", "kg", "g", "t", "l", "ml", "ha", "km²", "km2", "m²", "m2", "m³", "m3"].contains(&unit.symbol));
                let amount = round || counts || before.is_none() && next_word(&self.chars[end..]).is_none() || (metric && small_before && !before.as_deref().is_some_and(|word| ["The", "the"].contains(&word)));
                if label || named || zero || plus || (spaced_groups == 1 && !amount) {
                    (whole, end) = (start_whole.clone(), start_end);
                }
            }
            // "+420 123 456 789", "+1 212 555 0100": a phone number's groups stay apart after a
            // "+", each read on its own; an amount with a sign stays one, told by what follows
            // it, a unit or a counted noun ("+12 345 678 Kč", "+10 500 000 bodů"), by its
            // round last group ("+25 300 000"), or by a word before it that names no phone
            // ("Rozdíl je +1 234 567").
            if self.is_czech() && spaced_groups > 0 {
                let thousands = whole.ends_with("000");
                let words = next_words(&self.chars[end..], 2);
                let words: Vec<&str> = words.iter().map(String::as_str).collect();
                let measured = self.unit_at(end).is_some() || counted::names_a_noun(5, &words);
                let apart = match self.after_plus(i) {
                    Some(true) => spaced_groups >= 2 && !thousands && !measured && self.phone_before(i),
                    Some(false) => true,
                    None => false,
                };
                if apart {
                    (whole, end) = (start_whole, start_end);
                }
            }
            if self.is_czech() && end == i + whole.len() {
                let mut groups = String::new();
                let mut at = end;
                while self.at(at) == Some('.') {
                    let (next, next_end) = self.digits(at + 1);
                    if next.len() != 3 {
                        break;
                    }
                    groups.push_str(&next);
                    at = next_end;
                }
                // "1.300.000", and "10.000" or "1.300 obyvatel" with one group: a decimal has a comma.
                // Czech writes a decimal with a comma, so "5.432" and "8.848"
                // are thousands; but "Pí je 3.142", "π ≈ 3.142" and "0.001"
                // are decimals.
                let constant = self.constant_before(i);
                // "Čas 9.580 s", "6.022 × 10²³": a measured time or a number in powers of ten.
                let timed = self.unit_at(at).is_some_and(|(unit, _)| ["s", "ms", "min"].contains(&unit.symbol));
                let powers = {
                    let next = self.past_space(at);
                    matches!(self.at(next), Some('×' | '·' | '*')) && self.at(self.past_space(next + 1)) == Some('1') && self.at(self.past_space(next + 1) + 1) == Some('0')
                };
                // "Hodina má 3.600 s", "1.000 × 10": hundreds are thousands.
                let round = groups.ends_with("00");
                let decimal = whole.len() == 1 && groups.len() == 3 && (whole == "0" || constant || ((timed || powers) && !round));
                let one_group = groups.len() == 3 && !decimal;
                if (groups.len() >= 6 || one_group) && self.at(at).is_none_or(|c| !c.is_ascii_digit()) {
                    whole.push_str(&groups);
                    end = at;
                }
            }
        }
        let fraction = |at: usize| self.at(at).is_some_and(|c| c.is_ascii_digit()).then(|| self.digits(at));
        let point = match (self.language, self.at(end)) {
            (QuizLanguage::Cs, Some(',')) | (QuizLanguage::En, Some('.')) => fraction(end + 1),
            (QuizLanguage::Cs, Some('.')) => fraction(end + 1).filter(|(digits, after)| {
                (digits.len() != 3 || whole.len() == 1)
                    && !(self.at(*after) == Some('.') && self.at(self.past_space(after + 1)).is_some_and(|c| c.is_ascii_digit()))
                    && !self.clock_shaped(&whole, digits, *after, i)
            }),
            _ => None,
        };
        if let Some((fraction, fraction_end)) = point {
            if let Ok(n) = whole.parse() {
                return (Number::Decimal(n, fraction), fraction_end);
            }
        }
        if whole.len() > MAX_DIGITS || (whole.len() > 1 && whole.starts_with('0')) {
            return (Number::Digits(whole), end);
        }
        (whole.parse().map_or(Number::Digits(whole), Number::Whole), end)
    }

    fn cardinal(&self, number: &Number, gender: Option<Gender>) -> String {
        match (number, self.language) {
            (Number::Whole(n), QuizLanguage::Cs) => czech::cardinal(*n, gender),
            (Number::Whole(n), QuizLanguage::En) => english::cardinal(*n),
            (Number::Decimal(n, fraction), QuizLanguage::Cs) => czech::decimal(*n, fraction),
            (Number::Decimal(n, fraction), QuizLanguage::En) => english::decimal(*n, fraction),
            (Number::Digits(digits), QuizLanguage::Cs) => czech::digits(digits),
            (Number::Digits(digits), QuizLanguage::En) => english::digits(digits),
        }
    }

    fn unit_words(&self, unit: &Unit, count: Count) -> &'static str {
        match self.language {
            QuizLanguage::Cs => unit.czech[count as usize],
            QuizLanguage::En => unit.english[usize::from(count != Count::One)],
        }
    }

    /// Whether the numbers either side of the mark at `mark` are a score:
    /// one to three digits each, a word that tells a score in the four
    /// words before ("skončil 3:2", "Prohrál 3-6, 4-6", "won 3-1"), and no
    /// unit or counted word after them ("Zápas trval 3-4 hodiny").
    fn a_score(&self, mark: usize) -> bool {
        let dash = self.at(mark) != Some(':');
        let left_start = self.chars[..mark].iter().rposition(|c| !c.is_ascii_digit()).map_or(0, |at| at + 1);
        let right_end = self.chars[mark + 1..].iter().position(|c| !c.is_ascii_digit()).map_or(self.chars.len(), |at| mark + 1 + at);
        let short = |len: usize| (1..=3).contains(&len);
        if !short(mark - left_start) || !short(right_end - mark - 1) || self.at(right_end).is_some_and(|c| c.is_alphanumeric()) {
            return false;
        }
        let rest = &self.chars[right_end..];
        // After a score word a colon score stands before any word ("4:2 po
        // prodloužení"); a dash only before a mark, the end or a closed list
        // ("vyhráli 3-1 v Praze"), shorter when it rises, as "5-6 po sobě", "2-3
        // a někdy 4" are ranges.
        let after_ok = self.unit_at(right_end).is_none()
            && !matches!(self.at(self.past_space(right_end)), Some('%' | '°'))
            && next_word(rest).is_none_or(|word| {
                let word = word.to_lowercase();
                // "in 4:4 time": a measure.
                if !dash {
                    return word != "time";
                }
                let rising = self.chars[left_start..mark].iter().collect::<String>().parse::<u32>().ok() < self.chars[mark + 1..right_end].iter().collect::<String>().parse::<u32>().ok();
                // "won 3-1 thanks to": in English a falling score stands before any
                // word but a counted one ("lost 5-3 times").
                if self.language == QuizLanguage::En && !rising {
                    return !ENGLISH_COUNTED_AFTER_A_RANGE.contains(&word.as_str()) && !ENGLISH_AMOUNT_NOUNS.contains(&word.as_str());
                }
                (if rising { AFTER_A_RISING_SCORE } else { AFTER_A_SCORE }).contains(&word.as_str())
            });
        if !after_ok {
            return false;
        }
        // Only the text since the sentence began, at most 80 characters back.
        let from = left_start.saturating_sub(80);
        let before: String = self.chars[from..left_start].iter().collect::<String>().to_lowercase();
        // "Výsledek hledejte na straně 12-13": a label between names the numbers.
        let words: Vec<&str> = before.split(|c: char| !c.is_alphabetic()).filter(|word| !word.is_empty()).rev().take(4).collect();
        let score = words.iter().position(|word| SCORE_WORDS.contains(word));
        score.is_some_and(|at| !words[..at].iter().any(|word| CZECH_LABELS.contains(word) || ENGLISH_LABELS.contains(word)))
    }

    /// Whether "s" after the number ending at `i`, before `rest`, is
    /// seconds: before nothing or a mark ("Kolik minut je 1800 s?"), and,
    /// with a space before it, before a closed list of words: Czech "a",
    /// "nebo", "na", "do", "po", "před", "času", "než" ("30 s na odpověď"),
    /// a comparative after "o" ("o 2 s rychlejší"), English "to", "per",
    /// "left" and the like ("30 s to answer"). Before any other word it is
    /// left as written, since it may be the preposition ("za 5 s tebou").
    /// Not seconds: an English "s" glued to digits ("747s"), a number that
    /// names something ("Model 3 s"), a year ("v roce 1970 s jeho pomocí")
    /// and a latitude ("50.087 s. š.").
    fn seconds(&self, i: usize, rest: &[char]) -> bool {
        let start = self.chars[..i].iter().rposition(|c| !(c.is_ascii_digit() || matches!(c, ',' | '.'))).map_or(0, |at| at + 1);
        let before_word = self.word_before(start);
        let before = before_word.as_deref().map(str::to_lowercase);
        let number: String = self.chars[start..i].iter().collect();
        let instrumental = |word: &str| ["ou", "em", "ím", "ým", "mi", "ní"].iter().any(|end| word.ends_with(end));
        // "Kolik s má minuta?": no number, asked about; but "Kolik s sebou".
        if number.is_empty() {
            return next_word(rest).is_none_or(|word| !(word.starts_with(char::is_uppercase) || instrumental(&word)));
        }
        // "50.087 s. š., 14.421 v. d.": a latitude.
        if rest.first() == Some(&'.') {
            let after: String = rest[1..].iter().skip_while(|c| is_space(**c)).take_while(|c| c.is_alphabetic()).collect();
            if ["š", "j"].contains(&after.as_str()) {
                return false;
            }
        }
        let four_digits = number.len() == 4 && number.chars().all(|c| c.is_ascii_digit());
        let a_year = four_digits && (1000..=2100).contains(&number.parse::<u32>().unwrap_or(0));
        let year = before.as_deref().is_some_and(|word| ["roce", "roku", "rok", "year"].contains(&word))
            || (four_digits && before.as_deref().is_some_and(|word| ["v", "ve", "od", "do", "in", "since"].contains(&word)))
            || (a_year && self.language == QuizLanguage::En);
        if year {
            return false;
        }
        let spaced = self.at(i).is_some_and(is_space);
        // "iPhone 5s", "Two 747s", "B-52s": in English an "s" right after digits is a plural.
        if !spaced && self.language == QuizLanguage::En {
            return false;
        }
        // "iPhone 5s", "Galaxy S10 5s", "Hity 90s", "(1980s)": glued to a product's
        // name or a round decade, an "s" is no time ("Čas 5s" is), as main reads it.
        let glued_name = before_word
            .as_deref()
            .is_some_and(|word| word.chars().skip(1).any(char::is_uppercase) || (word.starts_with(char::is_uppercase) && !self.starts_sentence_at(start)));
        let decade = matches!(number.len(), 2 | 4) && number.ends_with('0') && number.chars().all(|c| c.is_ascii_digit());
        if !spaced && (glued_name || decade) {
            return false;
        }
        let Some(word) = next_word(rest) else {
            // "1990 s 15 miliony"
            return rest.iter().find(|c| !is_space(**c)).is_none_or(|c| !c.is_alphanumeric());
        };
        // "Model 3 s větší baterií", "Tým 2 s celkem", "iPhone 5 s and": a number
        // that names something, with a word after it, is no time.
        let named = before_word.as_deref().is_some_and(|word| {
            word.chars().any(char::is_uppercase) && (!self.starts_sentence_at(start) || CZECH_LABELS.contains(&word) || ENGLISH_LABELS.contains(&word))
        }) || before_word.as_deref().is_some_and(|word| word.chars().skip(1).any(char::is_uppercase));
        if !spaced || named {
            return false;
        }
        let lower = word.to_lowercase();
        if self.language == QuizLanguage::En {
            // "30 s to answer", "5 s over Bolt", "3 s per lap".
            return ["to", "and", "or", "per", "left", "remaining", "over", "ahead", "behind", "faster", "slower", "later", "earlier", "each", "before", "after"]
                .contains(&lower.as_str());
        }
        // "10 s na odpověď", "30 s času", "5 s po startu"; any other word after "s"
        // may make it the preposition ("s tebou", "s dětmi"), left as written.
        let after = ["a", "nebo", "na", "do", "po", "před", "času", "než"].contains(&lower.as_str());
        // "o 2 s rychlejší", but "2 s lepší kamerou".
        let comparative = before.as_deref() == Some("o")
            && (lower.ends_with("ší") || lower.ends_with("ěji") || lower == "déle")
            && next_words(rest, 2).get(1).is_none_or(|next| !instrumental(next));
        // "Za 5 s začínáme", "pod 10 s zaběhl": after "za" or "pod", before a verb
        // in a form no noun after the preposition "s" takes.
        let verb = before.as_deref().is_some_and(|word| ["za", "pod"].contains(&word))
            && word.starts_with(char::is_lowercase)
            && ["me", "te", "l", "la", "lo", "li", "ly", "ne", "ná"].iter().any(|end| lower.ends_with(end));
        after || comparative || verb
    }

    /// The unit written at `i` after a number, one space before it allowed,
    /// and where it ends.
    fn unit_at(&self, i: usize) -> Option<(&'static Unit, usize)> {
        self.unit_found(i, false)
    }

    /// `unit_at`; `asked` right after "kolik", where a capital unit that is also a
    /// word ("V", "A") is the unit before a verb or at the end ("Kolik V má
    /// zásuvka?", "Kolik V.", "Kolik A?"; "A" with nothing, "?" or "!" after it), but the word before a name or a joining word
    /// ("Kolik V Praze žije lidí?", "Kolik A a B").
    fn unit_found(&self, i: usize, asked: bool) -> Option<(&'static Unit, usize)> {
        let start = if matches!(self.at(i), Some(' ' | '\u{a0}' | '\u{202f}')) { i + 1 } else { i };
        let asked_units = if asked { ASKED_UNITS } else { &[] };
        UNITS.iter().chain(asked_units).find_map(|unit| {
            let end = start + unit.symbol.chars().count();
            let written = self.chars.get(start..end)?.iter().copied().eq(unit.symbol.chars());
            let alone = !unit.symbol.ends_with(char::is_alphabetic) || self.at(end).is_none_or(|c| !c.is_alphanumeric());
            let rest = &self.chars[end..];
            // "Maroon 5 ft. Christina Aguilera": "featuring", left as written.
            let featuring = unit.symbol == "ft" && rest.first() == Some(&'.') && next_word(&rest[1..]).is_some_and(|word| word.starts_with(char::is_uppercase));
            // "Škoda 1000 MB", "Tatra 815 V": after a name, letters in capitals name a
            // model, not a unit.
            let number_start = self.chars[..i].iter().rposition(|c| !(c.is_ascii_digit() || matches!(c, ',' | '.'))).map_or(0, |at| at + 1);
            let model = ["MB", "GB", "W", "V", "kW"].contains(&unit.symbol)
                && number_start < i
                && self.word_before(number_start).is_some_and(|word| is_name(&word) && (!self.starts_sentence_at(number_start) || CZECH_MAKERS.contains(&word.as_str())));
            // "Born in 1990 in. London": a year takes no inches.
            let number: String = self.chars[number_start..i].iter().collect();
            let year = unit.symbol == "in." && number.len() == 4 && number.parse::<u32>().is_ok_and(|year| (1000..=2100).contains(&year));
            let a_word = featuring
                || model
                || year
                || if unit.symbol == "s" {
                    !self.seconds(i, rest)
                } else {
                    let capital = asked && unit.symbol.starts_with(char::is_uppercase);
                    let ambiguous = AMBIGUOUS_UNITS.contains(&unit.symbol) || asked_units.iter().any(|asked| asked.symbol == unit.symbol);
                    let a_verb = next_word(rest).is_none_or(|word| {
                        word.starts_with(char::is_lowercase) && !["a", "i", "nebo", "či", "ani", "jako", "až"].contains(&word.as_str())
                    });
                    // "Kolik A?" ends with the unit, but "Kolik A. Dvořák", "Kolik A, B a C?" go on
                    // with a letter; "V" is the unit before any mark ("Kolik V, když …", "Kolik V.").
                    let at_end = rest.iter().find(|c| !is_space(**c)).is_none_or(|c| matches!(c, '?' | '!'));
                    let goes_on = capital && unit.symbol == "A" && next_word(rest).is_none() && !at_end;
                    ambiguous && (next_word(rest).is_some() || goes_on) && !(capital && a_verb && !goes_on)
                };
            (written && alone && !a_word).then_some((unit, end))
        })
    }

    /// The fraction written at `i`: its sign ("½") or digits with a slash
    /// ("1/2", not part of a date "1/2/2020"), and where it ends. Written
    /// with a slash it is a fraction only where the text says a quantity
    /// (`says_a_quantity`); elsewhere it stays as main reads it ("Kapitola
    /// 3/4", "Otázka č. 1/2").
    fn fraction_at(&self, i: usize) -> Option<(&'static Fraction, usize)> {
        self.fraction_written(i, false)
    }

    /// `fraction_at`, after a whole number ("3 1/2"), where a fraction is
    /// what it can only be.
    fn fraction_after_whole(&self, i: usize) -> Option<(&'static Fraction, usize)> {
        self.fraction_written(i, true)
    }

    fn fraction_written(&self, i: usize, after_whole: bool) -> Option<(&'static Fraction, usize)> {
        let c = self.at(i)?;
        if let Some(fraction) = FRACTIONS.iter().find(|fraction| fraction.sign == c) {
            return Some((fraction, i + 1));
        }
        let end = i + 3;
        let slashed = |at: Option<char>| at.is_some_and(|c| c.is_ascii_digit() || c == '/');
        if slashed(self.at(end)) || (i > 0 && slashed(self.at(i - 1))) {
            return None;
        }
        let written: String = self.chars.get(i..end)?.iter().collect();
        let fraction = FRACTIONS.iter().find(|fraction| fraction.written == written)?;
        // "Otázka 3/4:", "Kolo 1/2", "Body: 3/4", "(1/3)", "[1/3]": one of so many,
        // not a fraction; "ve 3/4 taktu" a time signature. Said as main says them.
        let before: Vec<char> = self.chars[i.saturating_sub(40)..i].iter().rev().copied().collect();
        let mark_before = before.iter().find(|c| !is_space(**c)).copied();
        let bracket = matches!(mark_before, Some('(' | '[' | '#'));
        let word: String = before.iter().skip_while(|c| !c.is_alphabetic()).take_while(|c| c.is_alphabetic()).collect::<String>().chars().rev().collect::<String>().to_lowercase();
        let marks_only = before.iter().take_while(|c| !c.is_alphabetic()).all(|c| is_space(*c) || matches!(c, ':' | '(' | '#' | '.'));
        let labelled = marks_only && (FRACTION_LABELS.contains(&word.as_str()) || ["č", "no", "nr", "číslo", "number"].contains(&word.as_str()));
        let after = self.chars[end..].iter().position(|c| !is_space(*c)).map(|at| end + at);
        let mark_after = after.and_then(|at| self.at(at));
        let closes = matches!(mark_after, Some(':' | ')' | ']'));
        let next: String = self.chars[self.past_space(end)..].iter().take_while(|c| c.is_alphabetic()).collect::<String>().to_lowercase();
        let signature = next.starts_with("takt") || next == "time";
        if bracket || labelled || closes || signature {
            return None;
        }
        (after_whole || self.says_a_quantity(i, end, mark_before, mark_after, &next)).then_some((fraction, end))
    }

    /// Whether the text says the fraction written from `i` to `end` is a
    /// quantity: it is the whole text (an answer "1/2"), stands by a sign
    /// of a sum, in a list of amounts ("Seřaďte: 0,5; 1/4; 75 %"), after
    /// "je"/"is"/"než", or before "z"/"of", a unit or a noun it measures
    /// ("1/2 litru", "3/4 of a mile").
    fn says_a_quantity(&self, i: usize, end: usize, mark_before: Option<char>, mark_after: Option<char>, next: &str) -> bool {
        let alone = mark_before.is_none() && self.chars[end..].iter().all(|c| is_space(*c) || matches!(c, '.' | '?' | '!'));
        let sign = |c: Option<char>| c.is_some_and(|c| matches!(c, '+' | '−' | '-' | '–' | '×' | '*' | '=' | '·' | '÷' | '<' | '>'));
        let listed = matches!(mark_before, Some(':' | ';' | ',')) && matches!(mark_after, Some(',' | ';'));
        let said = self.word_before(i).is_some_and(|word| ["je", "jsou", "než", "is", "are", "than", "equals"].contains(&word.to_lowercase().as_str()));
        let of = ["z", "ze", "of"].contains(&next) || (!self.is_czech() && ["a", "an"].contains(&next));
        let measured = QUANTITY_NOUNS.contains(&next) || (!next.is_empty() && self.unit_at(end).is_some());
        alone || sign(mark_before) || sign(mark_after) || listed || said || of || measured
    }

    /// A fraction's words, alone (`0`) or after a whole number (`1`).
    fn fraction_words(&self, fraction: &Fraction, after_whole: usize) -> &'static str {
        match self.language {
            QuizLanguage::Cs => fraction.czech[after_whole],
            QuizLanguage::En => fraction.english[after_whole],
        }
    }

    /// Reads the number at `i`, with what belongs to it: a date or time it
    /// is part of, an ordinal's ending, a fraction, a unit after it, or
    /// `currency` written before it.
    fn number(&mut self, i: usize, currency: Option<&'static Unit>) -> usize {
        if currency.is_none() {
            if let Some(next) = self.version(i).or_else(|| self.iso_date(i)).or_else(|| self.date(i)).or_else(|| self.time(i)) {
                return next;
            }
            if let Some((fraction, end)) = self.fraction_at(i) {
                self.out.push_str(self.fraction_words(fraction, 0));
                return self.unit_after_fraction(end).unwrap_or(end);
            }
        }
        let (number, mut end) = self.parse_number(i);
        if currency.is_none() {
            if let Some(next) = self.ordinal(&number, i, end).or_else(|| self.decade(&number, i, end)) {
                return next;
            }
        }
        if let Some(next) = currency.and_then(|currency| self.scaled(&number, end, currency)) {
            return next;
        }
        // "100,- Kč", or "100,-" alone: whole crowns.
        let priced = self.is_czech() && self.at(end) == Some(',') && self.at(end + 1) == Some('-');
        if priced {
            end += 2;
        }
        let crown = || priced.then(|| UNITS.iter().find(|unit| unit.symbol == "Kč")).flatten().map(|unit| (unit, end));
        if let Some((unit, unit_end)) = currency.map(|currency| (currency, end)).or_else(|| self.unit_at(end)).or_else(crown) {
            return self.counted(&number, unit, unit_end);
        }
        // "24k gold", "14k zlata": carats, not thousands.
        if self.at(end) == Some('k') && self.at(end + 1).is_none_or(|c| !c.is_alphanumeric()) && matches!(number, Number::Whole(_)) {
            // "24k-gold", "14k white gold": "gold" in the next two words, or after a hyphen.
            let from = if self.at(end + 1) == Some('-') { end + 2 } else { end + 1 };
            let text: String = self.chars[from..].iter().take(40).collect::<String>().to_lowercase();
            let mut next = text.split(|c: char| !c.is_alphabetic()).filter(|word| !word.is_empty());
            let (first, second) = (next.next().unwrap_or_default(), next.next().unwrap_or_default());
            if [first, second].iter().any(|word| word.starts_with("gold") || word.starts_with("zlat")) {
                let carats = if self.is_czech() { "karátů" } else { "karat" };
                self.out.push_str(&format!("{} {carats}", self.cardinal(&number, None)));
                return end + 1;
            }
            // "4k TV", "8k video": the resolution's letter.
            if matches!(number, Number::Whole(4 | 8)) && ["tv", "video", "display", "monitor", "resolution", "rozlišení", "televize", "televizor"].contains(&first) {
                self.out.push_str(&format!("{} K", self.cardinal(&number, None)));
                return end + 1;
            }
        }
        // "2.5k": thousands.
        if let Some((word, suffix_end)) = currency.is_none().then(|| self.scale_suffix(end)).flatten() {
            let words = match self.language {
                QuizLanguage::Cs => {
                    let thousand = UNITS.iter().find(|unit| unit.symbol == "tis.").map_or("tisíc", |unit| self.unit_words(unit, number.count()));
                    format!("{} {thousand}", self.cardinal(&number, Some(Gender::Masculine)))
                }
                QuizLanguage::En => format!("{} {word}", self.cardinal(&number, None)),
            };
            self.out.push_str(&words);
            return suffix_end;
        }
        let words = match (&number, self.language) {
            (Number::Whole(n), QuizLanguage::En) if end - i == 4 => english::year(*n).unwrap_or_else(|| english::cardinal(*n)),
            // "1 rok", "2 hodiny": the noun after it sets its gender.
            // "Otázka 1 zní" names the question: the number stays as it is said alone.
            (Number::Whole(n @ (1 | 2)), QuizLanguage::Cs) => {
                let before = self.word_before(i);
                // "1–2 měsíce", "2 - 3 hodiny": the first of a range agrees with the noun
                // after the second ("jeden až dva měsíce", "dvě až tři hodiny").
                let dash = self.past_space(end);
                let range_end = matches!(self.at(dash), Some('-' | '–'))
                    .then(|| self.digits(self.past_space(dash + 1)))
                    .filter(|(digits, right_end)| !digits.is_empty() && self.at(*right_end).is_none_or(|c| !c.is_alphanumeric() && c != '.' && c != ','))
                    .map(|(_, right_end)| right_end);
                let words = next_words(&self.chars[range_end.unwrap_or(end)..], 2);
                let words: Vec<&str> = words.iter().map(String::as_str).take_while(|word| word.starts_with(char::is_lowercase)).collect();
                // "Otázka 1 zní", "ČT 1 uvádí": a label or an acronym names, not counts.
                let acronym = before.as_deref().is_some_and(|word| word.chars().count() >= 2 && word.chars().all(char::is_uppercase));
                // "Ne, Praha 1 má hrad", "Vinnetou 2": a name mid-sentence names too.
                let name = before.as_deref().is_some_and(|word| is_name(word) && !self.starts_sentence_at(i));
                let label = acronym || name || before.as_deref().is_some_and(|word| CZECH_LABELS.contains(&word.to_lowercase().as_str()));
                let preposition = before.as_deref().filter(|word| counted::is_preposition(word));
                (!label || counted::names_a_noun(*n, &words))
                    .then(|| if *n == 1 && range_end.is_some() { counted::one_before_a_range(preposition, &words) } else { counted::one_or_two(*n, preposition, &words) })
                    .flatten()
                    .map_or_else(|| self.cardinal(&number, None), str::to_owned)
            }
            _ => self.cardinal(&number, None),
        };
        self.out.push_str(&words);
        // "2½", "2 1/2"
        let fraction_start = if self.at(end) == Some(' ') { end + 1 } else { end };
        if let Some((fraction, fraction_end)) = self.fraction_after_whole(fraction_start).filter(|_| matches!(number, Number::Whole(_))) {
            self.out.push(' ');
            self.out.push_str(self.fraction_words(fraction, 1));
            return self.unit_after_fraction(fraction_end).unwrap_or(fraction_end);
        }
        // "iPhone 5s", "Two 747s", "B-52s": in English an "s" right after the digits
        // makes the number a plural ("fives", "sixes").
        if self.language == QuizLanguage::En && self.at(end) == Some('s') && self.at(end + 1).is_none_or(|c| !c.is_alphanumeric()) {
            self.out.push_str(if self.out.ends_with('x') { "es" } else if self.out.ends_with('y') { "" } else { "s" });
            if self.out.ends_with('y') {
                self.out.pop();
                self.out.push_str("ies");
            }
            return end + 1;
        }
        // "3D", "4K", "2x", "5pm", "1e6": the letters said on their own; a Czech
        // word of three letters or more ("9krát", "15letý") stays one word.
        if self.at(end).is_some_and(char::is_alphabetic) {
            let letters: String = self.chars[end..].iter().take_while(|c| c.is_alphanumeric()).collect();
            let a_word = self.language == QuizLanguage::Cs
                && letters.chars().count() >= 3
                && letters.chars().all(|c| c.is_alphabetic() && c.is_lowercase())
                && letters.chars().any(|c| "aeiouyáéěíóúůý".contains(c));
            // "49ers", "76ers": the team's name, one word ("forty-niners").
            let ers = self.language == QuizLanguage::En && letters == "ers";
            if ers {
                if self.out.ends_with('e') {
                    self.out.pop();
                }
                return end;
            }
            if !a_word {
                self.out.push(' ');
                return end;
            }
        }
        self.range(end, number.value(), false)
    }

    /// `number` of `unit` that ends at `end`: "5 km", "3,50 Kč" ("tři koruny
    /// padesát"), "5 mil. Kč". Where the next thing starts.
    fn counted(&mut self, number: &Number, unit: &'static Unit, mut end: usize) -> usize {
        match number {
            // Cents with a leading zero ("5,05 Kč") or no whole units ("0,50 Kč")
            // read as the decimal, as main does: "pět korun pět" sounds like 5,50
            // (BF487).
            Number::Decimal(whole, cents) if unit.money && cents.len() == 2 && *whole > 0 && (cents == "00" || !cents.starts_with('0')) => {
                let whole_words = self.cardinal(&Number::Whole(*whole), Some(unit.gender));
                self.out.push_str(&format!("{whole_words} {}", self.unit_words(unit, Count::of(*whole))));
                let cents: u64 = cents.parse().unwrap_or(0);
                if cents > 0 {
                    let cents = self.cardinal(&Number::Whole(cents), None);
                    self.out.push(' ');
                    self.out.push_str(&cents);
                }
            }
            _ => {
                let words = self.cardinal(number, Some(unit.gender));
                self.out.push_str(&format!("{words} {}", self.unit_words(unit, number.count())));
                // A unit of a unit ("5 mil. Kč") counts as many.
                if let Some((then, then_end)) = self.unit_at(end).filter(|_| SCALES.contains(&unit.symbol)) {
                    self.out.push(' ');
                    self.out.push_str(self.unit_words(then, Count::Many));
                    end = then_end;
                }
            }
        }
        self.after_unit(unit.symbol, end)
    }

    /// After a unit `symbol` that ends at `end`: its dot ends a sentence
    /// when one ends there, and a dot after a unit before a word in small
    /// letters is the unit's, not a sentence's ("5 km. dlouhá").
    fn after_unit(&mut self, symbol: &str, end: usize) -> usize {
        if symbol.ends_with('.') {
            if sentence_ends(&self.chars[end..]) {
                self.out.push('.');
            }
            return end;
        }
        // "6 ft. 2 in.", "1 min. 20 s": a dot before a number and its unit is the
        // unit's too; "Běžel 10 km. 2 dny pak" ends a sentence.
        let number_after = ["ft", "lb", "lbs", "oz", "yd", "min", "mi"].contains(&symbol)
            && self.chars.get(end + 1..).is_some_and(|rest| {
                let digits = rest.iter().position(|c| !is_space(*c)).map_or(rest.len(), |at| at);
                let number_end = end + 1 + digits + rest[digits..].iter().take_while(|c| c.is_ascii_digit()).count();
                rest.first().is_some_and(|c| is_space(*c)) && rest.get(digits).is_some_and(char::is_ascii_digit) && self.unit_at(number_end).is_some()
            });
        if self.at(end) == Some('.') && (number_after || next_word(&self.chars[end + 1..]).is_some_and(|word| word.starts_with(char::is_lowercase))) {
            return end + 1;
        }
        end
    }

    /// A Czech unit after a fraction, in the genitive as after a decimal
    /// ("1/2 l" is "půl litru", "2 1/2 l" "dva a půl litru", "1/2 Kč" "půl
    /// koruny"), and a scale with money after it ("1/2 mil. Kč" is "půl
    /// milionu korun"). Where it ends; none when no unit follows, or in
    /// English, where it stays as written.
    fn unit_after_fraction(&mut self, end: usize) -> Option<usize> {
        if !self.is_czech() {
            return None;
        }
        let (unit, unit_end) = self.unit_at(end)?;
        self.out.push(' ');
        self.out.push_str(self.unit_words(unit, Count::Fraction));
        if SCALES.contains(&unit.symbol) {
            if let Some((money, money_end)) = self.unit_at(unit_end).filter(|(money, _)| money.money) {
                self.out.push(' ');
                self.out.push_str(self.unit_words(money, Count::Many));
                return Some(self.after_unit(money.symbol, money_end));
            }
        }
        Some(self.after_unit(unit.symbol, unit_end))
    }

    /// Money with a scale after it, "$5 mil." or "$1 million": "pět milionů
    /// dolarů", "one million dollars". Where it ends; none without one.
    fn scaled(&mut self, number: &Number, end: usize, currency: &'static Unit) -> Option<usize> {
        let (scale, gender, scale_end) = match self.language {
            QuizLanguage::Cs => {
                let (unit, scale_end) = self.unit_at(end).filter(|(unit, _)| SCALES.contains(&unit.symbol))?;
                (self.unit_words(unit, number.count()).to_string(), Some(unit.gender), scale_end)
            }
            QuizLanguage::En => match next_word(&self.chars[end..]).filter(|word| ENGLISH_SCALES.contains(&word.as_str())) {
                Some(word) => {
                    let start = self.chars[end..].iter().position(|c| !is_space(*c)).map_or(end, |at| end + at);
                    (word.clone(), None, start + word.chars().count())
                }
                None => {
                    let (word, suffix_end) = self.scale_suffix(end)?;
                    (word.to_string(), None, suffix_end)
                }
            },
        };
        let words = self.cardinal(number, gender);
        self.out.push_str(&format!("{words} {scale} {}", self.unit_words(currency, Count::Many)));
        let symbol = if self.chars[..scale_end].ends_with(&['.']) { "." } else { "" };
        Some(self.after_unit(symbol, scale_end))
    }

    /// A scale written right after a number, "2.5k" or "£5m": its English
    /// word and where it ends. Czech has only "k" ("m" is a metre).
    fn scale_suffix(&self, end: usize) -> Option<(&'static str, usize)> {
        let suffixes: &[(&str, &str)] = if self.is_czech() { &[("k", "thousand")] } else { &[("bn", "billion"), ("k", "thousand"), ("m", "million")] };
        suffixes.iter().find_map(|(suffix, word)| {
            let suffix_end = end + suffix.len();
            let written = self.chars.get(end..suffix_end)?.iter().copied().eq(suffix.chars());
            (written && self.at(suffix_end).is_none_or(|c| !c.is_alphanumeric())).then_some((*word, suffix_end))
        })
    }

    /// After a number `left` ending at `end`: a dash to another number.
    /// "1914–1918", "1939–45" and "10 - 15 %" are ranges, read with "až"
    /// or "to"; one down to a smaller number is a range only before Christ
    /// ("264–146 př. n. l."), else spaced a subtraction ("100 - 1") and
    /// tight a score that stays ("112–108"); "10 - 3" between small numbers
    /// (or before "=") is one too, and "4-3-3" a chain that stays. Where
    /// to go on.
    fn range(&mut self, end: usize, left: Option<u64>, time: bool) -> usize {
        let dash = self.past_space(end);
        let spaced_before = dash != end;
        let Some(mark) = self.at(dash).filter(|c| matches!(c, '-' | '−' | '–' | '—')) else { return end };
        let to = self.past_space(dash + 1);
        let spaced_after = to != dash + 1;
        let (right, _) = self.digits(to);
        if right.is_empty() || (matches!(mark, '-' | '−') && spaced_before != spaced_after) || (mark == '−' && !spaced_before) {
            return end;
        }
        let spaced = spaced_before && spaced_after;
        let (_, right_end) = self.digits(to);
        // "4-3-3": a chain of numbers, not a range.
        let left_start = self.chars[..end].iter().rposition(|c| !c.is_ascii_digit()).map_or(0, |at| at + 1);
        let chained = |at: usize, step: isize| {
            let next = at.checked_add_signed(step);
            matches!(self.at(at), Some('-' | '–')) && next.and_then(|next| self.at(next)).is_some_and(|c| c.is_ascii_digit())
        };
        if !spaced && (chained(right_end, 1) || left_start.checked_sub(1).is_some_and(|at| chained(at, -1))) {
            return end;
        }
        // "pH 6.00 - 8.00", "Skóre 6.00-8.00": a Czech dotted number read as main reads it
        // (`clock_shaped`, BF537) on either side; its dash as main has it too: a pause,
        // "až" unspaced or after an en dash, "minus" only before "=" (BF536).
        let tail = |at: usize| self.at(at) == Some('.') && self.at(at + 1).is_some_and(|c| c.is_ascii_digit());
        let dotted_left = left_start >= 2 && tail(left_start - 1) && self.at(left_start - 2).is_some_and(|c| c.is_ascii_digit());
        if self.is_czech() && !time && (dotted_left || tail(right_end)) {
            let after = if tail(right_end) { self.digits(right_end + 1).1 } else { right_end };
            if spaced && matches!(mark, '-' | '−') {
                if self.at(self.past_space(after)) == Some('=') || mark == '−' {
                    self.out.push_str(" minus ");
                    return to;
                }
                return end;
            }
            self.out.push_str(" až ");
            return to;
        }
        // "at 4.20-3.80 pounds": English decimals either side before a measure's word are
        // a range whichever way it runs, "to" as main reads it (BF559).
        if !self.is_czech() && (mark == '–' || (mark == '-' && !spaced)) && dotted_left && tail(right_end) {
            let after = self.digits(right_end + 1).1;
            if next_word(&self.chars[after..]).is_some_and(|word| is_english_measure_word(&word.to_lowercase())) {
                self.out.push_str(" to ");
                return to;
            }
        }
        // "Prohrál 3-6", "Lakers vyhráli 112–108": a score, its numbers said one after the other.
        if !spaced && matches!(mark, '-' | '–') && self.a_score(dash) {
            self.out.push_str(if self.is_czech() { " " } else { " to " });
            return to;
        }
        // "10 - 20 minut": a range of something counted, not "a" or "or".
        let word_after: String = self.chars[self.past_space(right_end)..].iter().take_while(|c| c.is_alphabetic()).collect();
        let counted = (word_after.chars().count() >= 2 && !["nebo", "and", "or"].contains(&word_after.as_str()))
            || matches!(self.at(self.past_space(right_end)), Some('%' | '°'));
        let ranged = |left: u64| right.parse::<u64>().is_ok_and(|right| right > left) && (left >= 100 || counted);
        let era = ["př", "před", "BC", "BCE"].contains(&word_after.as_str());
        let equation = self.at(self.past_space(right_end)) == Some('=');
        let small = left.is_some_and(|left| left < 100) && right.parse::<u64>().is_ok_and(|right| right < 100);
        // "Kolik je 5 - 3?", "5 - 3 = 2": a sum, said so; "Strana 3 - 5", "Sparta - Slavia
        // 3 - 1" are no sums.
        // A "?" asks for it only when the pair is all the sentence has ("5 - 3?"): "Kolik
        // bodů je za otázky 1 - 5?" is no sum.
        let alone_before = self.chars[..left_start].iter().rev().find(|c| !is_space(**c)).is_none_or(|c| matches!(c, '.' | '!' | '?' | ':'));
        let asked = (self.at(self.past_space(right_end)) == Some('?') && alone_before) || self.asks_a_sum(end);
        let sum = !era && ((small && asked) || equation);
        if spaced && (mark == '−' || (mark == '-' && sum && left.is_some_and(|left| !ranged(left)))) {
            self.out.push_str(" minus ");
            return to;
        }
        // "Kapitoly 8 - 12", "otázky 1 - 5": after a label a spaced dash up to a larger
        // number is a range, "až".
        let labelled = self.is_czech() && self.word_before(left_start).is_some_and(|word| {
            let word = word.to_lowercase();
            CZECH_LABELS.contains(&word.as_str()) || ["strany", "stránky", "odstavec", "odstavce", "řádek", "řádky", "verš", "verše", "body", "otázek", "kapitol", "kola", "dílů"].contains(&word.as_str())
        });
        let chain_after = matches!(self.at(self.past_space(right_end)), Some('-' | '–'));
        if spaced && mark == '-' && labelled && !sum && !era && !chain_after && left.zip(right.parse::<u64>().ok()).is_some_and(|(left, right)| left < right) {
            self.out.push_str(" až ");
            return to;
        }
        // "Sparta - Slavia 1 - 3": no sum, no range of something counted; the
        // dash stays a pause, as it was.
        if spaced && mark == '-' && small && !counted && !era {
            return end;
        }
        if let (Some(left), Ok(right_value)) = (left, right.parse::<u64>()) {
            // "Výsledek 1 - 1 je 0": the same number twice, spaced, is no range; as written.
            if spaced && right_value == left && !sum {
                return end;
            }
            // Down from a larger number: a range only in years before
            // Christ ("264–146 př. n. l."); otherwise a sum ("100 - 1")
            // or a score ("112–108").
            // "1939–45": the end of a range with its first digits left out.
            let shortened = !spaced && left >= 100 && right.len() < left.to_string().len();
            if right_value < left && !era && !shortened {
                if spaced && (mark == '−' || sum || asked) {
                    self.out.push_str(" minus ");
                    return to;
                }
                // "Open 9–5", "Otevřeno 10–2", "a 9-5 job": opening hours, a range; any
                // other one down ("3–2", "112–108") stays as written.
                // An answer that is only "9–5" or "10-6" is a range too, as main reads it.
                let alone = self.chars[..left_start].iter().all(|c| is_space(*c)) && self.chars[right_end..].iter().all(|c| is_space(*c) || *c == '.');
                if spaced || left >= 100 || !(alone || self.opening_hours(end, right_end)) {
                    return end;
                }
            }
        }
        self.out.push_str(if self.is_czech() { " až " } else { " to " });
        to
    }

    /// Whether a range from the number ending at `end` to the one ending at
    /// `right_end` is opening hours: a word for them shortly before, or "job"
    /// or "shift" after.
    fn opening_hours(&self, end: usize, right_end: usize) -> bool {
        let start = self.chars[..end].iter().rposition(|c| !c.is_ascii_digit()).map_or(0, |at| at + 1);
        let before: String = self.chars[start.saturating_sub(60)..start].iter().collect::<String>().to_lowercase();
        let after: String = self.chars[self.past_space(right_end)..].iter().take_while(|c| c.is_alphabetic()).collect::<String>().to_lowercase();
        ["otevřeno", "otvírací", "otevírací", "provoz", "open", "opening", "hours", "mon", "sat", "sun", "po–pá", "po-pá", "pondělí", "sobotu", "neděli"]
            .iter()
            .any(|word| before.split(|c: char| !c.is_alphabetic() && c != '–' && c != '-').any(|token| token == *word))
            || ["job", "shift", "směna", "směnu"].contains(&after.as_str())
    }

    /// Whether the words before the number ending at `end` ask for a sum
    /// ("Kolik je 10 - 3", "What is 7 - 2", "Spočítejte 9 - 4"), or a sign
    /// of one stands right before it ("2 + 5 - 3"; not a dash: "1 - 2 - 3" is a row).
    fn asks_a_sum(&self, end: usize) -> bool {
        let start = self.chars[..end].iter().rposition(|c| !c.is_ascii_digit()).map_or(0, |at| at + 1);
        let before: String = self.chars[start.saturating_sub(40)..start].iter().collect::<String>().to_lowercase();
        // "Spočítejte 9 - 4", "Spočítej: 5 - 3", "Vypočtěte 8 - 2".
        let near = before.trim_end().trim_end_matches(':').trim_end();
        // "Spočítejte" is "spočítej" and "-te"; "calculate" keeps its "te".
        let plural = near.strip_suffix("te").unwrap_or(near);
        ["kolik je", "kolik dělá", "kolik bude", "spočítej", "vypočítej", "vypočti", "vypočtě", "what is", "what's", "how much is", "calculate"]
            .iter()
            .any(|ask| near.ends_with(ask) || plural.ends_with(ask))
            || near.ends_with(['+', '×', '*', '·', '÷', '='])
            || {
                // "Kolik je 10 - 3 - 2?": the next step of a subtraction asked for.
                let mut k = start;
                while k > 0 && is_space(self.chars[k - 1]) {
                    k -= 1;
                }
                let dash = k > 0 && matches!(self.chars[k - 1], '-' | '−');
                let mut j = k.saturating_sub(1);
                while j > 0 && is_space(self.chars[j - 1]) {
                    j -= 1;
                }
                dash && j > 0 && j < k && self.chars[j - 1].is_ascii_digit() && self.asks_a_sum(j)
            }
    }

    /// A date written "2020-01-15": the day, month and year. Where it ends.
    fn iso_date(&mut self, i: usize) -> Option<usize> {
        let (year, year_end) = self.digits(i);
        let (month, month_end) = self.digits(year_end + 1);
        let (day, day_end) = self.digits(month_end + 1);
        let written = year.len() == 4 && month.len() == 2 && day.len() == 2 && self.at(year_end) == Some('-') && self.at(month_end) == Some('-');
        if !written || self.at(day_end).is_some_and(|c| c.is_alphanumeric()) {
            return None;
        }
        let (year, month, day): (u64, u64, u64) = (year.parse().ok()?, month.parse().ok()?, day.parse().ok()?);
        if !(1..=31).contains(&day) || !(1..=12).contains(&month) {
            return None;
        }
        let words = match self.language {
            QuizLanguage::Cs => format!("{} {} {}", czech::ordinal(day, Form::DATE)?, czech::ordinal(month, Form::DATE)?, czech::cardinal(year, None)),
            QuizLanguage::En => {
                format!("the {} of {} {}", english::ordinal(day), ENGLISH_MONTHS[month as usize - 1], english::year(year).unwrap_or_else(|| english::cardinal(year)))
            }
        };
        self.out.push_str(&words);
        Some(day_end)
    }

    /// A Czech date at `i`, "17. 11. 1989" or "17. 11.": the day and month
    /// as ordinals in the genitive, then the year. Where it ends.
    fn date(&mut self, i: usize) -> Option<usize> {
        if !self.is_czech() {
            return None;
        }
        let (day, day_end) = self.digits(i);
        if day.len() > 2 || self.at(day_end) != Some('.') {
            return None;
        }
        let (month, month_end) = self.digits(self.past_space(day_end + 1));
        if month.is_empty() || month.len() > 2 || self.at(month_end) != Some('.') {
            return None;
        }
        let (day, month): (u64, u64) = (day.parse().ok()?, month.parse().ok()?);
        if !(1..=31).contains(&day) || !(1..=12).contains(&month) {
            return None;
        }
        let after_month = month_end + 1;
        // "1.9.0" is no date.
        if self.at(after_month).is_some_and(|c| c.is_ascii_digit()) && !matches!(self.digits(after_month).0.len(), 2 | 4) {
            return None;
        }
        self.out.push_str(&format!("{} {}", czech::ordinal(day, Form::DATE)?, czech::ordinal(month, Form::DATE)?));
        let (year, year_end) = self.digits(self.past_space(after_month));
        if year.len() == 4 && self.at(year_end).is_none_or(|c| !c.is_alphanumeric()) {
            self.out.push(' ');
            self.out.push_str(&czech::cardinal(year.parse().ok()?, None));
            return Some(year_end);
        }
        // The month's dot ends the sentence too ("Bylo to 17. 11.").
        if sentence_ends(&self.chars[after_month..]) {
            self.out.push('.');
        }
        Some(after_month)
    }

    /// A version number at `i`, its dots said: "Verze 1.9.0", "Windows
    /// 3.11", "Python 3.12", or three groups that are no date ("1.9.0").
    /// Where it ends.
    fn version(&mut self, i: usize) -> Option<usize> {
        let mut groups = vec![];
        let mut at = i;
        loop {
            let (group, end) = self.digits(at);
            if group.is_empty() {
                return None;
            }
            groups.push(group);
            at = end;
            if self.at(at) == Some('.') && self.at(at + 1).is_some_and(|c| c.is_ascii_digit()) {
                at += 1;
            } else {
                break;
            }
        }
        let named = self.word_before(i).is_some_and(|word| VERSION_WORDS.contains(&word.to_lowercase().as_str()));
        let thousands = groups[1..].iter().all(|group| group.len() == 3);
        let no_date = groups.len() >= 3 && !matches!(groups[2].len(), 2 | 4) && !thousands;
        // "Java 17.8.1945", "Linux 25.8.1991": a day, a month and a year are a date after any name.
        let number = |group: &String| group.parse::<u32>().unwrap_or(0);
        let a_date = groups.len() == 3 && (1..=31).contains(&number(&groups[0])) && (1..=12).contains(&number(&groups[1])) && groups[2].len() == 4;
        if groups.len() < 2 || a_date || !(named || no_date) || self.at(at).is_some_and(char::is_alphanumeric) {
            return None;
        }
        let said = self.said_version(&groups);
        self.out.push_str(&said);
        // "Python 3.10-3.12", "Verze 1.10–1.20", "3.8 až 3.12": a range to another
        // version, its dash as main reads it ("až" unspaced or after an en dash, else a
        // pause) and the other version said as this one.
        let dash = self.past_space(at);
        let joining = if self.is_czech() { ["až", "a", "nebo"] } else { ["to", "and", "or"] };
        let word = next_word(&self.chars[at..]).filter(|word| joining.contains(&word.as_str()));
        let (mark, to) = match (self.at(dash), word) {
            (Some(mark @ ('-' | '–' | '—')), _) => (mark, self.past_space(dash + 1)),
            (_, Some(word)) => {
                let after = dash + word.chars().count();
                if self.at(after).is_none_or(|c| !is_space(c)) {
                    return Some(at);
                }
                (' ', after + 1)
            }
            _ => return Some(at),
        };
        let spaced = dash != at || to != dash + 1;
        let mut second = vec![];
        let mut end = to;
        loop {
            let (group, group_end) = self.digits(end);
            if group.is_empty() {
                return Some(at);
            }
            second.push(group);
            end = group_end;
            if self.at(end) == Some('.') && self.at(end + 1).is_some_and(|c| c.is_ascii_digit()) {
                end += 1;
            } else {
                break;
            }
        }
        let lone = second.len() == 1 && mark != ' ';
        if !(second.len() >= 2 || lone) || self.at(end).is_some_and(char::is_alphanumeric) || (spaced && mark == '-' && (dash == at || to == dash + 1)) {
            return Some(at);
        }
        // "Verze 1.10–1.20 kg": an amount after the dash, read on its own path.
        if self.unit_at(end).is_some() {
            if mark != ' ' && !(spaced && mark == '-') {
                self.out.push_str(if self.is_czech() { " až " } else { " to " });
                return Some(to);
            }
            return Some(at);
        }
        let joint: String = if mark == ' ' || (spaced && mark == '-') {
            self.chars[at..to].iter().collect()
        } else if self.is_czech() {
            " až ".to_string()
        } else {
            " to ".to_string()
        };
        let said = self.said_version(&second);
        self.out.push_str(&joint);
        self.out.push_str(&said);
        Some(end)
    }

    /// A version's groups said with "tečka" or "point" between them.
    fn said_version(&self, groups: &[String]) -> String {
        let point = if self.is_czech() { " tečka " } else { " point " };
        let words: Vec<String> = groups
            .iter()
            .map(|group| {
                let say = |n: u64| match self.language {
                    QuizLanguage::Cs => czech::cardinal(n, None),
                    QuizLanguage::En => english::cardinal(n),
                };
                // "1.000", "1.05": each digit after a leading zero; so is a group too long for a number.
                match group.parse::<u64>() {
                    Ok(n) if group.len() <= MAX_DIGITS && !(group.len() > 1 && group.starts_with('0')) => say(n),
                    _ => group.chars().map(|digit| say(u64::from(digit.to_digit(10).unwrap_or(0)))).collect::<Vec<_>>().join(" "),
                }
            })
            .collect();
        words.join(point)
    }

    /// A time at `i`: "12:30", "1:05:30", or "7.30" after a word that
    /// says a time comes ("v 7.30", "at 7.30"); a Czech whole hour with
    /// its word ("v osm hodin"), and a range to another time. Where it ends.
    fn time(&mut self, i: usize) -> Option<usize> {
        let (hours, hours_end) = self.digits(i);
        let before = self.governing_word(i).map(|word| word.to_lowercase());
        let time_words = if self.is_czech() { CZECH_TIME_WORDS } else { ENGLISH_TIME_WORDS };
        let separator = self.at(hours_end)?;
        // Czech "20.15 h", "Začínáme 19.00 hodin", "8.00 - 16.30 h": H.MM before an hour's
        // word (or before a range to one) is a time of day whatever comes before it (BF520,
        // BF530); so is one by a word that says so ("Začátek 19.30", "3.15 odpoledne",
        // "9.00–12.00"). English writes decimals with a dot ("It took 1.50 h"): there only
        // a time word says so (BF528).
        let czech_clock = self.is_czech() && (self.dotted_time_before_hours(i) || self.czech_clock_context(i));
        // "Ceny od 10.00", "pH od 6.00", "Hodnoty v 6.00": a preposition after an amount's word is no time's (BF542).
        let amount = self.is_czech() && (self.amount_before(i) || self.constant_before(i));
        let dotted = separator == '.' && ((before.as_deref().is_some_and(|word| time_words.contains(&word)) && !amount) || czech_clock);
        if hours.is_empty() || hours.len() > 2 || !(separator == ':' || dotted) {
            return None;
        }
        let (minutes, minutes_end) = self.digits(hours_end + 1);
        if minutes.len() != 2 || self.at(minutes_end).is_some_and(|c| c.is_alphanumeric()) {
            return None;
        }
        // "1:50 000", "1:25,000", "měřítko 2:50 000": a map's scale, one to a thousands group or
        // after a word for a scale, is a ratio; but "v 12:30 100 lidí", "Koncert 20:15 300
        // diváků" are a time and a count.
        let group = if self.is_czech() { [' ', '\u{a0}', '\u{202f}', '\u{2009}'].as_slice() } else { [',', ' ', '\u{a0}', '\u{202f}', '\u{2009}'].as_slice() };
        let thousands = self.at(minutes_end).is_some_and(|c| group.contains(&c)) && self.digits(minutes_end + 1).0.len() == 3;
        let scale = before.as_deref().is_some_and(|word| ["měřítko", "měřítka", "měřítku", "měřítkem", "scale"].contains(&word));
        if thousands && separator == ':' && (hours == "1" || scale) && !before.as_deref().is_some_and(|word| time_words.contains(&word)) {
            return None;
        }
        // "won by 0.01 s", "grew by 3.25%", "at 2.50 m": a decimal, not a time.
        if dotted {
            let next = self.past_space(minutes_end);
            let unit = self.unit_at(minutes_end).is_some_and(|(unit, _)| !matches!(unit.symbol, "h" | "hod."));
            // "v 0.30 h", "končí v 0.30": hour 0 only where the time is told so, by its
            // context or a Czech preposition of time; "won by 0.01 s" is no time.
            let told = czech_clock || (self.is_czech() && before.as_deref().is_some_and(|word| ["v", "ve", "od", "do", "kolem", "okolo", "před", "po"].contains(&word)));
            if (hours.starts_with('0') && !told) || unit || matches!(self.at(next), Some('%' | '‰' | '°')) || (self.is_czech() && self.range_measured(minutes_end, before.as_deref() == Some("mezi"))) {
                return None;
            }
            // "Ve 3.00 metrech", "fell to 1.21 dollars": a measure's word after it makes a number (BF547, BF549).
            if self.measure_after(i, minutes_end) {
                return None;
            }
            // "Ventil se otevírá od 2.00 barů", "Od 15.00 b. výborně": a preposition and N.00 before
            // a pressure's or a length's word, or points, read as main even where the text tells
            // a time (BF564, BF565); a bare "bar" is a place ("Od 17.00 bar otevírá").
            let prepositioned = self.is_czech() && before.as_deref().is_some_and(|word| ["v", "ve", "od", "do", "kolem", "okolo", "před", "po"].contains(&word));
            // ... and so does the first of "od 1.00 do 2.00 barů".
            let range_end = next_word(&self.chars[minutes_end..]).filter(|word| ["do", "až"].contains(&word.as_str())).and_then(|word| {
                let start = self.past_space(self.past_space(minutes_end) + word.chars().count());
                let (whole, whole_end) = self.digits(start);
                (!whole.is_empty() && self.at(whole_end) == Some('.')).then(|| self.digits(whole_end + 1)).filter(|(fraction, _)| !fraction.is_empty()).map(|(_, end)| end)
            });
            if prepositioned && minutes == "00" && (self.czech_unit_like_after(minutes_end) || range_end.is_some_and(|end| self.czech_unit_like_after(end))) {
                return None;
            }
            // "Do 2.00.", "Hodnocení od 1.00 do 5.00": a preposition alone makes no whole hour;
            // the text has to tell a time (BF547), else it reads as written.
            let preposition_only = self.is_czech() && !czech_clock && before.as_deref().is_some_and(|word| ["v", "ve", "od", "do", "kolem", "okolo", "před", "po"].contains(&word));
            if preposition_only && minutes == "00" && !self.czech_time_signal() {
                return None;
            }
        }
        // "1.12.": a date's day and month, not a time.
        if dotted && self.at(minutes_end) == Some('.') && self.at(self.past_space(minutes_end + 1)).is_some_and(|c| c.is_ascii_digit()) {
            return None;
        }
        let (hours, minutes): (u64, u64) = (hours.parse().ok()?, minutes.parse().ok()?);
        if hours > 23 || minutes > 59 {
            return None;
        }
        let mut end = minutes_end;
        let mut seconds = None;
        if separator == ':' && self.at(end) == Some(':') {
            let (written, seconds_end) = self.digits(end + 1);
            if written.len() == 2 && self.at(seconds_end).is_none_or(|c| !c.is_alphanumeric()) {
                seconds = written.parse::<u64>().ok().filter(|n| *n < 60);
                end = if seconds.is_some() { seconds_end } else { end };
            }
        }
        let case = match before.as_deref() {
            Some("v" | "ve") => Some(czech::HourCase::Accusative),
            Some(word) if counted::takes(word, Case::Genitive) => Some(czech::HourCase::Genitive),
            Some(word) if counted::takes(word, Case::Locative) || CZECH_TIME_WORDS.contains(&word) => None,
            _ => Some(czech::HourCase::Nominative),
        };
        // "Vydržel 2:00 pod vodou", "zbývá 2:00": a whole hour only after a word that
        // says a time ("v 10:00", "od 8:00") or before "h"; else as a clock shows it.
        let hour_word = self.hour_word_at(end);
        // "Ke 13:00 hodinám": an hour's word in a case a whole hour is not said in makes no time.
        let hour_unit = hour_word.is_some_and(|(word_end, form)| {
            !form || {
                let word: String = self.chars[self.past_space(end)..word_end].iter().collect();
                ["hodin", "hodiny", "hodinu", "hodina"].contains(&word.to_lowercase().as_str())
            }
        });
        // "10:00–12:00": a range of times of day.
        let a_range = matches!(self.at(self.past_space(end)), Some('-' | '–' | '—')) && {
            let (next, next_end) = self.digits(self.past_space(self.past_space(end) + 1));
            !next.is_empty() && self.at(next_end) == Some(separator)
        } || {
            // ... and its end.
            let back: Vec<char> = self.chars[i.saturating_sub(12)..i].iter().rev().skip_while(|c| is_space(**c)).copied().collect();
            matches!(back.first(), Some('-' | '–' | '—')) && {
                let rest: Vec<char> = back[1..].iter().skip_while(|c| is_space(**c)).copied().collect();
                rest.len() >= 3 && rest[0].is_ascii_digit() && rest[1].is_ascii_digit() && rest[2] == separator
            }
        };
        // "Kolik je hodin? 12:00", "V kolik hodin začíná? 20:00": asked for the time.
        let asked = {
            let before: String = self.chars[i.saturating_sub(60)..i].iter().collect::<String>().to_lowercase();
            ["kolik je hodin", "kolik hodin", "v kolik"].iter().any(|ask| before.contains(ask))
        };
        let a_time_of_day = !matches!(case, Some(czech::HourCase::Nominative))
            || hour_unit
            || a_range
            || asked
            || before.as_deref().is_some_and(|word| ["o", "kolem", "okolo"].contains(&word));
        let whole_hour = self.language == QuizLanguage::Cs && case.is_some() && minutes == 0 && seconds.is_none() && a_time_of_day;
        // "za 1:00 hodinu", "Trvá 1:00 hodinu.": the hour in the case its word is written in (BF539).
        let written_hodinu = hour_word.is_some_and(|(word_end, form)| {
            form && self.chars[self.past_space(end)..word_end].iter().collect::<String>().to_lowercase() == "hodinu"
        });
        let case = if whole_hour && written_hodinu { Some(czech::HourCase::Accusative) } else { case };
        let mut words = match (self.language, case) {
            (QuizLanguage::Cs, Some(case)) if whole_hour => czech::whole_hour(hours, case),
            (QuizLanguage::Cs, _) => czech::time(hours, minutes),
            (QuizLanguage::En, _) => english::time(hours, minutes),
        };
        if let Some(seconds) = seconds {
            words.push(' ');
            words.push_str(&match self.language {
                QuizLanguage::Cs => czech::two_digits(seconds),
                QuizLanguage::En => english::two_digits(seconds),
            });
        }
        self.out.push_str(&words);
        if let Some((unit, unit_end)) = self.unit_at(end).filter(|(unit, _)| matches!(unit.symbol, "h" | "hod.")) {
            // "Začátek 20.15 h", "Trvalo to 1.50 h": in Czech the hour's word is said, as
            // main says it ("dvacet patnáct hodin"); a whole hour has it already ("v osm
            // hodin"). "at 20.15 h": in English the time says it.
            if self.is_czech() && !whole_hour {
                self.out.push_str(" hodin");
            }
            // "Start v 10.00 hod.": the unit's dot ends the sentence too.
            end = self.after_unit(unit.symbol, unit_end);
        } else if let Some((word_end, false)) = hour_word.filter(|_| self.is_czech()) {
            // "Sraz 8.30 hod": "hod" without its dot, said as "hodin".
            if !whole_hour {
                self.out.push_str(" hodin");
            }
            end = word_end;
        } else if whole_hour {
            // "v 19:00 hodin", "ve 2:00 hodiny", "ve 13:00 hodinách": the hour's word is said already.
            let start = self.past_space(end);
            let word: String = self.chars[start..].iter().take_while(|c| c.is_alphabetic()).collect();
            if start > end && ["hodin", "hodiny", "hodina", "hodině", "hodinách", "hodinám", "hodinu", "hodinou"].contains(&word.to_lowercase().as_str()) {
                end = start + word.chars().count();
            }
        }
        Some(self.range(end, None, true))
    }

    /// The hour's word after a time ending at `at`: the unit "h" or "hod.",
    /// "hod" without its dot, or a form of "hodina" ("20.15 hodin"); where it
    /// ends, and whether it is a word said as it is written.
    fn hour_word_at(&self, at: usize) -> Option<(usize, bool)> {
        if let Some((_, end)) = self.unit_at(at).filter(|(unit, _)| matches!(unit.symbol, "h" | "hod.")) {
            return Some((end, false));
        }
        let start = self.past_space(at);
        if start == at || !self.is_czech() {
            return None;
        }
        let word: String = self.chars[start..].iter().take_while(|c| c.is_alphabetic()).collect();
        let end = start + word.chars().count();
        match word.to_lowercase().as_str() {
            "hod" if self.at(end).is_none_or(|c| !c.is_alphanumeric() && c != '.') => Some((end, false)),
            word if CZECH_HOUR_WORDS.contains(&word) => Some((end, true)),
            _ => None,
        }
    }

    /// Where the "H.MM" at `at` ends: one or two digits for an hour up to 23, a
    /// dot and two digits below 60, and no letter or digit right after.
    fn dotted_time_end(&self, at: usize) -> Option<usize> {
        let (hours, hours_end) = self.digits(at);
        if hours.is_empty() || hours.len() > 2 || hours.parse::<u32>().ok()? > 23 || self.at(hours_end) != Some('.') {
            return None;
        }
        let (minutes, minutes_end) = self.digits(hours_end + 1);
        (minutes.len() == 2 && minutes.parse::<u32>().ok()? < 60 && self.at(minutes_end).is_none_or(|c| !c.is_alphanumeric())).then_some(minutes_end)
    }

    /// Whether a time written "H.MM" at `i` is followed by an hour's word
    /// ("h", "hod.", "hodin"), itself or after a range to another such time
    /// ("8.00 - 16.30 h", "9.00 - 17.00 hodin").
    fn dotted_time_before_hours(&self, i: usize) -> bool {
        let hours = |at: usize| self.hour_word_at(at).is_some();
        let Some(end) = self.dotted_time_end(i) else { return false };
        if hours(end) {
            return true;
        }
        let dash = self.past_space(end);
        matches!(self.at(dash), Some('-' | '–' | '—')) && self.dotted_time_end(self.past_space(dash + 1)).is_some_and(hours)
    }

    /// Whether the Czech "H.MM" at `i` is a time of day by what is around it,
    /// with no hour's word: after a label that names a time ("Začátek 19.30",
    /// "Otevírací doba: 9.00"), by a part of the day ("3.15 odpoledne"), the
    /// second time after "mezi" ("mezi 18.00 a 19.00"), or in a range to or
    /// from another such time with a time around it ("Otevřeno 9.00–12.00",
    /// "od 8.00 - 16.30", an answer to "Kdy?"). Anywhere else it is no time
    /// ("Cena 19.30", "pH 6.00 - 8.00", "Vstupné 5.00–7.30": BF536).
    fn czech_clock_context(&self, i: usize) -> bool {
        let Some(end) = self.dotted_time_end(i) else { return false };
        // No unit, "%" or "°" after it: "2.50 kg" is no time.
        let unit_after = |at: usize| {
            self.unit_at(at).is_some_and(|(unit, _)| !matches!(unit.symbol, "h" | "hod.")) || matches!(self.at(self.past_space(at)), Some('%' | '‰' | '°'))
        };
        if unit_after(end) || self.measured_at(end) {
            return false;
        }
        let tokens = self.tokens_before(i);
        let last = if self.chars[..i].last().is_some_and(|c| is_space(*c)) { tokens.last().map(String::as_str).unwrap_or_default() } else { "" };
        let second = tokens.len().checked_sub(2).map(|k| tokens[k].as_str()).unwrap_or_default();
        let a_time = |token: &str| {
            let chars: Vec<char> = token.chars().collect();
            let reader = Reader { chars: chars.clone(), language: self.language, answers_when: false, among_numerals: false, out: String::new() };
            reader.dotted_time_end(0) == Some(chars.len())
        };
        // "9.00–12.00", "9.00 - 17.00": a range of two times; this one first ...
        let dash = self.past_space(end);
        // A range of times goes forward from the morning on and starts or ends on a whole
        // hour: "Skóre 2.10 - 3.15", "Kolik je 1.00 - 3.00?" and "1.15-2.30 s" are numbers.
        let minutes_of = |token: &str| {
            let (hours, minutes) = token.split_once('.')?;
            Some((hours.parse::<u32>().ok()?, minutes.parse::<u32>().ok()?))
        };
        let a_day_range = |first: &str, second: &str| {
            minutes_of(first).zip(minutes_of(second)).is_some_and(|((h1, m1), (h2, m2))| h1 >= 5 && h1 * 60 + m1 < h2 * 60 + m2 && (m1 == 0 || m2 == 0))
        };
        let this: String = self.chars[i..end].iter().collect();
        let second_start = self.past_space(dash + 1);
        // Named a time ("Odpoledne 2.30 - 4.00", "Otevřeno 18.00–2.00"), any range is one;
        // with only a preposition or a question about it, a range of the day.
        let range_from = |start: usize, first_end: usize, first: &str, second: &str| {
            ((first != second && minutes_of(second).is_some_and(|(hours, _)| hours <= 24)) && (self.czech_time_named(start, first_end) || self.after_named_range(start)))
                || (a_day_range(first, second) && self.czech_time_around(start, first_end))
        };
        let to = matches!(self.at(dash), Some('-' | '–' | '—'))
            && self.dotted_time_end(second_start).is_some_and(|second_end| {
                !unit_after(second_end) && range_from(i, end, &this, &self.chars[second_start..second_end].iter().collect::<String>())
            });
        // ... or second, where the first is a time by what is around it: "Otevřeno 9.15 - 17.45".
        let back: Vec<char> = self.chars[i.saturating_sub(12)..i].iter().rev().skip_while(|c| is_space(**c)).copied().collect();
        let from = matches!(back.first(), Some('-' | '–' | '—')) && {
            let spaces = back[1..].iter().take_while(|c| is_space(**c)).count();
            let token: String = back[1 + spaces..].iter().take_while(|c| c.is_ascii_digit() || **c == '.').collect::<String>().chars().rev().collect();
            let skipped = self.chars[..i].iter().rev().take_while(|c| is_space(**c)).count();
            let first_start = i - skipped - 1 - spaces - token.chars().count();
            a_time(&token) && range_from(first_start, first_start + token.chars().count(), &token, &this)
        };
        let between = last == "a" && a_time(second) && tokens.len() >= 3 && tokens[tokens.len() - 3] == "mezi";
        // "Verze 1.10–1.20" is a range of versions.
        let versioned = tokens.iter().rev().take(2).any(|token| VERSION_WORDS.contains(&token.as_str()));
        // A lone time that answers "Kdy?" or "Kolik je hodin?".
        let answered = self.answers_when && !self.constant_before(i) && !self.amount_before(i);
        self.czech_time_named(i, end) || answered || between || ((to || from) && !versioned) || self.in_list_of_times(i)
    }

    /// Whether the Czech "H.MM" at `i` follows other times in a list that
    /// begins with a time named so or after a preposition of time: the later
    /// times of "Odjezdy: 5.12, 5.42, 6.12" or "V 19.00 večeře, 20.00 kvíz".
    /// Between two times stand a comma, "a", "nebo" or one word and a comma.
    fn in_list_of_times(&self, i: usize) -> bool {
        let mut at = i;
        for _ in 0..8 {
            let back = |at: &mut usize, keep: &dyn Fn(char) -> bool| {
                while *at > 0 && keep(self.chars[*at - 1]) {
                    *at -= 1;
                }
            };
            back(&mut at, &|c| is_space(c));
            let word_end = at;
            back(&mut at, &|c| c.is_alphabetic());
            let word: String = self.chars[at..word_end].iter().collect::<String>().to_lowercase();
            let joined = ["a", "nebo", "i"].contains(&word.as_str());
            if word_end - at > 12 {
                return false;
            }
            back(&mut at, &|c| is_space(c));
            let comma = at > 0 && self.chars[at - 1] == ',';
            if comma {
                at -= 1;
                back(&mut at, &|c| is_space(c));
            }
            if !(comma || joined) || (comma && joined) {
                return false;
            }
            // "V 19.00 večeře, 20.00 kvíz": a word after the time before the comma.
            if comma && at > 0 && self.chars[at - 1].is_alphabetic() {
                let label_end = at;
                back(&mut at, &|c| c.is_alphabetic());
                if label_end - at > 12 {
                    return false;
                }
                back(&mut at, &|c| is_space(c));
            }
            let time_end = at;
            back(&mut at, &|c| c.is_ascii_digit() || c == '.');
            if at == time_end || self.dotted_time_end(at) != Some(time_end) {
                return false;
            }
            // "v 10.00, 12.00 a 14.00": a first whole hour after a preposition only where the text tells a time (BF547).
            let whole = self.chars[..time_end].ends_with(&['.', '0', '0']);
            let preposition = self.chars[..at].last().is_some_and(|c| is_space(*c))
                && self.tokens_before(at).last().is_some_and(|token| ["v", "ve", "od", "do", "kolem", "okolo"].contains(&token.as_str()))
                && (!whole || self.czech_time_signal());
            if preposition || self.czech_time_named(at, time_end) {
                return true;
            }
        }
        false
    }

    /// Whether a range of times named so ends just before `start`, with at
    /// most a comma and one word between: the second range of "Otevřeno
    /// 9.00–12.00 a 13.00–17.00" or "Po–Pá 8.00–16.00, So 9.00–12.30".
    fn after_named_range(&self, start: usize) -> bool {
        // "Otevřeno 9.00 - 17.00, pH 6.00 - 8.00": an amount's word between the ranges.
        if self.constant_before(start) || self.amount_before(start) {
            return false;
        }
        let mut at = start;
        let back = |at: &mut usize, keep: &dyn Fn(char) -> bool| {
            while *at > 0 && keep(self.chars[*at - 1]) {
                *at -= 1;
            }
        };
        back(&mut at, &|c| is_space(c));
        let word_end = at;
        back(&mut at, &|c| c.is_alphabetic());
        if word_end - at > 8 {
            return false;
        }
        back(&mut at, &|c| is_space(c));
        if at > 0 && self.chars[at - 1] == ',' {
            at -= 1;
            back(&mut at, &|c| is_space(c));
        }
        let second_end = at;
        back(&mut at, &|c| c.is_ascii_digit() || c == '.');
        if at == second_end || self.dotted_time_end(at) != Some(second_end) {
            return false;
        }
        back(&mut at, &|c| is_space(c));
        if !(at > 0 && matches!(self.chars[at - 1], '-' | '–' | '—')) {
            return false;
        }
        at -= 1;
        back(&mut at, &|c| is_space(c));
        let first_end = at;
        back(&mut at, &|c| c.is_ascii_digit() || c == '.');
        at < first_end && self.dotted_time_end(at) == Some(first_end) && self.czech_time_named(at, first_end)
    }

    /// Whether a pí, π, "≈", pH or another constant's word stands just before
    /// `i`, so a Czech "3.14" there is a decimal ("Pí je 3.142", "pH 7.40").
    fn constant_before(&self, i: usize) -> bool {
        let before: String = self.chars[i.saturating_sub(60)..i].iter().collect::<String>().to_lowercase();
        before.split_whitespace().rev().take(5).any(|word| {
            let word = word.trim_matches(|c: char| !c.is_alphabetic() && c != '≈');
            ["pí", "π", "≈", "konstanta", "konstanty", "eulerovo", "ludolfovo", "řez", "řezu", "odmocnina", "odmocniny", "ph", "zrychlení"].contains(&word) || word.contains('π')
        }) || before.trim_end().ends_with('≈')
    }

    /// Whether a Czech `whole` "." `digits` at `i`, ending at `after`, is
    /// written as a clock writes a time ("19.30": an hour to 24, two digits
    /// of minutes below 60) and nothing makes it a number: no unit, "%" or
    /// "°" after it and no constant's word before it. Outside a time's
    /// context such a number is read as main reads it, never "celých"
    /// (BF537): "Program: 9.00 snídaně", "Cena 19.30".
    fn clock_shaped(&self, whole: &str, digits: &str, after: usize, i: usize) -> bool {
        let hours = whole.len() <= 2 && whole.parse::<u32>().is_ok_and(|hours| hours <= 24);
        let minutes = digits.len() == 2 && digits.parse::<u32>().is_ok_and(|minutes| minutes < 60);
        let currency = matches!(self.chars[..i].last(), Some('$' | '£' | '€' | '¥'));
        let number = currency || self.unit_at(after).is_some() || self.measured_agreeing(i, after) || self.range_measured(after, self.tokens_before(i).last().is_some_and(|word| word == "mezi")) || self.constant_before(i);
        hours && minutes && !number && self.at(after).is_none_or(|c| !c.is_alphanumeric())
    }

    /// Whether a unit, "%", "°" or a word of a measure ("1.35 sekundy",
    /// "4.50 bodu") follows a number that ends at `at`.
    fn measured_at(&self, at: usize) -> bool {
        self.unit_at(at).is_some_and(|(unit, _)| !matches!(unit.symbol, "h" | "hod."))
            || matches!(self.at(self.past_space(at)), Some('%' | '‰' | '°'))
            || self.measure_word_at(at).is_some()
    }

    /// The word of a measure right after `at` ("metrech", "sekund"), written
    /// in small letters: a capital one is a name ("18.30 Bar U Lípy",
    /// "19.30 Promile"), and a text in capitals is in small letters by now
    /// (`unshouted`) (BF557).
    fn measure_word_at(&self, at: usize) -> Option<String> {
        next_word(&self.chars[at..]).filter(|word| word.chars().all(|c| !c.is_uppercase()) && is_measure_word(word))
    }

    /// Whether a word of a measure follows the "H.MM" from `i` to `at`:
    /// Czech `measured_agreeing`, or an English measure's word ("to 1.21
    /// dollars").
    fn measure_after(&self, i: usize, at: usize) -> bool {
        match self.language {
            QuizLanguage::Cs => self.measured_agreeing(i, at),
            QuizLanguage::En => {
                let measured = |at: usize| next_word(&self.chars[at..]).is_some_and(|word| is_english_measure_word(&word.to_lowercase()));
                // "from 10.00 to 15.00 dollars", "4.20-3.80 pounds": both ends of a range of a measure.
                let next = self.past_space(at);
                let second = if matches!(self.at(next), Some('-' | '–')) {
                    Some(self.past_space(next + 1))
                } else {
                    next_word(&self.chars[at..]).filter(|word| word.eq_ignore_ascii_case("to")).map(|word| self.past_space(next + word.chars().count()))
                };
                let ranged = second.is_some_and(|start| {
                    let (whole, whole_end) = self.digits(start);
                    let (digits, end) = if whole.is_empty() || self.at(whole_end) != Some('.') { (String::new(), whole_end) } else { self.digits(whole_end + 1) };
                    !digits.is_empty() && measured(end)
                });
                measured(at) || ranged
            }
        }
    }

    /// Whether a Czech word in small letters after `at` is a form of bar,
    /// palec, atmosféra or (kilo)pascal other than a bare "bar", or "b." for
    /// points: no measure words (BF557), yet no hour's either (BF564, BF565).
    fn czech_unit_like_after(&self, at: usize) -> bool {
        const FORMS: &[&str] = &[
            "baru", "barů", "bary", "barech", "barům", "palec", "palce", "palců", "palcích", "palcům", "atmosféra", "atmosféry", "atmosfér",
            "atmosférách", "atmosférám", "pascal", "pascalu", "pascalů", "pascaly", "pascalech", "kilopascal", "kilopascalu", "kilopascalů",
            "kilopascaly", "kilopascalech",
        ];
        let Some(word) = next_word(&self.chars[at..]) else { return false };
        if word.chars().any(char::is_uppercase) {
            return false;
        }
        if word == "b" {
            let after = self.past_space(at) + 1;
            return self.at(after) == Some('.');
        }
        FORMS.contains(&word.as_str())
    }

    /// `measured_at`, where after a preposition the measure's word is in a
    /// case that preposition takes ("Ve 3.00 metrech", "do 10.00 sekund");
    /// a noun in another case starts what follows ("Ve 12.00 minuta ticha",
    /// "V 18.00 koruny rozdá princezna", "Do 12.00 body nesčítáme").
    fn measured_agreeing(&self, i: usize, at: usize) -> bool {
        if !self.measured_at(at) {
            return false;
        }
        let Some(word) = self.measure_word_at(at) else {
            // A unit, "%" or "°".
            return true;
        };
        let spaced = self.chars[..i].last().is_some_and(|c| is_space(*c));
        let preposition = if spaced { self.tokens_before(i).last().cloned().unwrap_or_default() } else { String::new() };
        // Indeclinable, or a case every preposition here takes.
        if ["procent", "promile", "eur", "liber"].contains(&word.as_str()) {
            return true;
        }
        let feminine = ["sekund", "vteřin", "minut", "korun", "libr", "tun"].iter().any(|stem| word.starts_with(stem));
        let ends = |endings: &[&str]| endings.iter().any(|ending| word.ends_with(ending));
        match preposition.as_str() {
            // The locative: "ve 3.00 metrech", "po 15.00 bodech", "v 1.50 metru".
            "v" | "ve" | "po" => ends(&["ech", "ách", "ích"]) || (!feminine && word.ends_with('u')),
            // The genitive: "do 10.00 sekund", "od 2.00 eur", "kolem 1.50 metru", "do 1.50 minuty".
            "do" | "od" | "kolem" | "okolo" => {
                if feminine {
                    ["sekund", "vteřin", "minut", "korun", "libr", "tun"].contains(&word.as_str()) || word.ends_with('y')
                } else {
                    ends(&["ů", "u", "eura", "stupně"])
                }
            }
            // The instrumental: "před 9.58 sekundami".
            "před" | "mezi" => ends(&["ami"]),
            _ => true,
        }
    }

    /// Whether the Czech text tells that its "N.00" after a preposition is a
    /// whole hour (BF547): an hour's word, a word that names a time or a
    /// part of the day ("začíná", "sraz", "ráno"), "v kolik", the answer to
    /// a question that asks when, or another time with minutes after 12
    /// ("v 18.00, začínáme v 18.30"). "Do 2.00", "Laťka ve 2.00" and "Hodnocení
    /// od 1.00 do 5.00" have none and read as written.
    fn czech_time_signal(&self) -> bool {
        const MORE_TIME_WORDS: &[&str] = &[
            "začne", "začal", "začala", "začalo", "začaly", "skončí", "skončil", "skončila", "skončilo", "skončily", "koná", "konají", "otevírá", "otvírá", "zavírá", "noci",
            "poledne", "půlnoci", "půlnoc", "noční", "snídaně", "snídani", "oběd", "obědu", "večeře", "večeři",
        ];
        if self.answers_when {
            return true;
        }
        let text: String = self.chars.iter().collect::<String>().to_lowercase();
        let words: Vec<&str> = text.split(|c: char| !c.is_alphabetic() && c != '-' && c != '–').filter(|word| !word.is_empty()).collect();
        let named = words.iter().any(|word| {
            CZECH_HOUR_WORDS.contains(word) || CZECH_TIME_LABELS.contains(word) || CZECH_PARTS_OF_DAY.contains(word) || MORE_TIME_WORDS.contains(word)
        });
        let asked = words.windows(2).any(|pair| matches!(pair, ["v", "kolik"]));
        // Another "H.MM" a clock shows, minutes after 12 (one up to 12 may be a date: "ve 2.05").
        let timed = (0..self.chars.len()).any(|start| {
            if start > 0 && (self.chars[start - 1].is_alphanumeric() || matches!(self.chars[start - 1], '.' | ',')) {
                return false;
            }
            let (hours, hours_end) = self.digits(start);
            if hours.is_empty() || hours.len() > 2 || self.at(hours_end) != Some('.') {
                return false;
            }
            let (minutes, end) = self.digits(hours_end + 1);
            let after_ok = self.at(end).is_none_or(|c| !c.is_alphanumeric()) && !(self.at(end) == Some('.') && self.at(end + 1).is_some_and(|c| c.is_ascii_digit()));
            minutes.len() == 2
                && after_ok
                && hours.parse::<u32>().is_ok_and(|hours| hours <= 23)
                && minutes.parse::<u32>().is_ok_and(|minutes| (13..60).contains(&minutes))
                && !self.measured_at(end)
                && !self.constant_before(start)
                && !self.amount_before(start)
        });
        named || asked || timed
    }

    /// Whether a word of an amount stands just before `i`, or before the
    /// preposition just before it ("Ceny od 10.00 - 15.00", "pH 6.00 -
    /// 8.00", "Vstupné 5.00–7.30"), so the numbers there are amounts, not
    /// times (BF542).
    fn amount_before(&self, i: usize) -> bool {
        const AMOUNT_WORDS: &[&str] = &[
            "cena", "ceny", "cen", "cenou", "vstupné", "vstupného", "kurz", "kurzy", "kurzu", "body", "bodů", "bod", "skóre", "ph", "teplota", "teploty", "teplotou", "hodnota", "hodnoty",
            "hodnotou", "známka", "známky", "známkou",
        ];
        let tokens = self.tokens_before(i);
        let number = |word: &str| word.starts_with(|c: char| c.is_ascii_digit()) && word.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',');
        // The numbers before it in the same range or list count too ("Cena od 10.00 do 15.00", "Kurzy 1.50, 2.25 a 3.10").
        let mut words = tokens.iter().rev().map(|token| token.trim_matches(|c: char| !c.is_alphanumeric())).filter(|word| !word.is_empty()).peekable();
        while words.peek().is_some_and(|word| ["do", "až", "a"].contains(word) || number(word)) {
            words.next();
        }
        match words.next() {
            Some(word) if ["v", "ve", "od", "do", "kolem", "okolo", "před", "po", "mezi"].contains(&word) => words.next().is_some_and(|word| AMOUNT_WORDS.contains(&word)),
            Some(word) => AMOUNT_WORDS.contains(&word),
            None => false,
        }
    }

    /// Whether a dash (or, `joined`, "a") and a decimal follow `after` and
    /// a measure follows that ("5.00 - 6.00 kg", "mezi 2.00 a 3.00 kg"), so
    /// both numbers are amounts.
    fn range_measured(&self, after: usize, joined: bool) -> bool {
        let dash = self.past_space(after);
        let next = match self.at(dash) {
            Some('-' | '–' | '—' | '−') => dash + 1,
            Some('a') if joined && self.at(dash + 1).is_some_and(is_space) => dash + 1,
            _ => return false,
        };
        let (whole, whole_end) = self.digits(self.past_space(next));
        if whole.is_empty() || self.at(whole_end) != Some('.') {
            return false;
        }
        let (digits, end) = self.digits(whole_end + 1);
        !digits.is_empty() && self.measured_at(end)
    }

    /// The words before `i` in small letters, a colon after a label left out.
    fn tokens_before(&self, i: usize) -> Vec<String> {
        let before: String = self.chars[i.saturating_sub(60)..i].iter().collect();
        before.split_whitespace().map(|token| token.trim_end_matches(':').to_lowercase()).collect()
    }

    /// Whether the Czech "H.MM" from `i` to `end` is named a time by a word
    /// next to it: a label before it ("Začátek 19.30", "Otevírací doba:
    /// 9.00") or a part of the day by it ("3.15 odpoledne", "večer 7.30").
    fn czech_time_named(&self, i: usize, end: usize) -> bool {
        let tokens = self.tokens_before(i);
        let spaced = self.chars[..i].last().is_some_and(|c| is_space(*c));
        let last = if spaced { tokens.last().map(String::as_str).unwrap_or_default() } else { "" };
        let second = tokens.len().checked_sub(2).map(|k| tokens[k].as_str()).unwrap_or_default();
        let label = CZECH_TIME_LABELS.contains(&last) || (last == "doba" && ["otevírací", "provozní", "výdejní", "návštěvní"].contains(&second));
        let part_of_day = CZECH_PARTS_OF_DAY.contains(&last.trim_end_matches('.'))
            || next_word(&self.chars[end..]).is_some_and(|word| CZECH_PARTS_OF_DAY.contains(&word.to_lowercase().as_str()));
        label || part_of_day
    }

    /// Whether a time is around the Czech "H.MM" from `i` to `end`, so a
    /// range from it is one of times of day (BF536): a label or a part of
    /// the day (`czech_time_named`), a preposition of time before it ("od
    /// 8.00 - 16.30"), or the text answers a question that asks when.
    fn czech_time_around(&self, i: usize, end: usize) -> bool {
        // "pH 7.00 - 14.00", "Ceny od 10.00 - 15.00": an amount, whatever the question asks.
        if self.constant_before(i) || self.amount_before(i) {
            return false;
        }
        let spaced = self.chars[..i].last().is_some_and(|c| is_space(*c));
        // "od 10.00 - 15.00" with nothing else that tells a time reads as written (BF547).
        let whole = self.chars[..end].ends_with(&['.', '0', '0']);
        let preposition = spaced
            && self.tokens_before(i).last().is_some_and(|token| ["v", "ve", "od", "do", "kolem", "okolo", "před", "po"].contains(&token.as_str()))
            && (!whole || self.czech_time_signal());
        self.answers_when || preposition || self.czech_time_named(i, end)
    }

    /// An ordinal: a Czech number with a dot before a word in small letters
    /// ("2. světová válka", "17. listopadu"), before "?" or a club ("1.
    /// FC"), or to another ("1.–3. místo"); or an English one with its
    /// ending ("21st"). Where it ends.
    fn ordinal(&mut self, number: &Number, start: usize, end: usize) -> Option<usize> {
        let Number::Whole(n) = *number else { return None };
        match self.language {
            QuizLanguage::Cs => {
                if self.at(end) != Some('.') {
                    return None;
                }
                // "1.–3. místo": two ordinals in one form.
                let (second, second_end) = self.digits(end + 2);
                let second = (matches!(self.at(end + 1), Some('–' | '-')) && !second.is_empty() && self.at(second_end) == Some('.')).then_some(second);
                let after = second.as_ref().map_or(end + 1, |_| second_end + 1);
                let rest = &self.chars[after..];
                let form = if second.is_none() && matches!(self.at(after), Some('?' | '!')) {
                    // "Kdo byl 1.?"
                    Form::Nominative(Gender::Masculine)
                } else if next_word(rest).is_some_and(|word| CZECH_CLUBS.contains(&word.as_str())) {
                    Form::Nominative(Gender::Masculine)
                } else {
                    let word = agreeing_word(rest)?;
                    // "Po 10 letech 1. vítězství": years counted govern nothing.
                    let governing = self.governing_word(start).filter(|governing| {
                        let counted_years = ["let", "letech", "léta", "lety", "roky", "roků"].contains(&governing.as_str());
                        let before: String = self.chars[start.saturating_sub(120)..start].iter().collect();
                        let number_before = before.split_whitespace().rev().nth(1).is_some_and(|token| token.chars().all(|c| c.is_ascii_digit()));
                        !(counted_years && number_before)
                    });
                    // "Léta 60. byla zlatá": the decade agrees with "léta" before it.
                    let decade = n % 10 == 0 && (10..100).contains(&n) && governing.as_deref().is_some_and(|word| word.to_lowercase() == "léta");
                    if CZECH_MONTHS.contains(&word.as_str()) {
                        Form::DATE
                    } else if decade {
                        Form::PluralNominative
                    } else {
                        ordinal_form(governing.as_deref(), &word)
                    }
                };
                let mut words = czech::ordinal(n, form)?;
                if let Some(second) = second {
                    words.push_str(" až ");
                    words.push_str(&czech::ordinal(second.parse().ok()?, form)?);
                }
                self.out.push_str(&words);
                Some(after)
            }
            QuizLanguage::En => {
                let ending: String = self.chars.get(end..end + 2)?.iter().collect::<String>().to_lowercase();
                let fits = matches!((ending.as_str(), n % 10, n % 100), ("st", 1, _) | ("nd", 2, _) | ("rd", 3, _) | ("th", _, _));
                if !fits || self.at(end + 2).is_some_and(|c| c.is_alphanumeric()) {
                    return None;
                }
                self.out.push_str(&english::ordinal(n));
                Some(end + 2)
            }
        }
    }

    /// An English decade: "the 1990s" is "the nineteen nineties", "the
    /// '80s" "the eighties". Where it ends.
    fn decade(&mut self, number: &Number, start: usize, end: usize) -> Option<usize> {
        let Number::Whole(n) = *number else { return None };
        if self.is_czech() || n % 10 != 0 || self.at(end) != Some('s') || self.at(end + 1).is_some_and(|c| c.is_alphanumeric()) {
            return None;
        }
        let words = match end - start {
            2 => english::cardinal(n),
            4 => english::year(n).unwrap_or_else(|| english::cardinal(n)),
            _ => return None,
        };
        let plural = match words.strip_suffix('y') {
            Some(stem) => format!("{stem}ies"),
            None => format!("{words}s"),
        };
        self.out.push_str(&plural);
        Some(end + 1)
    }

    /// Whether a single letter that ends at `end` after `label` is one of a
    /// series of letters: another single capital letter that is no Roman
    /// numeral follows it in a list (", Y", "or Z", "nebo Y"), or follows
    /// the same label elsewhere in the text ("řada Y").
    fn letter_series(&self, end: usize, label: &str) -> bool {
        let lone_letter = |at: usize| {
            self.at(at).is_some_and(|c| c.is_uppercase() && !"IVXLCDM".contains(c)) && self.at(at + 1).is_none_or(|c| !c.is_alphanumeric())
        };
        let mut at = self.past_space(end);
        let comma = self.at(at) == Some(',');
        if comma {
            at = self.past_space(at + 1);
        }
        let joined: String = self.chars[at..].iter().take_while(|c| c.is_alphabetic()).collect();
        let join = ["or", "and", "nebo", "či", "a"].contains(&joined.as_str());
        if join {
            at = self.past_space(at + joined.chars().count());
        }
        // After a comma the letter must end the list or go on with one ("Řada V,
        // W nebo Z?"), not start words ("Díl X, S tebou", "Part V, A New Hope").
        let list_goes_on = |letter: usize| {
            let next = self.past_space(letter + 1);
            let word: String = self.chars[next..].iter().take_while(|c| c.is_alphabetic()).collect();
            !self.at(next).is_some_and(char::is_alphanumeric) || ["or", "and", "nebo", "či", "a"].contains(&word.as_str()) || lone_letter(next)
        };
        if (join || comma) && lone_letter(at) && (join || (self.at(at) != Some('A') && list_goes_on(at))) {
            return true;
        }
        let label = label.to_lowercase();
        let words: Vec<(usize, String)> = {
            let mut found = Vec::new();
            let mut k = 0;
            while k < self.chars.len() {
                if self.chars[k].is_alphabetic() && (k == 0 || !self.chars[k - 1].is_alphanumeric()) {
                    let word: String = self.chars[k..].iter().take_while(|c| c.is_alphabetic()).collect();
                    let length = word.chars().count();
                    found.push((k + length, word));
                    k += length;
                } else {
                    k += 1;
                }
            }
            found
        };
        words.iter().any(|(word_end, word)| word.to_lowercase() == label && self.at(*word_end) == Some(' ') && lone_letter(word_end + 1))
    }

    /// A Roman numeral at `i`: a ruler's ("Karel IV.", "Henry VIII"), a
    /// century's ("XX. století"), or a counted one ("World War II"). Where
    /// it ends; none when it is not one.
    fn roman(&mut self, i: usize) -> Option<usize> {
        let numeral: String = self.chars[i..].iter().take_while(|c| "IVXLCDM".contains(**c)).collect();
        let end = i + numeral.chars().count();
        if self.at(end).is_some_and(|c| c.is_alphanumeric()) {
            return None;
        }
        let n = roman_value(&numeral)?;
        // "CD", "XL", "DC", "MIX": with L, C, D or M it is an abbreviation,
        // but as an ordinal before a word ("XL. ročník") or counted.
        let large = numeral.contains(['L', 'C', 'D', 'M']);
        let before = self.word_before(i);
        let after_name = before.as_deref().is_some_and(is_name);
        let single = numeral.len() == 1;
        // "Round X, Y or Z?", "Řada X je vyprodaná, řada Y volná.": one of a series
        // of letters, so a letter, as main reads it (BF521).
        if single && before.as_deref().is_some_and(|label| self.letter_series(end, label)) {
            return None;
        }
        match self.language {
            QuizLanguage::Cs => {
                let dotted = self.at(end) == Some('.');
                let rest = &self.chars[end + usize::from(dotted)..];
                let word_after = next_word(rest);
                // "L. van Beethoven": an initial before a particle of a name.
                if single && dotted && word_after.as_deref().is_some_and(|word| NAME_PARTICLES.contains(&word)) {
                    return None;
                }
                // "V. o. s.": letters each with a dot, a company form's, no ordinal.
                let next = rest.iter().position(|c| !is_space(*c));
                let abbreviated = next.is_some_and(|k| k > 0 && rest[k].is_alphabetic() && rest.get(k + 1) == Some(&'.') && rest.get(k + 2).is_none_or(|c| !c.is_alphanumeric()));
                if single && dotted && abbreviated {
                    return None;
                }
                let small_after = word_after.as_deref().filter(|word| word.starts_with(char::is_lowercase));
                // "T. G. M. zemřel", "Karel M. vyhrál", "Tým M. vede": one large letter
                // and a dot after an initial or a word is an initial, not an ordinal (as
                // main reads it); "L. výročí" and "Super Bowl L." stay numbers.
                let after_initial = {
                    let k = self.chars[..i].iter().rposition(|c| !is_space(*c)).map_or(0, |at| at + 1);
                    k >= 2 && k < i && self.chars[k - 1] == '.' && self.chars[k - 2].is_uppercase() && (k < 3 || !self.chars[k - 3].is_alphabetic())
                };
                if single && large && dotted && (after_initial || before.is_some()) && !before.as_deref().is_some_and(is_czech_counted) {
                    return None;
                }
                // "Kolo C", "Část D testu", "Kolo M.": after a label one C, D, L or M is a
                // letter, as main reads it; only I, V and X count there ("Super Bowl L"
                // stays a number). A lone "M." is never a number ("M. zemřel.").
                if single && large && (before.as_deref().is_some_and(|word| is_czech_counted(word) && word.to_lowercase() != "bowl") || (numeral == "M" && dotted)) {
                    return None;
                }
                // "C. elegans", "D. melanogaster": one large letter and a dot before a
                // small Latin word is an initial ("C. výročí" is not).
                if single && large && dotted && small_after.is_some_and(|word| ["ans", "ens", "us", "um", "is", "er", "ae", "ii", "ensis"].iter().any(|end| word.ends_with(end))) {
                    return None;
                }
                // A ruler, but not "Evropa XX. století".
                let preposition = before.as_deref().is_some_and(|word| {
                    let word = word.to_lowercase();
                    counted::is_preposition(&word)
                });
                let ruler = after_name && !preposition && !large && (!single || dotted || self.among_numerals) && small_after.is_none_or(|word| !["století", "tisíciletí"].contains(&word));
                let counted = before.as_deref().is_some_and(is_czech_counted);
                if large && !counted && !(dotted && small_after.is_some()) {
                    return None;
                }
                if counted && !(dotted && small_after.is_some()) {
                    self.out.push_str(&czech::cardinal(n, None));
                    if dotted && sentence_ends(rest) {
                        self.out.push('.');
                    }
                    return Some(end + usize::from(dotted));
                }
                // "III;;IV;;V": one letter among numerals stays as written, as they do, not a letter's name.
                if self.among_numerals && single && !ruler && !(dotted && small_after.is_some()) {
                    self.out.push_str(&numeral);
                    return Some(end);
                }
                let form = if ruler {
                    regnal_form(before.as_deref().unwrap_or_default())
                } else if dotted && small_after.is_some() {
                    ordinal_form(self.governing_word(i).as_deref(), &agreeing_word(rest)?)
                } else {
                    return None;
                };
                self.out.push_str(&czech::ordinal(n, form)?);
                // "Karel IV. Lucemburský": a name's epithet, not a new sentence.
                let epithet = ruler && word_after.is_some_and(|word| ["ý", "á", "é", "ého", "ou", "ém", "ým", "ému"].iter().any(|end| word.ends_with(end)));
                if dotted && !epithet && sentence_ends(rest) {
                    self.out.push('.');
                }
                Some(end + usize::from(dotted))
            }
            QuizLanguage::En => {
                let counted = before.as_deref().is_some_and(|word| ENGLISH_COUNTED.contains(&word));
                let regnal = before.as_deref().is_some_and(|word| ENGLISH_RULERS.contains(&word));
                let particle = next_word(&self.chars[end..]).is_some_and(|word| ENGLISH_PARTICLES.contains(&word.as_str()));
                // "Xbox Series X": a model's letter.
                let model = single && numeral == "X" && before.as_deref() == Some("Series");
                if (single && "CDLM".contains(numeral.as_str())) || particle || model || (large && !counted) {
                    return None;
                }
                if counted {
                    self.out.push_str(&english::cardinal(n));
                } else if after_name && (!single || regnal) {
                    self.out.push_str("the ");
                    self.out.push_str(&english::ordinal(n));
                } else {
                    return None;
                }
                Some(end)
            }
        }
    }

    /// Whether the word before `i` starts its sentence ("Catch 22", but
    /// "the Boeing 747").
    fn starts_sentence_at(&self, i: usize) -> bool {
        let mut end = i;
        while end > 0 && is_space(self.chars[end - 1]) {
            end -= 1;
        }
        let start = self.chars[..end].iter().rposition(|c| !c.is_alphabetic()).map_or(0, |at| at + 1);
        self.chars[..start].iter().rev().find(|c| !is_space(**c)).is_none_or(|c| matches!(c, '.' | '!' | '?' | ':' | '"' | '(' | '\u{201e}'))
    }

    /// The word just before `i`, with only spaces between.
    fn word_before(&self, i: usize) -> Option<String> {
        let mut end = i;
        while end > 0 && self.chars[end - 1] == ' ' {
            end -= 1;
        }
        if end == i {
            return None;
        }
        let start = self.chars[..end].iter().rposition(|c| !c.is_alphabetic()).map_or(0, |at| at + 1);
        (start < end).then(|| self.chars[start..end].iter().collect())
    }

    /// The word that sets the case of an ordinal at `i`: the word before
    /// it, or before the ordinal joined to it ("v 18. a 19. století").
    fn governing_word(&self, i: usize) -> Option<String> {
        let text: String = self.chars[i.saturating_sub(120)..i].iter().collect();
        if !text.ends_with(' ') {
            return None;
        }
        let tokens: Vec<&str> = text.split_whitespace().collect();
        let mut k = tokens.len();
        while k >= 2 && CZECH_JOINS.contains(&tokens[k - 1]) && is_ordinal_token(tokens[k - 2]) {
            k -= 2;
        }
        let token = tokens.get(k.checked_sub(1)?)?;
        let word: String = token.chars().rev().take_while(|c| c.is_alphabetic()).collect::<Vec<_>>().into_iter().rev().collect();
        (!word.is_empty()).then_some(word)
    }
}

/// Whether `word` looks like a name: a capital letter, then at least two
/// small ones (so that "Ve" and "Na" starting a sentence are not).
/// Whether `word` is a number or an ordinal written with digits ("5",
/// "5th", "42nd"), as before a street's "St.".
fn is_numbered(word: &str) -> bool {
    word.starts_with(|c: char| c.is_ascii_digit()) && word.trim_start_matches(|c: char| c.is_ascii_digit()).chars().all(char::is_lowercase)
}

/// Whether `word` is one capital letter ("The E St. Band").
fn is_one_capital(word: &str) -> bool {
    let mut chars = word.chars();
    chars.next().is_some_and(char::is_uppercase) && chars.next().is_none()
}

fn is_name(word: &str) -> bool {
    let mut chars = word.chars();
    chars.next().is_some_and(char::is_uppercase) && word.chars().count() > 2 && chars.all(char::is_lowercase)
}

/// The form of a ruler's ordinal by the case of their `name`: "Alžběta
/// II." is "druhá", "Alžběty II." "druhé", "Karla IV." "čtvrtého",
/// "Karlem IV." "čtvrtým"; a name ending otherwise is a king's.
fn regnal_form(name: &str) -> Form {
    let queen = |end: &str| name.strip_suffix(end).is_some_and(|stem| CZECH_QUEENS.contains(&format!("{stem}a").as_str()));
    if CZECH_QUEENS.contains(&name) {
        Form::Nominative(Gender::Feminine)
    } else if queen("ou") {
        Form::Instrumental(Gender::Feminine)
    } else if queen("y") {
        Form::Genitive(Gender::Feminine)
    } else if queen("ě") || queen("e") {
        Form::Locative(Gender::Feminine)
    } else if name.ends_with("em") {
        Form::Instrumental(Gender::Masculine)
    } else if CZECH_KINGS_GENITIVE.contains(&name) {
        Form::Genitive(Gender::Masculine)
    } else if name.strip_suffix('u').or_else(|| name.strip_suffix("ovi")).is_some_and(|stem| CZECH_KINGS_GENITIVE.contains(&format!("{stem}a").as_str())) {
        // "o Karlu IV.", "po Václavovi II."
        Form::Locative(Gender::Masculine)
    } else if gender_before(name) == Gender::Feminine {
        // "Hlava XXII.", "Kniha III.": a feminine noun, not a king.
        Form::Nominative(Gender::Feminine)
    } else {
        Form::Nominative(Gender::Masculine)
    }
}

/// The value of a Roman numeral written the usual way, 1 to 3999; none
/// for anything else ("IIII", "VX", "MIX" is fine).
fn roman_value(numeral: &str) -> Option<u64> {
    const VALUES: [(u64, &str); 13] =
        [(1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")];
    let mut rest = numeral;
    let mut value = 0;
    for (n, symbol) in VALUES {
        while let Some(after) = rest.strip_prefix(symbol) {
            value += n;
            rest = after;
        }
    }
    let canonical = {
        let mut left = value;
        let mut written = String::new();
        for (n, symbol) in VALUES {
            while left >= n {
                written.push_str(symbol);
                left -= n;
            }
        }
        written
    };
    (rest.is_empty() && value > 0 && value < 4000 && canonical == numeral).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cs(text: &str) -> String {
        spoken(text, QuizLanguage::Cs)
    }

    fn en(text: &str) -> String {
        spoken(text, QuizLanguage::En)
    }

    #[test]
    fn czech_numbers_are_words() {
        assert_eq!(cs("V roce 1945 skončila válka."), "V roce tisíc devět set čtyřicet pět skončila válka.");
        assert_eq!(cs("Kolik je 2 + 2?"), "Kolik je dva plus dva?");
        assert_eq!(cs("Má 1 250 obyvatel a 21 000 ovcí."), "Má tisíc dvě stě padesát obyvatel a dvacet jedna tisíc ovcí.");
        assert_eq!(cs("Pí je asi 3,14."), "Pí je asi tři celé čtrnáct.");
        assert_eq!(cs("Agent 007"), "Agent nula nula sedm");
        assert_eq!(cs("Válka trvala 1914–1918."), "Válka trvala tisíc devět set čtrnáct až tisíc devět set osmnáct.");
        assert_eq!(cs("Teplota klesla na -5 °C."), "Teplota klesla na minus pět stupňů Celsia.");
        assert_eq!(cs("2 000 000"), "dva miliony");
    }

    #[test]
    fn a_czech_number_agrees_with_its_unit() {
        assert_eq!(cs("1 km"), "jeden kilometr");
        assert_eq!(cs("2 km"), "dva kilometry");
        assert_eq!(cs("2 Kč"), "dvě koruny");
        assert_eq!(cs("5 Kč"), "pět korun");
        assert_eq!(cs("1 %"), "jedno procento");
        assert_eq!(cs("2,5 km"), "dvě celé pět kilometru");
        assert_eq!(cs("Jel 130 km/h."), "Jel sto třicet kilometrů za hodinu.");
        assert_eq!(cs("Stál 5 mil. Kč."), "Stál pět milionů korun.");
        assert_eq!(cs("Cena je $5 nebo 4 €."), "Cena je pět dolarů nebo čtyři eura.");
        assert_eq!(cs("5 metrů"), "pět metrů", "a word is not a unit");
    }

    #[test]
    fn czech_ordinals_take_the_ending_of_the_word_after_them() {
        assert_eq!(cs("Kdy skončila 2. světová válka?"), "Kdy skončila druhá světová válka?");
        assert_eq!(cs("Ve 14. století"), "Ve čtrnáctém století");
        assert_eq!(cs("Co se stalo po 2. světové válce?"), "Co se stalo po druhé světové válce?");
        assert_eq!(cs("Do 2. světové války"), "Do druhé světové války");
        assert_eq!(cs("ve 3. ročníku a od 19. století"), "ve třetím ročníku a od devatenáctého století");
        assert_eq!(cs("Byl 1. muž na Měsíci."), "Byl první muž na Měsíci.");
        assert_eq!(cs("Kolikátý je 21. ročník?"), "Kolikátý je dvacátý první ročník?");
        assert_eq!(cs("Revoluce začala 17. listopadu 1989."), "Revoluce začala sedmnáctého listopadu tisíc devět set osmdesát devět.");
        assert_eq!(cs("Narodil se 1. 1. 2000 v Brně."), "Narodil se prvního prvního dva tisíce v Brně.");
        assert_eq!(cs("Odpověď je 4. Další otázka."), "Odpověď je čtyři. Další otázka.");
    }

    #[test]
    fn czech_roman_numerals_after_a_name_or_before_a_word_are_ordinals() {
        assert_eq!(cs("Karel IV. založil univerzitu."), "Karel čtvrtý založil univerzitu.");
        assert_eq!(cs("Kdo byl Karel IV.?"), "Kdo byl Karel čtvrtý?");
        assert_eq!(cs("Papež Jan Pavel II"), "Papež Jan Pavel druhý");
        assert_eq!(cs("Ve XX. století"), "Ve dvacátém století");
        assert_eq!(cs("XX. století"), "dvacáté století");
        assert_eq!(cs("Alžběta II. vládla"), "Alžběta druhá vládla");
        assert_eq!(cs("Vitamín C a vitamín D"), "Vitamín cé a vitamín dé", "letters, not numerals, said by their Czech names");
        assert_eq!(cs("V roce 1945"), "V roce tisíc devět set čtyřicet pět");
        assert_eq!(cs("MIX"), "MIX", "a word in capitals is not a numeral when nothing says so");
    }

    #[test]
    fn czech_abbreviations_are_written_out() {
        assert_eq!(cs("Např. pes, kočka atd."), "Například pes, kočka a tak dále.");
        assert_eq!(cs("Tzv. sametová revoluce"), "Takzvaná sametová revoluce");
        assert_eq!(cs("tzv. železná opona"), "takzvaná železná opona");
        assert_eq!(cs("Katedrála sv. Víta a kostel sv. Ludmily"), "Katedrála svatého Víta a kostel svaté Ludmily");
        assert_eq!(cs("Sv. Václav"), "Svatý Václav");
        assert_eq!(cs("V roce 500 př. n. l."), "V roce pět set před naším letopočtem.");
        assert_eq!(cs("Má cca 10 m, tj. hodně."), "Má cirka deset metrů, to jest hodně.");
        assert_eq!(cs("atd. Pak"), "a tak dále. Pak");
        assert_eq!(cs("Satd."), "Satd.", "only a whole word is an abbreviation");
    }

    #[test]
    fn a_czech_time_is_its_hours_and_minutes() {
        assert_eq!(cs("Začíná v 12:30."), "Začíná v dvanáct třicet.");
        assert_eq!(cs("v 8:05"), "v osm nula pět");
        assert_eq!(cs("Skóre 3:2"), "Skóre tři dva");
    }

    #[test]
    fn english_numbers_years_and_ordinals_are_words() {
        assert_eq!(en("In 1945 the war ended."), "In nineteen forty-five the war ended.");
        assert_eq!(en("in 2005 and 2024"), "in two thousand and five and twenty twenty-four");
        assert_eq!(en("1,250 people"), "one thousand two hundred and fifty people");
        assert_eq!(en("It is 3.14 long."), "It is three point one four long.");
        assert_eq!(en("the 21st century"), "the twenty-first century");
        assert_eq!(en("the 2nd and 3rd"), "the second and third");
        assert_eq!(en("It costs $5 or 1 km."), "It costs five dollars or one kilometre.");
        assert_eq!(en("at 7:00"), "at seven o'clock");
        assert_eq!(en("2 + 2 = 4"), "two plus two equals four");
    }

    #[test]
    fn english_roman_numerals_are_rulers_or_counted() {
        assert_eq!(en("Henry VIII had six wives."), "Henry the eighth had six wives.");
        assert_eq!(en("World War II ended in 1945."), "World War two ended in nineteen forty-five.");
        assert_eq!(en("Malcolm X"), "Malcolm X");
        assert_eq!(en("I think so"), "I think so");
    }

    #[test]
    fn english_abbreviations_are_written_out() {
        assert_eq!(en("Dr. Watson, e.g. a doctor"), "Doctor Watson, for example a doctor");
        assert_eq!(en("cats vs. dogs etc."), "cats versus dogs et cetera.");
    }

    #[test]
    fn text_without_anything_to_change_stays_as_it_is() {
        for text in ["Kolik nohou má pavouk?", "Kdo napsal „Babičku“?", "", "AT&T", "C++", "covid-19"] {
            assert_eq!(cs(text), cs(text).as_str());
        }
        assert_eq!(cs("Kolik nohou má pavouk?"), "Kolik nohou má pavouk?");
        assert_eq!(cs("AT&T"), "AT&T");
        assert_eq!(en("C++"), "C++");
    }

    #[test]
    fn an_abbreviation_inside_a_sentence_does_not_end_it() {
        assert_eq!(cs("Např. Praha, tj. Česko"), "Například Praha, to jest Česko");
        assert_eq!(cs("viz str. Kapitola"), "viz strana Kapitola");
        assert_eq!(en("e.g. Paris, i.e. France"), "for example Paris, that is France");
        assert_eq!(cs("V r. 1945 skončila válka."), "V roce tisíc devět set čtyřicet pět skončila válka.");
        assert_eq!(cs("V roce 33 po Kr. a 500 př. Kr."), "V roce třicet tři po Kristu a pět set před Kristem.");
        assert_eq!(cs("Sněžka má 1603 m n. m."), "Sněžka má tisíc šest set tři metrů nad mořem.");
        assert_eq!(cs("hl. m. Praha, ul. Národní"), "hlavní město Praha, ulice Národní");
        assert_eq!(cs("Pieter Brueghel st. a Jan ml."), "Pieter Brueghel starší a Jan mladší.");
        assert_eq!(cs("MUDr. Novák a doc. Ing. Svoboda"), "doktor Novák a docent inženýr Svoboda");
        assert_eq!(cs("v 19. stol."), "v devatenáctém století.");
        assert_eq!(en("Mt. Everest and No. 5"), "Mount Everest and number five");
    }

    #[test]
    fn a_czech_ordinal_agrees_with_more_kinds_of_nouns() {
        assert_eq!(cs("ve 2. kole a v 1. díle"), "ve druhém kole a v prvním díle");
        assert_eq!(cs("do 3. dne"), "do třetího dne");
        assert_eq!(cs("před 2. světovou válkou"), "před druhou světovou válkou");
        assert_eq!(cs("za 1. místo a s 3. místem"), "za první místo a s třetím místem");
        assert_eq!(cs("Kdy začala 1. sv. válka?"), "Kdy začala první světová válka?");
        assert_eq!(cs("po 2. sv. válce"), "po druhé světové válce");
        assert_eq!(cs("v 90. letech a 60. léta"), "v devadesátých letech a šedesátá léta");
        assert_eq!(cs("od 80. let"), "od osmdesátých let");
        assert_eq!(cs("v 18. a 19. století"), "v osmnáctém a devatenáctém století");
        assert_eq!(cs("v 2. polovině 19. století"), "v druhé polovině devatenáctého století");
        assert_eq!(cs("na přelomu XVIII. a XIX. století"), "na přelomu osmnáctého a devatenáctého století");
        assert_eq!(cs("Je to 2. nejvyšší hora."), "Je to druhá nejvyšší hora.");
        assert_eq!(cs("2. část a 3. kategorie"), "druhá část a třetí kategorie");
        assert_eq!(cs("1.–3. místo"), "první až třetí místo");
        assert_eq!(cs("Kdo byl 1.?"), "Kdo byl první?");
        assert_eq!(cs("1. FC Brno"), "první ef cé Brno");
    }

    #[test]
    fn a_czech_rulers_numeral_follows_the_case_of_their_name() {
        assert_eq!(cs("za Karla IV. a Václava II."), "za Karla čtvrtého a Václava druhého.");
        assert_eq!(cs("s Karlem IV."), "s Karlem čtvrtým.");
        assert_eq!(cs("vláda Alžběty II."), "vláda Alžběty druhé.");
        assert_eq!(cs("Karel IV. a Václav IV."), "Karel čtvrtý a Václav čtvrtý.");
        assert_eq!(cs("Karel IV. Lucemburský"), "Karel čtvrtý Lucemburský");
        assert_ne!(cs("Evropa XX. století"), "Evropa dvacátá století", "a century is not a ruler");
    }

    #[test]
    fn operators_and_signs_are_words() {
        assert_eq!(cs("Kolik je 10 / 2 a 8 ÷ 4?"), "Kolik je deset děleno dva a osm děleno čtyři?");
        assert_eq!(cs("3 x 4 a 3x4 a 2 * 3"), "tři krát čtyři a tři krát čtyři a dva krát tři");
        assert_eq!(cs("Kolik je 10 - 3?"), "Kolik je deset minus tři?");
        assert_eq!(cs("Kolik je 5 - 8 a 7 − 3?"), "Kolik je pět minus osm a sedm minus tři?");
        assert_eq!(cs("Válka 1939 - 1945 a 10 - 20 minut"), "Válka tisíc devět set třicet devět až tisíc devět set čtyřicet pět a deset až dvacet minut");
        assert_eq!(cs("Zápas skončil 3–2."), "Zápas skončil tři dva.", "a score is not a range");
        assert_eq!(cs("v letech 1939–45"), "v letech tisíc devět set třicet devět až čtyřicet pět");
        assert_eq!(cs("Bylo –5 °C."), "Bylo minus pět stupňů Celsia.");
        assert_eq!(cs("§ 5 a #1"), "paragraf pět a číslo jedna");
        assert_eq!(cs("Paragraf § 5"), "Paragraf pět");
        assert_eq!(cs("Coca-Cola® je"), "Coca-Cola je");
        assert_eq!(cs("Kolik % lidí?"), "Kolik procent lidí?");
        assert_eq!(en("10 / 2 and #1"), "ten divided by two and number one");
    }

    #[test]
    fn a_dash_down_from_a_large_number_is_a_range_not_a_sum() {
        assert_eq!(cs("V letech 264–146 př. n. l."), "V letech dvě stě šedesát čtyři až sto čtyřicet šest před naším letopočtem.");
        assert_eq!(cs("Vládl 356 – 323 př. n. l."), "Vládl tři sta padesát šest až tři sta dvacet tři před naším letopočtem.");
        assert_eq!(cs("Kolik je 500 - 200 = ?"), "Kolik je pět set minus dvě stě rovná se ?");
        assert_eq!(cs("Zápas skončil 3–2."), "Zápas skončil tři dva.");
        assert_eq!(cs("Kolik je 10 - 3?"), "Kolik je deset minus tři?");
    }

    #[test]
    fn short_words_that_are_also_units_or_abbreviations_stay_words() {
        assert_eq!(cs("v roce 1989 s Václavem Havlem"), "v roce tisíc devět set osmdesát devět s Václavem Havlem");
        assert_eq!(cs("Za 5 s."), "Za pět sekund.");
        assert_eq!(cs("2. tým tabulky a 1. dojem"), "druhý tým tabulky a první dojem");
        assert_eq!(cs("s 3. místem"), "s třetím místem");
        assert_eq!(cs("To patří nám. Kdo to byl?"), "To patří nám. Kdo to byl?");
        assert_eq!(cs("Žil tam obr. Kdo to byl?"), "Žil tam obr. Kdo to byl?");
        assert_eq!(cs("Viz obr. 3 na Václavské nám."), "Viz obrázek tři na Václavské náměstí.");
        assert_eq!(cs("Viz obr. č. 3"), "Viz obrázek číslo tři");
        assert_eq!(cs("Bydlí na nám. Míru"), "Bydlí na náměstí Míru");
    }

    #[test]
    fn one_and_two_agree_with_what_they_count() {
        assert_eq!(cs("1 rok, 2 hodiny, 1 sekundu, 1 bod, 1 syna, 1 oko, 2 ženy, 1 týden"), "jeden rok, dvě hodiny, jednu sekundu, jeden bod, jednoho syna, jedno oko, dvě ženy, jeden týden");
        assert_eq!(cs("Stojí 1 Kč a 2 Kč."), "Stojí jedna koruna a dvě koruny.");
        assert_eq!(cs("2 roky a 2 kola"), "dva roky a dvě kola");
        assert_eq!(cs("10 / 2 a 1 nebo 2"), "deset děleno dva a jedna nebo dva");
    }

    #[test]
    fn an_ordinal_after_a_noun_is_in_the_genitive() {
        assert_eq!(cs("V 60. letech 20. století"), "V šedesátých letech dvacátého století");
        assert_eq!(cs("Umělec 19. století"), "Umělec devatenáctého století");
        assert_eq!(cs("Od 60. let 20. století"), "Od šedesátých let dvacátého století");
        assert_eq!(cs("Vítěz 1. ročníku a autor 9. symfonie"), "Vítěz prvního ročníku a autor deváté symfonie");
        assert_eq!(cs("Na 3. pokus a na 1. máje"), "Na třetí pokus a na prvního máje");
        assert_eq!(cs("Během I. světové války"), "Během první světové války");
        assert_eq!(cs("1000. výročí"), "tisící výročí");
    }

    #[test]
    fn units_numbers_and_signs_without_a_number_before_them() {
        assert_eq!(cs("Kolik km měří rovník? Kolik Kč stojí pivo?"), "Kolik kilometrů měří rovník? Kolik korun stojí pivo?");
        assert_eq!(cs("Stojí 10.000 Kč a 1.500 Kč, má 1.300 obyvatel"), "Stojí deset tisíc korun a tisíc pět set korun, má tisíc tři sta obyvatel");
        assert_eq!(cs("10³ a x² a √16"), "deset na třetí a x na druhou a odmocnina z šestnáct");
        assert_eq!(en("1 000 000 people, 5 in. on Main St."), "one million people, five inches on Main Street.");
        assert_eq!(en("St. Helens"), "Saint Helens");
    }

    #[test]
    fn round_two_cases_read_right() {
        assert_eq!(cs("VLK, KRK A SMRK V ČR"), "Vlk, krk a smrk v čé er");
        assert_eq!(cs("Vlk a SSSR"), "Vlk a es es es er");
        assert_eq!(en("WHAT IS HTTPS AND WHY?"), "What is HTTPS and why?");
        assert_eq!(cs("Otázka 1 zní: kdo? Odpověď 2 patří Brnu."), "Otázka jedna zní: kdo? Odpověď dva patří Brnu.");
        assert_eq!(cs("Mám 1 otázku a 2 odpovědi"), "Mám jednu otázku a dvě odpovědi");
        assert_eq!(cs("Karlovo nám. a Palackého nám. Kde je Husovo nám.?"), "Karlovo náměstí a Palackého náměstí. Kde je Husovo náměstí?");
        assert_eq!(en("Room 3 100 words long and 1 000 000 people"), "Room three one hundred words long and one million people");
        assert_eq!(en("Broad St. Station and Mount St. Helens"), "Broad Street Station and Mount Saint Helens");
    }

    #[test]
    fn abbreviations_are_not_roman_numerals() {
        assert_eq!(cs("Vydal CD a DVD."), "Vydal cé dé a dé vé dé.");
        assert_eq!(cs("Nové CD kapely"), "Nové cé dé kapely");
        assert_eq!(cs("Tričko XL"), "Tričko iks el");
        assert_eq!(cs("Washington DC"), "Washington dé cé");
        assert_eq!(cs("Mission: Impossible III"), "Mission: Impossible tři");
        assert_eq!(cs("Značka BMW a WC"), "Značka bé em vé a vé cé");
        assert_eq!(cs("XL. ročník"), "čtyřicátý ročník");
        assert_eq!(cs("Karel IV. a Ludvík XIV."), "Karel čtvrtý a Ludvík čtrnáctý.");
        assert_eq!(en("Mix CD and size XL"), "Mix CD and size XL");
        assert_eq!(en("Sony MD player and Henry VIII"), "Sony MD player and Henry the eighth");
    }

    #[test]
    fn abbreviations_stay_in_capitals_in_text_in_capitals() {
        assert_eq!(cs("KDO ZALOŽIL NSDAP?"), "Kdo založil NSDAP?");
        assert_eq!(cs("KDO ZALOŽIL USA?"), "Kdo založil ú es á?");
        assert_eq!(cs("USA, SSSR A NDR"), "ú es á, es es es er a en dé er");
        assert_eq!(en("WHAT DOES HTTPS MEAN?"), "What does HTTPS mean?");
    }

    #[test]
    fn czech_numbers_may_be_written_with_dots() {
        assert_eq!(cs("Má 1.300.000 obyvatel."), "Má milion tři sta tisíc obyvatel.");
        assert_eq!(cs("Pí je 3.14."), "Pí je tři celé čtrnáct.");
        assert_eq!(cs("Narodil se 1.1.2000."), "Narodil se prvního prvního dva tisíce.");
    }

    #[test]
    fn text_in_capitals_is_read_as_words_and_short_capitals_are_spelled() {
        assert_eq!(cs("KDO NAPSAL BABIČKU?"), "Kdo napsal babičku?");
        assert_eq!(cs("NATO"), "NATO");
        assert_eq!(cs("ZEMĚPIS A DĚJEPIS"), "Zeměpis a dějepis");
        assert_eq!(cs("KAREL IV"), "Karel čtvrtý");
        assert_eq!(en("WHAT DID I SAY?"), "What did I say?");
        assert_eq!(cs("Star Wars: Epizoda IV a Final Fantasy VII."), "Star Wars: Epizoda čtyři a Final Fantasy sedm.");
        assert_eq!(cs("Vysílá ČT a BBC."), "Vysílá čé té a bé bé cé.");
        assert_eq!(cs("Molekula DNA"), "Molekula dé en á");
        assert_eq!(cs("Napsal R.U.R. a T. G. Masaryk"), "Napsal er ú er a té gé Masaryk");
        assert_eq!(cs("TCP/IP a XX. století"), "TCP/IP a dvacáté století");
    }

    #[test]
    fn english_roman_numerals_alone() {
        assert_eq!(en("World War I and Rocky V"), "World War one and Rocky five");
        assert_eq!(en("Elizabeth I and George V"), "Elizabeth the first and George the fifth");
        assert_eq!(en("Vitamin C and Malcolm X"), "Vitamin C and Malcolm X");
        assert_eq!(en("the 1990s and the 80s"), "the nineteen nineties and the eighties");
    }

    #[test]
    fn times_ranges_and_whole_hours() {
        assert_eq!(cs("Začíná v 20:00."), "Začíná v dvacet hodin.");
        assert_eq!(cs("ve 2:00 a od 8:00 do 12:00"), "ve dvě hodiny a od osmi hodin do dvanácti hodin");
        assert_eq!(cs("Otevřeno 10:00–12:00"), "Otevřeno deset hodin až dvanáct hodin");
        assert_eq!(cs("v 7.30"), "v sedm třicet");
        assert_eq!(cs("Čas 1:05:30"), "Čas jedna nula pět třicet");
        assert_eq!(en("at 7.30"), "at seven thirty");
        assert_eq!(cs("Bylo to 2020-01-15."), "Bylo to patnáctého prvního dva tisíce dvacet.");
        assert_eq!(en("On 2020-01-15."), "On the fifteenth of January twenty twenty.");
    }

    #[test]
    fn more_units_money_and_fractions() {
        assert_eq!(cs("Vítr 5 m/s, 3 kW a 100 ha"), "Vítr pět metrů za sekundu, tři kilowatty a sto hektarů");
        assert_eq!(cs("Trvalo to 10 s."), "Trvalo to deset sekund.");
        assert_eq!(cs("Vyhrál 3 s převahou."), "Vyhrál tři s převahou.");
        assert_eq!(cs("Stojí 49,90 Kč nebo 100,-"), "Stojí čtyřicet devět korun devadesát nebo sto korun");
        assert_eq!(cs("Stojí 20 EUR."), "Stojí dvacet eur.");
        assert_eq!(cs("Jel 5 km. dlouhou trasu"), "Jel pět kilometrů dlouhou trasu");
        assert_eq!(cs("Stál $5 mil."), "Stál pět milionů dolarů.");
        assert_eq!(en("It cost $1 million or $3.99."), "It cost one million dollars or three dollars ninety-nine.");
        assert_eq!(en("6 ft or 2 lbs"), "six feet or two pounds");
        assert_eq!(cs("½ litru a 2½ hodiny a 3/4 hodiny"), "půl litru a dva a půl hodiny a tři čtvrtiny hodiny");
        // A slash is a fraction only where the text says a quantity (BF492).
        assert_eq!(cs("Kapitola 3/4 a 3/4"), "Kapitola tři/čtyři a tři/čtyři");
        assert_eq!(en("2 1/2 cups"), "two and a half cups");
        assert_eq!(cs("Rozlišení 4K a 3D"), "Rozlišení čtyři K a tři D");
        assert_eq!(en("2.5k copies for £5m"), "two point five thousand copies for five million pounds");
        assert_eq!(cs("Má 2,5k odběratelů a ve 20.15 h začne"), "Má dvě celé pět tisíce odběratelů a ve dvacet patnáct hodin začne"); // BF528
    }

    #[test]
    fn letters_are_said_alone() {
        assert_eq!((letter(0, QuizLanguage::Cs), letter(3, QuizLanguage::Cs), letter(1, QuizLanguage::En)), ("Á", "Dé", "B"));
        assert_eq!(letter(6, QuizLanguage::Cs), "");
    }

    #[test]
    fn roman_numerals_are_read_only_when_written_the_usual_way() {
        assert_eq!((roman_value("IV"), roman_value("MCMXLV"), roman_value("XX")), (Some(4), Some(1945), Some(20)));
        assert_eq!((roman_value("IIII"), roman_value("VX"), roman_value("")), (None, None, None));
    }
}
