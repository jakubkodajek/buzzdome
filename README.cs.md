<p align="center">
  <img src="app/src-tauri/icons/128x128@2x.png" width="128" height="128" alt="Logo Buzzdome">
</p>

<h1 align="center">Buzzdome</h1>

<p align="center">
  Desktopová kvízová show pro živé akce.<br>
  Otázky na projektoru, hráči s bezdrátovými bzučáky, moderátor řídí vše z jednoho notebooku.
</p>

<p align="center">
  <a href="README.md">English</a> · <b>Česky</b>
</p>

---

Buzzdome provede kvízový večer od začátku do konce: napsání kvízu,
registraci týmů, otázky s časomírou a zvuky, body i konečné pořadí. Běží
offline na jednom notebooku, bez serveru a bez mobilů. Každý krok show se
uloží na disk dřív, než se objeví na obrazovce, takže když aplikace spadne
nebo se notebook restartuje, show pokračuje tam, kde skončila.

Funguje na Windows a macOS. Rozhraní je česky a anglicky.

Buzzdome je samostatný projekt. Není spojený s autory žádného jiného
kvízového softwaru ani jimi podporovaný.

## Obsah

- [Co umí](#co-umí)
- [Instalace](#instalace)
- [Jak odehrát show](#jak-odehrát-show)
- [Soubory kvízů](#soubory-kvízů)
- [Psaní kvízů s AI](#psaní-kvízů-s-ai)
- [Sestavení ze zdrojového kódu](#sestavení-ze-zdrojového-kódu)
- [Struktura repozitáře](#struktura-repozitáře)
- [Dokumentace](#dokumentace)
- [Licence](#licence)

## Co umí

**Dvě okna.** *Režie* běží na obrazovce notebooku: posouvá show dál,
ukazuje stav každého bzučáku a moderátor v ní může opravit body. Okno
*projektoru* ukazuje snímky přes celou obrazovku na druhém monitoru a samo
nic nerozhoduje.

**Typy otázek.** U otázky, na kterou odpovídají všichni, vybírá každý tým
A až D, než doběhne časomíra. U otázky s rychlou odpovědí odpovídá nahlas
tým, který stiskl první, moderátor odpověď uzná nebo neuzná a na řadu
přijde další tým ve frontě. Kvíz může mít i informační snímky, vysvětlení,
výsledky kola a závěrečné stupně vítězů.

**Bezdrátové bzučáky.** Buzzdome ovládá bzučáky Enjoy 303S RGB (až 64 na
jeden přijímač) přes jejich USB přijímač. Pořadí stisků u rychlé odpovědi
určuje vlastní časovač každého bzučáku, ne počítač. Světla bzučáků ukazují
stavy připraven, odpověděl, zamčeno, první, správně a špatně, v barvách,
které si moderátor vybere. Show jde řídit i ručním ovladačem moderátora.
Klávesnice a bzučáky na obrazovce fungují vždy, s hardwarem i bez něj.

**Editor kvízů.** Editor snímků s pásem karet, náhledy, živým plátnem,
panelem vlastností a tabulkovým zobrazením. Obrázky, video, zvuk a
textová pole jde na snímku volně rozmístit. Nechybí zpět, rozpracovaný
kvíz odolný proti pádu a zkušební spuštění.

**Import a export.** Otázky jde načíst z tabulek Excel, OpenDocument a CSV
a vyexportovat do CSV. Výsledky jde vyexportovat do CSV, vytisknout nebo
uložit jako PDF.

**Vzhled a zvuk.** Dvanáct vestavěných motivů, pět podob časomíry, pozadí
pro každou obrazovku, uvítací obrazovka s logem kvízu, knihovna zvuků se
zvukem pro každý okamžik show a přehrávač médií se zvukovým panelem pro
moderátora.

**Předčítání.** Otázky a odpovědi umí přečíst hlas, který běží offline
přímo v notebooku, česky nebo anglicky.

**Scénická světla.** DMX přes USB rozhraní, Art-Net a sACN, se světelnými
scénami, které sledují průběh show. Zprávy OSC a MIDI umí řídit další
software na show.

**Show odolná proti pádu.** Každý krok se zapíše do deníku dřív, než se
ukáže. Show, která spadla nebo byla zavřená, jde obnovit z úvodní
obrazovky.

## Instalace

Nejnovější instalátor stáhnete ze
[stránky Releases](https://github.com/jakubkodajek/Buzzdome/releases/latest):

| Systém | Soubor |
| --- | --- |
| Windows 10 a 11 | `Buzzdome_x64-setup.exe` |
| macOS (Intel i Apple silicon) | `Buzzdome_universal.dmg` |

Nainstalovaná aplikace pak sama nabídne každou novější verzi, když se
režie otevře bez běžící show.

Instalátory zatím nejsou podepsané certifikátem Windows ani Apple:

- **Windows:** SmartScreen při prvním spuštění varuje. Zvolte *Další
  informace* a pak *Přesto spustit*.
- **macOS:** aplikaci jednou otevřete, pak jděte do *Nastavení systému ›
  Soukromí a zabezpečení* a zvolte *Přesto otevřít*. Pokud se macOS zeptá,
  povolte *Sledování vstupu*, aby aplikace mohla číst přijímač bzučáků.

Zkušební sestavení mezi vydáními, včetně balíčků pro Linux, vytváří
workflow *Build* v GitHub Actions (*Run workflow*, pak stáhnout artefakt
`buzzdome-windows`, `buzzdome-macos` nebo `buzzdome-linux`). Na Linuxu
nainstalujte pravidlo udev, které ukazuje karta *Přijímač* v režii, aby
přijímač šel otevřít bez roota.

## Jak odehrát show

1. Na úvodní obrazovce režie otevřete kvíz: nedávný soubor, *Otevřít
   kvíz…* nebo *Ukázkový kvíz*.
2. Otevřete okno projektoru. Roztáhne se přes celou obrazovku na monitoru
   vybraném v *Nastavení*.
3. Připojte přijímač bzučáků. Karta *Přijímač* ho najde a vypíše každý
   bzučák, jakmile ho někdo stiskne. Bez přijímače použijte klávesnici nebo
   bzučáky na obrazovce.
4. Zaregistrujte týmy. Bzučák se přihlásí stiskem a názvy týmů jde
   připravit předem.
5. Show řiďte tlačítkem *Další*, klávesnicí nebo ovladačem. Režie nabízí
   jen kroky, které v tu chvíli dávají smysl.

Před show režie zkontroluje přijímač, bzučáky, projektor, zvuk, hlas pro
předčítání a volné místo na disku. Postup zkoušky se skutečným hardwarem je v
[`docs/hardware-test.md`](docs/hardware-test.md) (anglicky).

## Soubory kvízů

Kvíz je jeden soubor `.quiz`: archiv ZIP s verzovaným `quiz.json` a složkou
`media/`. Formát je stabilní a zdokumentovaný, takže kvízy napsané dnes
půjdou otevřít i v dalších verzích. Popisuje ho
[`docs/quiz-format.md`](docs/quiz-format.md) a úplný příklad je
[`samples/demo-quiz.json`](samples/demo-quiz.json).

## Psaní kvízů s AI

AI může s kvízem pomoct dvěma způsoby.

- **AI aplikace v počítači.** Buzzdome funguje jako MCP server pro Claude
  Desktop, Antigravity, Codex a další aplikace, které spouštějí lokální MCP
  servery. Připojíte ji v *Soubor › AI asistenti* a pak ji v jejím chatu
  požádáte o kvíz na zvolené téma. Aplikace má přístup jen do jedné
  složky, kterou vyberete.
- **AI asistent v editoru kvízů.** Panel s chatem přímo v editoru, který
  používá model běžící ve vašem počítači (například přes Ollama nebo
  LM Studio). Umí navrhnout otázky, přečíst obrázky, přepsat nahrávku a
  dohledat informace na webu.

Podrobnosti jsou v [`docs/ai-assistants.md`](docs/ai-assistants.md)
(anglicky).

## Sestavení ze zdrojového kódu

Buzzdome je postavený na [Tauri 2](https://tauri.app): jádro je v Rustu,
rozhraní v Reactu s TypeScriptem.

### Co je potřeba

- **Rust** ve verzi uvedené v [`rust-toolchain.toml`](rust-toolchain.toml)
  (rustup ji stáhne sám).
- **Node.js 22.**
- **Windows:** Rust s toolchainem MSVC a Microsoft C++ Build Tools
  (*Desktop development with C++*). WebView2 je součástí Windows 10 od
  verze 1803. Přijímač je zařízení HID a nepotřebuje ovladač.
- **macOS:** Xcode Command Line Tools.
- **Linux:** balíčky WebKitGTK pro Tauri a k tomu `libudev-dev` a
  `libasound2-dev`. Úplný seznam je v
  [`.github/actions/linux-deps/action.yml`](.github/actions/linux-deps/action.yml).

### Příkazy

`Makefile` spustí každý krok ve správném pořadí:

```sh
make setup     # nainstaluje závislosti UI a stáhne knihovny hlasu (jednou)
make dev       # spustí aplikaci ve vývojovém režimu
make check     # lint, kontrola typů, build a všechny testy, stejně jako CI
make preview   # náhled UI v prohlížeči s napodobeným backendem
make e2e       # end-to-end testy skutečné aplikace (Linux)
make soak      # tisíce náhodných show a cvičných pádů
make help      # vypíše všechny cíle
```

Instalátor pro aktuální systém:

```sh
cd app && npm run tauri build
```

Na Windows vznikne instalátor `.exe` (NSIS) i `.msi`. Pokud krok MSI selže
na `light.exe`, zapněte VBSCRIPT v *Nastavení › Aplikace › Volitelné
funkce*, nebo sestavte jen `.exe` příkazem
`npm run tauri build -- --bundles nsis`.

Jednotlivé příkazy za každým cílem jsou v
[`AGENTS.md`](AGENTS.md#commands).

### Průběžná integrace (CI)

- [`build.yml`](.github/workflows/build.yml) při každém pushi spustí lint a
  testy, testy na Windows a na požádání sestaví zkušební instalátory.
- [`e2e.yml`](.github/workflows/e2e.yml) spouští end-to-end testy na
  Linuxu i na Windows při každém pushi.
- [`nightly.yml`](.github/workflows/nightly.yml) každou noc odehraje
  30 000 náhodných show, 10 000 cvičných pádů a opakované end-to-end testy.
- [`release.yml`](.github/workflows/release.yml) po pushnutí tagu verze
  sestaví, podepíše a zveřejní vydání
  ([`docs/releasing.md`](docs/releasing.md)).

## Struktura repozitáře

```text
app/
  src/            React UI: director/ (režie), host/ (snímky projektoru), editor/
  src-tauri/      Tauri: příkazy, okna, vlákno show, deník, vestavěné motivy
  e2e/            end-to-end testy přes WebDriver
crates/
  quiz-core/      model hry, stavový automat, bodování (čisté, bez I/O)
  quiz-file/      soubory .quiz, média, import a export tabulek
  buzzers/        rozhraní ovladačů bzučáků, USB-HID přijímač, protokol Enjoy 303S
  lights/         scénická světla: DMX, Art-Net, sACN, OSC, MIDI
  voice/          předčítání a rozpoznávání řeči offline
  quiz-ai/        JSON Schema kvízu, MCP server, logika AI asistenta
  show-sim/       náhodné kvízy a show pro zátěžové testy
docs/             specifikace, architektura, návrh, formát kvízu, vydávání
  adr/            záznamy architektonických rozhodnutí
  memory/         projektové poznámky pro lidi i AI agenty
samples/          ukázkový kvíz, který se dodává s aplikací
.claude/          AI agenti, skilly a hooky pro vývoj
```

Architektura na jedné stránce je v
[`docs/architecture.md`](docs/architecture.md).

## Dokumentace

Technická dokumentace je v angličtině.

| Dokument | Obsah |
| --- | --- |
| [`docs/architecture.md`](docs/architecture.md) | kód na jedné stránce: vrstvy, invarianty, kde co měnit |
| [`docs/design.md`](docs/design.md) | celý návrh: vlákna, bzučáky a jejich protokol, světla, build a vydávání |
| [`docs/specification.md`](docs/specification.md) | požadavky s ID a jejich stav |
| [`docs/quiz-format.md`](docs/quiz-format.md) | formát souboru `.quiz` |
| [`docs/ai-assistants.md`](docs/ai-assistants.md) | připojení AI aplikací, AI asistent v editoru, nástroje MCP |
| [`docs/hardware-test.md`](docs/hardware-test.md) | postup zkoušky se skutečným přijímačem a bzučáky |
| [`docs/releasing.md`](docs/releasing.md) | jak se vydávají verze a jak se nainstalované aplikace aktualizují |
| [`AGENTS.md`](AGENTS.md) | pokyny pro AI agenty, kteří na repozitáři pracují |

## Licence

Copyright © 2026 Jakub Kodajek, všechna práva vyhrazena. Buzzdome je
proprietární software pro autorovy neziskové akce, viz [`LICENSE`](LICENSE).
Přibalené soubory třetích stran mají vlastní licence:

- písma motivů pod SIL Open Font License (`OFL.txt` u každého písma v
  `app/src-tauri/themes/*/fonts/`);
- data svítidel z Open Fixture Library pod licencí MIT
  (`crates/lights/data/OPEN-FIXTURE-LIBRARY-LICENSE`).
