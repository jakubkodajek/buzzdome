//! Questions from a spreadsheet and to one (spec QZ-8). An import reads an
//! Excel or OpenDocument workbook or a CSV file into tables, makes slides of
//! them (`quiz_core::import_tables`) and copies the media files their cells
//! name into the quiz. An export writes the slides as a CSV file and the
//! media next to it, under their own names.

use crate::{place_file, write_atomic, Context, FileAction, MediaSource, QuizFileError, Result};
use calamine::{open_workbook_auto, Data, DataRef, Range, Reader, SheetType, SheetVisible, Sheets, XlsxError};
use quiz_core::{defused, export_table, exported_media, import_tables, is_safe_reference, rows_without_correct, Category, CellType, ImportIssue, ImportNote, MediaKind, Quiz, QuizLanguage, Slide, Table, TypedCell};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufReader, Read};
use std::path::{Component, Path, PathBuf};
use ts_rs::TS;

const UTF8_BOM: &[u8] = b"\xef\xbb\xbf";

/// Spreadsheet files questions are imported from.
pub const SHEET_EXTENSIONS: [&str; 5] = ["xlsx", "xlsm", "xls", "ods", "csv"];
/// The file a quiz is exported to.
pub const CSV_EXTENSION: &str = "csv";

/// The largest spreadsheet file read, and the most its parts may unpack to
/// (a workbook is a ZIP archive): a sheet of questions is far smaller, and
/// an import runs in the same process as a show.
pub const MAX_SHEET_BYTES: u64 = 50 << 20;
/// The most rows an import reads, over all sheets.
pub const MAX_SHEET_ROWS: usize = 10_000;
/// The most columns a sheet may span: far more than the template has.
pub const MAX_SHEET_COLUMNS: usize = 200;
/// The most text an import reads, in bytes over all sheets, their names
/// included. A sheet of 10,000 questions with long texts holds under 10 MB;
/// without a limit, cells that all name one long shared string would take
/// gigabytes.
pub const MAX_SHEET_TEXT_BYTES: usize = 16 << 20;
/// The most cells an import names as stored as another type of value than
/// text (`Table::typed`), over all sheets: enough to show the author which
/// cells to check.
pub const MAX_SHEET_TYPED_CELLS: usize = 1_000;
/// The most JSON the sheet reader process reports (`SheetRead`): the
/// tables of the largest import read.
pub const MAX_SHEET_REPORT_BYTES: usize = report_bound(Room::FULL);

/// The slides of a spreadsheet, ready for the editor to insert, and what
/// the import could not take over as the sheet has it.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SheetImport {
    pub slides: Vec<Slide>,
    pub notes: Vec<ImportNote>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SheetExport {
    /// Media files next to the sheet, each once.
    pub media: usize,
    /// Media the quiz names that are not in it: their cells stay empty.
    pub missing: Vec<String>,
    /// Media the quiz names outside its media folder (an absolute path, a
    /// `..`), or that are no picture, sound or video by their name, never
    /// read: their cells stay empty.
    pub refused: Vec<String>,
    /// The sheet rows of questions with answers but none correct, which an
    /// import of the sheet would give a correct answer.
    pub unmarked: Vec<u32>,
}

/// Makes slides of the `tables` read from the spreadsheet at `path` (see
/// `read_tables`) and copies the media they use into the package folder
/// `root`. Answers with none marked right are shuffled with `seed`, and a
/// row naming one of `categories` gets its id (see `import_tables`). A media
/// file is looked for where its cell says, relative to the spreadsheet, and
/// else next to it by its name, so a sheet made on another computer works
/// with its media beside it. A file taken from outside the sheet's folder
/// gets a note; a network or device path is never read. A flag cell reads
/// in the quiz's `language` (`TRUE`, `PRAVDA`), and a text cell stored as
/// another type of value gets a note (`ImportIssue::TypedValue`).
pub fn import_sheet(path: &Path, tables: &[Table], categories: &[Category], root: &Path, seed: u64, language: QuizLanguage) -> Result<SheetImport> {
    let tables: Vec<Table> = tables.iter().map(|table| flags_in(table, language)).collect();
    let imported = import_tables(&tables, categories, seed)?;
    let folder = path.parent().unwrap_or(Path::new(""));
    let mut notes = imported.notes;
    // The reference each file got and whether it came from outside the sheet's folder, or why it got none.
    let mut copied: BTreeMap<String, std::result::Result<(String, bool), ImportIssue>> = BTreeMap::new();
    let mut slides = Vec::new();
    for (place, mut slide) in imported.slides {
        let files: Vec<String> = slide.media().into_iter().map(|(file, _)| file.to_string()).collect();
        for file in files {
            if !copied.contains_key(&file) {
                let import = |source: &Path| crate::import_media(root, MediaSource::File(source));
                let reference = match find_media(folder, &file) {
                    Found::Beside(source) => Ok((import(&source)?, false)),
                    Found::Outside(source) => Ok((import(&source)?, true)),
                    Found::NetworkPath => Err(ImportIssue::NetworkPath { file: file.clone() }),
                    Found::Missing => Err(ImportIssue::FileNotFound { file: file.clone() }),
                };
                copied.insert(file.clone(), reference);
            }
            match &copied[&file] {
                Err(issue) => {
                    notes.add(issue.clone(), &place);
                    slide.remove_media(&file);
                }
                Ok((_, true)) => notes.add(ImportIssue::FileOutsideSheetFolder { file: file.clone() }, &place),
                Ok((_, false)) => {}
            }
        }
        slides.push(slide);
    }
    let renamed: BTreeMap<String, String> = copied.into_iter().filter_map(|(file, reference)| Some((file, reference.ok()?.0))).collect();
    for slide in &mut slides {
        slide.rename_media(&renamed);
    }
    Ok(SheetImport { slides, notes: notes.into_vec() })
}

/// `table` with its flag cells worded in `language`: the reader words them
/// in Czech (`cell_text`), as it does not know the quiz.
fn flags_in(table: &Table, language: QuizLanguage) -> Table {
    let mut table = table.clone();
    if language == QuizLanguage::Cs {
        return table;
    }
    for cell in table.typed.iter().filter(|cell| cell.kind == CellType::Flag) {
        if let Some(text) = table.rows.get_mut(cell.row as usize).and_then(|row| row.get_mut(cell.column as usize)) {
            *text = match text.as_str() {
                "PRAVDA" => "TRUE".to_string(),
                "NEPRAVDA" => "FALSE".to_string(),
                _ => continue,
            };
        }
    }
    table
}

/// Where the file a media cell names was found.
enum Found {
    /// In the sheet's folder or one below it.
    Beside(PathBuf),
    /// Where a full path, or a path out of the sheet's folder, says.
    Outside(PathBuf),
    /// Named by a network or device path and not next to the sheet.
    NetworkPath,
    Missing,
}

/// The file a media cell names: where it says, then by its name next to the
/// sheet. A network or device path (`\\server\share`, `\\?\`, `\\.\`,
/// `\??\`, or with forward slashes) is not looked at, as Windows would
/// contact the server, and sign in to it, just to see whether the file is
/// there.
fn find_media(folder: &Path, file: &str) -> Found {
    let network = crate::network_or_device(file);
    // A sheet made on Windows may name subfolders with backslashes.
    let portable = if cfg!(windows) { file.to_string() } else { file.replace('\\', "/") };
    let said = folder.join(&portable);
    if !network && said.is_file() {
        let inside = Path::new(&portable).components().all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
        return if inside { Found::Beside(said) } else { Found::Outside(said) };
    }
    // A path from another computer, in either system's form, may still name a file next to the sheet.
    let name = Path::new(file.rsplit(['/', '\\']).next().unwrap_or(file));
    let plain_name = matches!(name.components().collect::<Vec<_>>()[..], [Component::Normal(_)]);
    match folder.join(name) {
        beside if plain_name && beside.is_file() => Found::Beside(beside),
        _ if network => Found::NetworkPath,
        _ => Found::Missing,
    }
}

/// What reading a spreadsheet gave, as the app's sheet reader process
/// reports it. The app reads spreadsheets in a process of its own, so a
/// file that breaks a parser cannot end a running show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SheetRead {
    Tables(Vec<Table>),
    TooLarge,
    Unreadable(String),
}

impl SheetRead {
    /// Reads the spreadsheet at `path` (see `read_tables`).
    pub fn of(path: &Path) -> SheetRead {
        match read_tables(path) {
            Ok(tables) => SheetRead::Tables(tables),
            Err(QuizFileError::SpreadsheetTooLarge) => SheetRead::TooLarge,
            Err(QuizFileError::Spreadsheet(reason)) => SheetRead::Unreadable(reason),
            // The system's own message, which the Director shows as it is.
            Err(QuizFileError::Io { source, .. }) => SheetRead::Unreadable(source.to_string()),
            Err(other) => SheetRead::Unreadable(other.to_string()),
        }
    }

    pub fn into_result(self) -> Result<Vec<Table>> {
        match self {
            SheetRead::Tables(tables) => Ok(tables),
            SheetRead::TooLarge => Err(QuizFileError::SpreadsheetTooLarge),
            SheetRead::Unreadable(reason) => Err(QuizFileError::Spreadsheet(reason)),
        }
    }
}

/// The tables of a workbook's visible worksheets, or of a CSV file, within
/// `MAX_SHEET_BYTES`, `MAX_SHEET_ROWS`, `MAX_SHEET_COLUMNS` and
/// `MAX_SHEET_TEXT_BYTES`. A sheet without cells is left out, as an import
/// skips it anyway.
pub fn read_tables(path: &Path) -> Result<Vec<Table>> {
    read_tables_within(path, MAX_SHEET_BYTES, Room::FULL)
}

/// Team names from the bytes of a text or CSV file (specification SF-5):
/// each line of a text file, or the first column of a CSV file (`csv`),
/// decoded as a spreadsheet's CSV is (`decode`: a byte-order mark, UTF-8 or
/// Windows-1250), blank ones left out. The core cleans them up
/// (`Command::SetTeams`).
pub fn team_names(bytes: &[u8], csv: bool) -> Result<Vec<String>> {
    if bytes.len() as u64 > quiz_core::MAX_TEAM_FILE_KB << 10 {
        return Err(QuizFileError::TeamFileTooLarge);
    }
    let names: Vec<String> = if csv {
        csv_cells(bytes, Room::FULL, Cells::Names)?.rows.into_iter().filter_map(|row| row.into_iter().next()).collect()
    } else {
        decode_text(bytes).split(['\r', '\n']).map(str::to_owned).collect()
    };
    Ok(names.into_iter().map(|name| name.trim().to_owned()).filter(|name| !name.is_empty()).collect())
}

/// How much of a spreadsheet is still read: rows and bytes of text.
#[derive(Debug, Clone, Copy)]
struct Room {
    rows: usize,
    text: usize,
    /// Cells still named as stored as another type of value (`Table::typed`).
    typed: usize,
}

impl Room {
    const FULL: Room = Room { rows: MAX_SHEET_ROWS, text: MAX_SHEET_TEXT_BYTES, typed: MAX_SHEET_TYPED_CELLS };

    /// What is left once `table`, which has rows, is read; `table` and
    /// `csv_table` refuse a table that does not fit, and `table` names
    /// no more typed cells than there is room for.
    fn after(self, table: &Table) -> Room {
        Room { rows: self.rows - table.rows.len(), text: self.text - text_bytes(table), typed: self.typed - table.typed.len() }
    }
}

fn text_bytes(table: &Table) -> usize {
    table.name.len() + table.rows.iter().flatten().map(String::len).sum::<usize>()
}

/// The most JSON that tables read within `room` take as a `SheetRead`:
/// each byte of text at most six (a control character is written
/// `\u001f`), each cell three more (quotes and comma), each row three
/// (brackets and comma) and each table, which has a row, its fields. Each
/// typed cell takes its fields, a comma between it and the one before, and
/// a table with one the list.
const fn report_bound(room: Room) -> usize {
    const TABLE: usize = r#"{"name":"","first_row":4294967295,"rows":[]},"#.len();
    const REPORT: usize = r#"{"Tables":[]}"#.len();
    const TYPED: usize = r#"{"row":4294967295,"column":4294967295,"kind":"DateTime"}"#.len();
    const TYPED_LIST: usize = r#","typed":[]"#.len();
    let typed_tables = if room.typed < room.rows { room.typed } else { room.rows };
    let typed = TYPED * room.typed + (room.typed - typed_tables) + TYPED_LIST * typed_tables;
    6 * room.text + 3 * room.rows * MAX_SHEET_COLUMNS + 3 * room.rows + TABLE * room.rows + typed + REPORT
}

fn read_tables_within(path: &Path, max_bytes: u64, mut room: Room) -> Result<Vec<Table>> {
    let size = fs::metadata(path).context(FileAction::Read, path)?.len();
    if size > max_bytes || unpacked_size(path, max_bytes)? > max_bytes {
        return Err(QuizFileError::SpreadsheetTooLarge);
    }
    let extension = path.extension().map(|extension| extension.to_string_lossy().to_ascii_lowercase());
    if extension.as_deref() == Some("csv") {
        let bytes = fs::read(path).context(FileAction::Read, path)?;
        let table = csv_table(&bytes, room)?;
        return Ok(if table.rows.is_empty() { Vec::new() } else { vec![table] });
    }
    let mut workbook = open_workbook_auto(path).map_err(unreadable)?;
    let sheets = workbook.sheets_metadata().to_vec();
    let mut tables = Vec::new();
    for sheet in sheets.into_iter().filter(|sheet| sheet.typ == SheetType::WorkSheet && sheet.visible == SheetVisible::Visible) {
        let table = sheet_table(&mut workbook, sheet.name, room)?;
        if !table.rows.is_empty() {
            room = room.after(&table);
            tables.push(table);
        }
    }
    Ok(tables)
}

fn unreadable(e: impl std::fmt::Display) -> QuizFileError {
    QuizFileError::Spreadsheet(e.to_string())
}

/// A worksheet as a table that fits in `room`. An Excel sheet is read cell
/// by cell, so a cell far off is refused before the sheet takes memory for
/// the cells in between; the parser reads an `.xls` or `.ods` sheet whole
/// (the app's sheet reader process stops it past a memory limit).
fn sheet_table(workbook: &mut Sheets<BufReader<fs::File>>, name: String, room: Room) -> Result<Table> {
    let text = |value: &DataRef| {
        let value = Data::from(value.clone());
        (cell_text(&value), cell_type(&value))
    };
    match workbook {
        Sheets::Xlsx(book) => match book.worksheet_cells_reader(&name) {
            Ok(mut cells) => {
                let cells = std::iter::from_fn(|| cells.next_cell().transpose());
                table(name, cells.map(|cell| cell.map(|cell| (cell.get_position(), text(cell.get_value()))).map_err(unreadable)), room)
            }
            Err(XlsxError::NotAWorksheet(_)) => Ok(Table { name, first_row: 1, ..Table::default() }),
            Err(e) => Err(unreadable(e)),
        },
        Sheets::Xlsb(book) => {
            let mut cells = book.worksheet_cells_reader(&name).map_err(unreadable)?;
            let cells = std::iter::from_fn(|| cells.next_cell().transpose());
            table(name, cells.map(|cell| cell.map(|cell| (cell.get_position(), text(cell.get_value()))).map_err(unreadable)), room)
        }
        whole => {
            let range = whole.worksheet_range(&name).map_err(unreadable)?;
            let (top, left) = range.start().unwrap_or((0, 0));
            // An OpenDocument sheet gives a formula's error as text (`#N/A`).
            let formulas = if matches!(whole, Sheets::Ods(_)) { whole.worksheet_formula(&name).map_err(unreadable)? } else { Range::default() };
            let cells = range.used_cells().map(|(row, column, value)| {
                let at = (top + row as u32, left + column as u32);
                let error = matches!(value, Data::String(text) if is_error_text(text)) && formulas.get_value(at).is_some_and(|formula| !formula.is_empty());
                let value = if error { &Data::Empty } else { value };
                Ok((at, (cell_text(value), cell_type(value))))
            });
            table(name, cells, room)
        }
    }
}

/// Whether a formula's text is an error as LibreOffice words it: `#N/A`,
/// `#DIV/0!`, `#NAME?`, `Err:502`, `Chyba:502`; not `#FF0000`.
fn is_error_text(text: &str) -> bool {
    if let Some(name) = text.strip_prefix('#') {
        return name == "N/A" || name.len() > 1 && name.ends_with(['!', '?']) && !name.contains(|c: char| c.is_whitespace() || c.is_lowercase());
    }
    let number = text.strip_prefix("Err:").or_else(|| text.strip_prefix("Chyba:"));
    number.is_some_and(|number| number.len() == 3 && number.chars().all(|c| c.is_ascii_digit()))
}

/// A sheet's table from its cells and their (row, column), in any order.
/// Its rows run from the first row with a value to the last, and cells keep
/// their columns, so a note can name a column by its letters. Refused as
/// soon as the cells with a value span more rows than `room` has or more
/// than `MAX_SHEET_COLUMNS` columns, or hold more text with the name. A
/// cell stored as another type of value than text is named in
/// `Table::typed` while `room` has room for it.
fn table(name: String, cells: impl Iterator<Item = Result<((u32, u32), (String, Option<CellType>))>>, room: Room) -> Result<Table> {
    let mut filled = Vec::new();
    let mut typed = Vec::new();
    let (mut top, mut bottom, mut right) = (u32::MAX, 0, 0);
    let mut text_bytes = name.len();
    for cell in cells {
        let ((row, column), (text, kind)) = cell?;
        if text.is_empty() {
            continue;
        }
        if let Some(kind) = kind.filter(|_| typed.len() < room.typed) {
            typed.push(TypedCell { row, column, kind });
        }
        (top, bottom, right) = (top.min(row), bottom.max(row), right.max(column));
        text_bytes += text.len();
        if (bottom - top) as usize >= room.rows || right as usize >= MAX_SHEET_COLUMNS || text_bytes > room.text {
            return Err(QuizFileError::SpreadsheetTooLarge);
        }
        filled.push((row, column, text));
    }
    if filled.is_empty() {
        return Ok(Table { name, first_row: 1, ..Table::default() });
    }
    let mut rows = vec![vec![String::new(); right as usize + 1]; (bottom - top) as usize + 1];
    for (row, column, text) in filled {
        rows[(row - top) as usize][column as usize] = text;
    }
    for cell in &mut typed {
        cell.row -= top;
    }
    Ok(Table { name, first_row: top.saturating_add(1), rows, typed })
}

/// What a workbook that is a ZIP archive (xlsx, xlsm, ods) unpacks to,
/// counted by unpacking it (an archive's own sizes may lie) up to just past
/// `max`; 0 for any other file, which its parser reads as it is.
fn unpacked_size(path: &Path, max: u64) -> Result<u64> {
    let file = fs::File::open(path).context(FileAction::Read, path)?;
    let Ok(mut archive) = zip::ZipArchive::new(file) else { return Ok(0) };
    let mut total = 0;
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|e| QuizFileError::Spreadsheet(e.to_string()))?;
        total += std::io::copy(&mut entry.take(max + 1 - total), &mut std::io::sink()).context(FileAction::Read, path)?;
        if total > max {
            break;
        }
    }
    Ok(total)
}

/// The type of value a cell holds when it is no text whose words
/// `cell_text` may change: a flag, a date or time, or a number that is no
/// whole number (a percentage, or a decimal comma, reads as `0.71`).
fn cell_type(cell: &Data) -> Option<CellType> {
    match cell {
        Data::Bool(_) => Some(CellType::Flag),
        Data::DateTime(_) | Data::DateTimeIso(_) | Data::DurationIso(_) => Some(CellType::DateTime),
        Data::Float(value) if value.fract() != 0.0 => Some(CellType::Number),
        _ => None,
    }
}

/// A cell as text in one fixed wording, Czech for dates and flags, as the
/// reader does not know the quiz's language and quizzes are written in
/// Czech Excel (which turns a typed `17.11.1989` or `Pravda` into a date or
/// a flag); an import words flags in the quiz's language (`flags_in`).
/// It is not what Excel shows (that depends on the cell's format and the
/// computer's language): a number keeps a decimal point (`30`, `1.5`), so
/// points and times read as numbers; a date `17.11.1989`, a time
/// `10:30` (`10:30:15` with seconds), both `17.11.1989 10:30`, a duration
/// `25:30`, a flag `PRAVDA` / `NEPRAVDA`. An error, or a formula with no
/// value saved, is empty.
fn cell_text(cell: &Data) -> String {
    match cell {
        Data::Error(_) | Data::Empty => String::new(),
        Data::String(text) => text.replace("\r\n", "\n"),
        Data::Bool(true) => "PRAVDA".to_string(),
        Data::Bool(false) => "NEPRAVDA".to_string(),
        Data::DateTime(value) if value.is_duration() => duration_text((value.as_f64() * 86_400.0).round() as i64),
        Data::DateTime(value) => {
            let (year, month, day, hour, minute, second, _) = value.to_ymd_hms_milli();
            let time = (hour, minute, second);
            // A serial number below 1 is a time without a day.
            if value.as_f64() < 1.0 && value.as_f64() >= 0.0 {
                time_text(time)
            } else {
                date_time_text((year, month, day), time)
            }
        }
        Data::DateTimeIso(iso) => iso_date_time_text(iso).unwrap_or_else(|| iso.clone()),
        Data::DurationIso(iso) => iso_duration_seconds(iso).map(duration_text).unwrap_or_else(|| iso.clone()),
        other => other.to_string(),
    }
}

/// `17.11.1989`, with ` 10:30` after it unless the time is midnight.
fn date_time_text((year, month, day): (u16, u8, u8), time: (u8, u8, u8)) -> String {
    let date = format!("{day}.{month}.{year}");
    if time == (0, 0, 0) {
        date
    } else {
        format!("{date} {}", time_text(time))
    }
}

/// `10:30`, or `10:30:15` when there are seconds.
fn time_text((hour, minute, second): (u8, u8, u8)) -> String {
    if second == 0 {
        format!("{hour:02}:{minute:02}")
    } else {
        format!("{hour:02}:{minute:02}:{second:02}")
    }
}

/// Seconds as hours, minutes and any seconds (`25:30`, `-0:05`).
fn duration_text(seconds: i64) -> String {
    let sign = if seconds < 0 { "-" } else { "" };
    let seconds = seconds.unsigned_abs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if seconds == 0 {
        format!("{sign}{hours}:{minutes:02}")
    } else {
        format!("{sign}{hours}:{minutes:02}:{seconds:02}")
    }
}

/// An OpenDocument date (`1989-11-17`, `1989-11-17T10:30:00.5`) as `date_time_text` words it.
fn iso_date_time_text(iso: &str) -> Option<String> {
    let (date, time) = iso.split_once('T').unwrap_or((iso, "00:00:00"));
    let mut date = date.splitn(3, '-').map(str::parse::<u16>);
    let (year, month, day) = (date.next()?.ok()?, date.next()?.ok()?, date.next()?.ok()?);
    let mut time = time.trim_end_matches('Z').splitn(3, ':');
    let (hour, minute) = (time.next()?.parse::<u8>().ok()?, time.next()?.parse::<u8>().ok()?);
    let second = time.next().map_or(Some(0.0), |second| second.parse::<f64>().ok())?;
    let (month, day) = (u8::try_from(month).ok()?, u8::try_from(day).ok()?);
    // A last half second is not carried to the next minute.
    Some(date_time_text((year, month, day), (hour, minute, second.round().min(59.0) as u8)))
}

/// An OpenDocument duration (`PT10H30M00S`, `-PT1H`) in whole seconds.
fn iso_duration_seconds(iso: &str) -> Option<i64> {
    let (sign, rest) = iso.strip_prefix('-').map_or((1, iso), |rest| (-1, rest));
    let rest = rest.strip_prefix('P')?;
    let (days, time) = rest.split_once('T').unwrap_or((rest, ""));
    let mut seconds = 0.0;
    for (part, units) in [(days, &[('D', 86_400.0)][..]), (time, &[('H', 3600.0), ('M', 60.0), ('S', 1.0)][..])] {
        let mut part = part;
        for &(unit, factor) in units {
            if let Some((number, after)) = part.split_once(unit) {
                seconds += number.parse::<f64>().ok()? * factor;
                part = after;
            }
        }
        if !part.is_empty() {
            return None;
        }
    }
    Some(sign * (seconds.round() as i64))
}

/// A CSV file as a table. Excel writes it in the system's code page and
/// list separator unless told otherwise, so both are recognised: UTF-8
/// (with or without a byte order mark) or UTF-16 with one, else Windows-1250
/// (Central European); semicolons, commas or tabs, by the headings row,
/// and one column when the headings row has none of them (`ONE_COLUMN`).
/// Refused at the first record that does not fit in `room` or spans more
/// than `MAX_SHEET_COLUMNS` columns.
fn csv_table(bytes: &[u8], room: Room) -> Result<Table> {
    csv_cells(bytes, room, Cells::Table)
}

/// What a CSV file holds, which decides what in its first row separates
/// cells (`separators`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cells {
    /// A table under a headings row (`csv_table`).
    Table,
    /// Team names, one a line, maybe with more columns and no headings row
    /// (`team_names`), so the first row can be a team. A comma followed by
    /// a space is part of a name there (`Sokoli, Praha`, which Czech Excel
    /// leaves unquoted); Excel writes a separator with no space after it.
    Names,
}

/// `csv_table`, with the first row's separators read as `cells` says.
fn csv_cells(bytes: &[u8], room: Room, cells: Cells) -> Result<Table> {
    let decoded = decode_text(bytes);
    let (skipped, named, text) = leading_lines(&decoded);
    let delimiter = named.unwrap_or_else(|| if has_separator(text, cells) { separator(text, cells) } else { ONE_COLUMN });
    let mut reader = csv::ReaderBuilder::new().has_headers(false).flexible(true).delimiter(delimiter).from_reader(text.as_bytes());
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut text_bytes = 0;
    // Where the last record's bytes ended, and whether in a carriage return.
    let (mut read_to, mut in_crlf) = (0, false);
    let mut record = csv::StringRecord::new();
    while reader.read_record(&mut record).map_err(unreadable)? {
        // The csv reader skips blank lines; Excel shows each as an empty
        // row, so they are kept and an import note names the row Excel
        // shows. They are the line ends in front of the record's bytes. A
        // quoted cell over several lines is one row in Excel, so the lines
        // inside it are not rows.
        let end = usize::try_from(reader.position().byte()).map_or(text.len(), |end| end.min(text.len()));
        let blank = blank_lines(&text.as_bytes()[read_to.min(end)..end], in_crlf);
        (read_to, in_crlf) = (end, text.as_bytes()[..end].ends_with(b"\r"));
        let row: Vec<String> = record.iter().map(|cell| cell.replace("\r\n", "\n")).collect();
        text_bytes += row.iter().map(String::len).sum::<usize>();
        if rows.len().saturating_add(blank) >= room.rows || row.len() > MAX_SHEET_COLUMNS || text_bytes > room.text {
            return Err(QuizFileError::SpreadsheetTooLarge);
        }
        rows.extend((0..blank).map(|_| Vec::new()));
        rows.push(row);
    }
    Ok(Table { name: String::new(), first_row: skipped + 1, rows, ..Table::default() })
}

/// The blank lines at the start of `bytes`, the bytes the csv reader read
/// for one record: each line end before the record's first cell (`\r\n`,
/// `\n` or `\r`). `in_crlf`: the bytes before ended in a carriage return,
/// so a line feed first only ends that line.
fn blank_lines(bytes: &[u8], in_crlf: bool) -> usize {
    let bytes = if in_crlf { bytes.strip_prefix(b"\n").unwrap_or(bytes) } else { bytes };
    let ends = &bytes[..bytes.iter().take_while(|&&c| matches!(c, b'\r' | b'\n')).count()];
    // A line feed right after a carriage return ends the same line.
    ends.iter().enumerate().filter(|&(i, &c)| c == b'\r' || i == 0 || ends[i - 1] != b'\r').count()
}

/// The lines before a CSV file's headings that hold no cell: blank lines,
/// rows of bare separators (Excel saves `;;;` for empty rows above a
/// table), and Excel's `sep=;` line, whose separator it returns. Gives how
/// many rows Excel shows were skipped, that separator and the rest of `text`, so the
/// headings are read where an xlsx sheet's are, at the first filled row.
/// The `sep=` line is not counted: Excel hides it.
fn leading_lines(text: &str) -> (u32, Option<u8>, &str) {
    let (mut skipped, mut named, mut rest) = (0, None, text);
    while let Some((line, after)) = rest.split_once('\n').or((!rest.is_empty()).then_some((rest, ""))) {
        let line = line.trim_end_matches('\r');
        let sep = match line.strip_prefix("sep=").map(str::as_bytes) {
            Some(&[c @ (b';' | b',' | b'\t')]) if rest.len() == text.len() => Some(c),
            _ => None,
        };
        if sep.is_none() && !line.bytes().all(|c| matches!(c, b';' | b',' | b'\t' | b' ')) {
            break;
        }
        // Excel hides a `sep=` line, so the rows are numbered without it.
        named = named.or(sep);
        skipped += u32::from(sep.is_none());
        rest = after;
    }
    (skipped, named, rest)
}

/// The text in `bytes`, as text editors and spreadsheets save it: UTF-8,
/// or UTF-16 with its byte order mark; otherwise Windows-1250, in which
/// Czech Windows and Excel save a CSV.
pub fn decode_text(bytes: &[u8]) -> Cow<'_, str> {
    if let Some((encoding, bom)) = encoding_rs::Encoding::for_bom(bytes) {
        return encoding.decode_without_bom_handling(&bytes[bom..]).0;
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => Cow::Borrowed(text),
        Err(_) => encoding_rs::WINDOWS_1250.decode_without_bom_handling(bytes).0,
    }
}

/// The text in `bytes` when they are only the start of a file
/// (`decode_text`): a UTF-8 character cut at their end is dropped, so the
/// rest is not read as Windows-1250. A whole file is read with
/// `decode_text`, which keeps a Windows-1250 letter at its end.
pub fn decode_text_start(bytes: &[u8]) -> Cow<'_, str> {
    match std::str::from_utf8(bytes) {
        Err(e) if e.error_len().is_none() => decode_text(&bytes[..e.valid_up_to()]),
        _ => decode_text(bytes),
    }
}

/// The delimiter a CSV file whose headings row has no separator is read
/// with: a byte that UTF-8 text never holds, so each line is one cell.
/// Czech Excel separates cells with `;` and leaves a comma in a cell
/// unquoted, so a one-column file of `Sokoli, Praha` must not be cut there.
const ONE_COLUMN: u8 = 0xFF;

/// The separators (`;`, tab or `,`) in the headings row, the first line,
/// outside quotes. The line ends at a line feed or a carriage return, as
/// the csv reader ends a record at either (Excel's `CSV (Macintosh)` ends
/// lines with `\r` alone). In a file of team names (`Cells::Names`) a
/// comma followed by a space is not one.
fn separators(text: &str, cells: Cells) -> Vec<u8> {
    let bytes = text.as_bytes();
    let (mut found, mut quoted) = (Vec::new(), false);
    for (i, &c) in bytes.iter().enumerate() {
        match c {
            b'"' => quoted = !quoted,
            b'\n' | b'\r' if !quoted => break,
            b',' if !quoted && cells == Cells::Names && bytes.get(i + 1) == Some(&b' ') => {}
            b';' | b'\t' | b',' if !quoted => found.push(c),
            _ => {}
        }
    }
    found
}

/// Whether the headings row holds a separator (`separators`).
fn has_separator(text: &str, cells: Cells) -> bool {
    !separators(text, cells).is_empty()
}

/// The separator the headings row uses most (`separators`); a comma if none.
fn separator(text: &str, cells: Cells) -> u8 {
    let mut counts = [(b';', 0), (b'\t', 0), (b',', 0)];
    for c in separators(text, cells) {
        counts.iter_mut().filter(|(separator, _)| *separator == c).for_each(|(_, n)| *n += 1);
    }
    // The last of equal counts wins: a comma, as CSV means.
    counts.iter().max_by_key(|(_, n)| *n).map_or(b',', |&(separator, _)| separator)
}

/// Writes the quiz's slides to `dest` as a CSV file that Excel opens (UTF-8
/// with a byte order mark, cells separated by `separator`, headings in
/// `language`) and copies the
/// media its cells name (`exported_media`), read from the package folder
/// `root`, next to it under their own names; the quiz's other media are
/// neither copied nor reported. Media that several slides share are written once; a
/// file of the same name with other contents already there is kept, and the
/// copy gets a number added.
pub fn export_sheet(quiz: &Quiz, root: &Path, dest: &Path, separator: u8, language: QuizLanguage) -> Result<SheetExport> {
    let folder = dest.parent().unwrap_or(Path::new(""));
    let mut names = BTreeMap::new();
    let (mut missing, mut refused) = (Vec::new(), Vec::new());
    for reference in exported_media(quiz) {
        // A quiz file can name any path and hold any file; only its own
        // media are copied out, never a program next to the sheet.
        if !is_safe_reference(reference) || MediaKind::of(reference).is_none() {
            refused.push(reference.to_string());
            continue;
        }
        let source = root.join(reference);
        if !source.is_file() {
            missing.push(reference.to_string());
            continue;
        }
        let name = reference.rsplit('/').next().unwrap_or(reference);
        names.insert(reference, place_file(folder, name, MediaSource::File(&source))?);
    }
    write_csv(export_table(quiz, language, |reference| names.get(reference).cloned()), dest, separator)?;
    Ok(SheetExport { media: names.len(), missing, refused, unmarked: rows_without_correct(quiz) })
}

/// Writes a show's results to `dest` as a CSV file, the rows as the
/// Director lays them out (spec SF-11). A cell a spreadsheet program would
/// run as a formula, such as a player named `=1+1`, is written as text.
pub fn export_results(rows: Vec<Vec<String>>, dest: &Path, separator: u8) -> Result<()> {
    write_csv(rows.into_iter().map(|row| row.into_iter().map(defused).collect()).collect(), dest, separator)
}

/// Writes `rows` to `dest` as spreadsheet programs open a CSV file as it
/// is: UTF-8 with a byte order mark, `separator` between cells, and CRLF
/// line ends.
fn write_csv(rows: Vec<Vec<String>>, dest: &Path, separator: u8) -> Result<()> {
    let unwritable = |e: csv::Error| QuizFileError::Spreadsheet(e.to_string());
    let mut writer = csv::WriterBuilder::new().delimiter(separator).terminator(csv::Terminator::CRLF).from_writer(UTF8_BOM.to_vec());
    for row in rows {
        writer.write_record(&row).map_err(unwritable)?;
    }
    let bytes = writer.into_inner().map_err(|e| QuizFileError::Spreadsheet(e.to_string()))?;
    write_atomic(dest, &bytes)
}

#[cfg(test)]
mod tests {
    #[test]
    fn text_is_read_as_utf8_utf16_or_czech_windows() {
        let czech = "Příliš žluťoučký kůň";
        assert_eq!(super::decode_text(czech.as_bytes()), czech);
        let mut utf16 = vec![0xff, 0xfe];
        utf16.extend(czech.encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(super::decode_text(&utf16), czech);
        // Windows-1250: ř 0xF8, í 0xED, š 0x9A.
        assert_eq!(super::decode_text(&[0x50, 0xf8, 0xed, 0x6c, 0x69, 0x9a]), "Příliš");
        // A UTF-8 character cut at the end of the start of a file is dropped, not read as Windows-1250.
        let cut = "kůň".as_bytes();
        assert_eq!(super::decode_text_start(&cut[..cut.len() - 1]), "ků");
        assert_eq!(super::decode_text_start(cut), "kůň");
        // A whole Windows-1250 file keeps the letter at its end (ň 0xF2, which starts a UTF-8 character).
        assert_eq!(super::decode_text(&[0x50, 0x6c, 0x7a, 0x65, 0xf2]), "Plzeň");
        assert_eq!(super::team_names(b"Sparta\nSlavia Plze\xf2", false).unwrap(), ["Sparta", "Slavia Plze\u{148}"]);
    }

    use super::*;
    use quiz_core::{Background, ImportIssue, Place, SlideContent, SoundClip};

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("quiz-sheet-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A room of `rows` rows and all the text.
    fn room(rows: usize) -> Room {
        Room { rows, ..Room::FULL }
    }

    #[test]
    fn team_names_are_the_lines_of_a_text_file() {
        let names = team_names("\u{FEFF}Sokoli\r\n\r\n  Pivní rytíři \nKvízoví mágové, s.r.o.\rStůl 4\n".as_bytes(), false).unwrap();
        assert_eq!(names, ["Sokoli", "Pivní rytíři", "Kvízoví mágové, s.r.o.", "Stůl 4"]);
    }

    #[test]
    fn team_names_are_the_first_column_of_a_csv_file_whichever_separator_it_uses() {
        assert_eq!(team_names("Sokoli;Stůl 1\nRytíři;Stůl 2".as_bytes(), true).unwrap(), ["Sokoli", "Rytíři"]);
        assert_eq!(team_names("Sokoli,1\nRytíři,2\n".as_bytes(), true).unwrap(), ["Sokoli", "Rytíři"]);
        let quoted = team_names("\"Pivo, víno a my\";3\n\"Řekli \"\"ano\"\"\";4\n;5\n\"Dva\nřádky\";6".as_bytes(), true).unwrap();
        assert_eq!(quoted, ["Pivo, víno a my", "Řekli \"ano\"", "Dva\nřádky"]);
    }

    #[test]
    fn a_team_file_without_headings_keeps_a_first_name_with_a_comma() {
        // A team file has no headings row: its first line is the first team.
        let names = team_names("Sokoli, Praha\r\nSokoli, Brno\r\nOrli\r\n".as_bytes(), true).unwrap();
        assert_eq!(names, ["Sokoli, Praha", "Sokoli, Brno", "Orli"]);
        assert_eq!(quiz_core::team_names(names.iter().map(String::as_str)).unwrap().len(), 3, "three teams, none dropped");
        let mac = team_names("Kvízoví mágové, s.r.o.\rPivo, víno a my\r".as_bytes(), true).unwrap();
        assert_eq!(mac, ["Kvízoví mágové, s.r.o.", "Pivo, víno a my"]);
        // A separator with no space after it still splits, beside such a comma.
        assert_eq!(team_names("Sokoli, Praha;1\nOrli;2\n".as_bytes(), true).unwrap(), ["Sokoli, Praha", "Orli"]);
        assert_eq!(team_names("Sokoli,1\nOrli, Brno,2\n".as_bytes(), true).unwrap(), ["Sokoli", "Orli"]);
    }

    #[test]
    fn team_names_are_read_from_utf16_and_windows_1250_files() {
        // Excel's "Unicode text": UTF-16 little endian with a byte-order mark.
        let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain("Žluťáci\r\nSokoli".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        assert_eq!(team_names(&utf16, false).unwrap(), ["Žluťáci", "Sokoli"]);
        // "Žluťák" in Windows-1250.
        assert_eq!(team_names(&[0x8e, 0x6c, 0x75, 0x9d, 0xe1, 0x6b], true).unwrap(), ["Žluťák"]);
    }

    #[test]
    fn a_file_of_team_names_larger_than_the_window_allows_is_refused() {
        let limit = (quiz_core::MAX_TEAM_FILE_KB << 10) as usize;
        let mut names = "Sokoli\n".repeat(limit / 7);
        names.push_str(&"x".repeat(limit - names.len()));
        assert_eq!(team_names(names.as_bytes(), false).map(|teams| teams.len()).ok(), Some(limit / 7 + 1));
        names.push('x');
        assert!(matches!(team_names(names.as_bytes(), false), Err(QuizFileError::TeamFileTooLarge)));
    }

    #[test]
    fn dates_times_and_flags_are_read_as_a_czech_spreadsheet_shows_them() {
        use calamine::{ExcelDateTime, ExcelDateTimeType::*};
        let date = |value, kind| cell_text(&Data::DateTime(ExcelDateTime::new(value, kind, false)));
        // 17 November 1989, typed into Czech Excel as `17.11.1989`.
        assert_eq!(date(32829.0, DateTime), "17.11.1989");
        assert_eq!(date(46054.0, DateTime), "1.2.2026");
        assert_eq!(date(0.4375, DateTime), "10:30");
        assert_eq!(date(0.0, DateTime), "00:00");
        assert_eq!(date(0.43767361111, DateTime), "10:30:15");
        assert_eq!(date(32829.75, DateTime), "17.11.1989 18:00");
        assert_eq!(date(1.0625, TimeDelta), "25:30");
        assert_eq!(cell_text(&Data::DateTime(ExcelDateTime::new(31367.0, DateTime, true))), "17.11.1989");

        assert_eq!(cell_text(&Data::DateTimeIso("1989-11-17".into())), "17.11.1989");
        assert_eq!(cell_text(&Data::DateTimeIso("1989-11-17T10:30:00".into())), "17.11.1989 10:30");
        assert_eq!(cell_text(&Data::DurationIso("PT10H30M00S".into())), "10:30");
        assert_eq!(cell_text(&Data::DurationIso("PT25H30M15S".into())), "25:30:15");
        assert_eq!(cell_text(&Data::DurationIso("odd".into())), "odd");

        assert_eq!((cell_text(&Data::Bool(true)), cell_text(&Data::Bool(false))), ("PRAVDA".into(), "NEPRAVDA".into()));
        assert_eq!((cell_text(&Data::Int(30)), cell_text(&Data::Float(1.5))), ("30".into(), "1.5".into()));
        assert_eq!(cell_text(&Data::String("a\r\nb".into())), "a\nb");
        assert_eq!(cell_text(&Data::Empty), "");
    }

    #[test]
    fn csv_files_are_read_in_the_encodings_and_separators_excel_writes() {
        let semicolons = b"Q;A1;A2\r\n\"P\xf8\xedli\x9a; \"\"\x9elu\x9dou\xe8k\xfd\"\"\";[ano];ne\r\n";
        let table = csv_table(semicolons, Room::FULL).unwrap();
        assert_eq!(table.rows, [vec!["Q", "A1", "A2"], vec!["Příliš; \"žluťoučký\"", "[ano]", "ne"]]);

        let utf8 = "\u{feff}Q,NOTES\r\n\"Two\r\nlines\",ok\r\n".as_bytes();
        assert_eq!(csv_table(utf8, Room::FULL).unwrap().rows[1], ["Two\nlines", "ok"]);

        let utf16: Vec<u8> = [0xff, 0xfe].into_iter().chain("Q\tA1\nŽ\tx\n".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        assert_eq!(csv_table(&utf16, Room::FULL).unwrap().rows[1], ["Ž", "x"]);
        assert_eq!((separator("Q", Cells::Table), separator("\"a;b\",c", Cells::Table)), (b',', b','));
    }

    #[test]
    fn a_one_column_csv_keeps_the_commas_czech_excel_leaves_unquoted() {
        let names = team_names("Tým\r\nSokoli, Praha\r\nSokoli, Brno\r\n".as_bytes(), true).unwrap();
        assert_eq!(names, ["Tým", "Sokoli, Praha", "Sokoli, Brno"]);
        let teams = quiz_core::team_names(names.iter().skip(1).map(String::as_str)).unwrap();
        assert_eq!(teams.len(), 2, "two teams, none dropped");
        // Excel's `CSV (Macintosh)` ends each line with a carriage return alone.
        let mac = team_names("Tým\rSokoli, Praha\rSokoli, Brno\r".as_bytes(), true).unwrap();
        assert_eq!(mac, ["Tým", "Sokoli, Praha", "Sokoli, Brno"]);
        let mac_question = csv_table("Otázka\rKolik je 1,5 + 2,5?\r".as_bytes(), Room::FULL).unwrap();
        assert_eq!(mac_question.rows, [vec!["Otázka"], vec!["Kolik je 1,5 + 2,5?"]]);
        assert_eq!(csv_table(b"Q;A\r1;2,5\r", Room::FULL).unwrap().rows[1], ["1", "2,5"], "a Macintosh CSV with separators");

        let question = csv_table("Otázka\r\nKolik je 1,5 + 2,5?\r\n".as_bytes(), Room::FULL).unwrap();
        assert_eq!(question.rows, [vec!["Otázka"], vec!["Kolik je 1,5 + 2,5?"]]);
        let imported = import_tables(&[question], &[], 1).unwrap();
        let SlideContent::Question(question) = &imported.slides[0].1.content else { panic!("a question") };
        assert_eq!(question.text, "Kolik je 1,5 + 2,5?");
        assert!(imported.notes.into_vec().is_empty(), "no unknown column");

        let quoted = csv_table("Otázka\r\n\"Dva řádky,\r\nse středníkem; a čárkou\"\r\nDalší, otázka\r\n".as_bytes(), Room::FULL).unwrap();
        assert_eq!(quoted.rows, [vec!["Otázka"], vec!["Dva řádky,\nse středníkem; a čárkou"], vec!["Další, otázka"]]);

        let named = csv_table(b"sep=,\r\nQuestion\r\na,b\r\n", Room::FULL).unwrap();
        assert_eq!(named.rows[1], ["a", "b"], "a sep= line still wins");
        assert!(matches!(csv_table(b"Q\r\na\r\nb\r\n", room(2)), Err(QuizFileError::SpreadsheetTooLarge)), "the row limit holds");
    }

    #[test]
    fn import_notes_name_the_row_excel_shows_in_a_csv_with_blank_lines() {
        let blank_lines = csv_table(b"Question;Answer 1;Answer 2;Points\r\nQ1?;[a];b;10\r\n\r\n\r\nQ2?;[a];b;lots\r\n", Room::FULL).unwrap();
        let imported = import_tables(&[blank_lines], &[], 1).unwrap();
        assert_eq!(imported.slides.iter().map(|(place, _)| place.row).collect::<Vec<_>>(), [2, 5]);
        let notes = imported.notes.into_vec();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].places, [Place { sheet: String::new(), row: 5 }], "{notes:?}");

        // A quoted cell over two lines is one row in Excel, as in the notes.
        let spanning = csv_table(b"\r\nQuestion;Points\r\n\"Two\r\nlines?\";[a];1\r\n\r\nQ2?;[a];lots\r\n", Room::FULL).unwrap();
        assert_eq!((spanning.first_row, spanning.rows.len()), (2, 4));
        assert_eq!(csv_table(b"Q\n\n\nb\n", Room::FULL).unwrap().rows, [vec!["Q"], vec![], vec![], vec!["b"]]);
        assert_eq!(csv_table(b"Q\r\rb\r", Room::FULL).unwrap().rows, [vec!["Q"], vec![], vec!["b"]]);
        assert_eq!(csv_table(b"Q;A\r\n1;2\r\n\r\n", Room::FULL).unwrap().rows.len(), 2, "no row after the last");
        assert!(matches!(csv_table(b"Q\r\n\r\n\r\nb\r\n", room(3)), Err(QuizFileError::SpreadsheetTooLarge)), "blank rows count");
    }

    #[test]
    fn a_csv_file_reads_its_headings_at_the_first_filled_row_as_a_workbook_does() {
        let blank_rows = csv_table(b",,,\r\n\r\n;;\r\nQuestion;Answer 1\r\nOne?;[a]\r\n", Room::FULL).unwrap();
        assert_eq!((blank_rows.first_row, blank_rows.rows.len()), (4, 2));
        assert_eq!(blank_rows.rows[0], ["Question", "Answer 1"]);

        let excel_line = csv_table(b"sep=;\r\nQuestion;Notes\r\n\"a,b\";c\r\n", Room::FULL).unwrap();
        assert_eq!((excel_line.first_row, &excel_line.rows[1]), (1, &vec!["a,b".to_string(), "c".to_string()]));

        let imported = import_tables(&[blank_rows], &[], 1).unwrap();
        assert_eq!(imported.slides.len(), 1);
        assert!(imported.notes.into_vec().is_empty());
        assert_eq!(csv_table(b"\r\n;;\r\n", Room::FULL).unwrap().rows, Vec::<Vec<String>>::new());
    }

    #[test]
    fn a_spreadsheet_too_large_or_with_too_many_rows_is_refused() {
        let dir = temp_dir("limits");
        fs::create_dir_all(&dir).unwrap();
        let csv = dir.join("quiz.csv");
        fs::write(&csv, "Q\nOne?\nTwo?\n").unwrap();
        assert_eq!(read_tables_within(&csv, 100, room(3)).unwrap()[0].rows.len(), 3);
        assert!(matches!(read_tables_within(&csv, 100, room(2)), Err(QuizFileError::SpreadsheetTooLarge)));
        assert!(matches!(read_tables_within(&csv, 10, room(3)), Err(QuizFileError::SpreadsheetTooLarge)));

        // A workbook is measured by what it unpacks to, not by the file.
        let xlsx = dir.join("quiz.xlsx");
        let cells = format!(r#"<row r="1"><c r="A1" t="inlineStr"><is><t>Q</t></is></c></row><row r="2"><c r="A2" t="inlineStr"><is><t>{}</t></is></c></row>"#, "x".repeat(20_000));
        workbook(&xlsx, &[("Sheet1", false, &cells)]);
        let size = fs::metadata(&xlsx).unwrap().len();
        assert!(size < 10_000, "{size}");
        assert!(read_tables_within(&xlsx, 10_000, room(10)).is_err_and(|e| matches!(e, QuizFileError::SpreadsheetTooLarge)));
        assert_eq!(read_tables_within(&xlsx, 100_000, room(10)).unwrap()[0].rows.len(), 2);

        // Too many columns.
        fs::write(&csv, format!("Q{}\n", ";x".repeat(MAX_SHEET_COLUMNS))).unwrap();
        assert!(matches!(read_tables(&csv), Err(QuizFileError::SpreadsheetTooLarge)));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_far_off_cell_is_refused_before_the_cells_in_between_take_memory() {
        let dir = temp_dir("far");
        let text = |cell: &str, row: u32| format!(r#"<row r="{row}"><c r="{cell}" t="inlineStr"><is><t>x</t></is></c></row>"#);
        let path = dir.join("quiz.xlsx");
        // Spread over every row and column Excel has, these two cells would be 17 billion.
        workbook(&path, &[("Sheet1", false, &(text("A1", 1) + &text("XFD1048576", 1_048_576)))]);
        assert!(matches!(read_tables(&path), Err(QuizFileError::SpreadsheetTooLarge)));
        workbook(&path, &[("Sheet1", false, &(text("A1", 1) + &text("A10001", 10_001)))]);
        assert!(matches!(read_tables(&path), Err(QuizFileError::SpreadsheetTooLarge)));
        // The rows are counted over all sheets as they are read.
        let rows = |n: u32| (1..=n).map(|row| text(&format!("A{row}"), row)).collect::<String>();
        workbook(&path, &[("One", false, &rows(6)), ("Two", false, &rows(6))]);
        assert!(matches!(read_tables_within(&path, MAX_SHEET_BYTES, room(10)), Err(QuizFileError::SpreadsheetTooLarge)));
        assert_eq!(read_tables_within(&path, MAX_SHEET_BYTES, room(12)).unwrap().len(), 2);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_text_read_is_counted_over_all_sheets_with_their_names() {
        let dir = temp_dir("text");
        let text = |n: usize| Room { text: n, ..Room::FULL };
        let csv = dir.join("quiz.csv");
        fs::write(&csv, "Q\nOne?\n").unwrap();
        assert_eq!(read_tables_within(&csv, MAX_SHEET_BYTES, text(5)).unwrap()[0].rows.len(), 2);
        assert!(matches!(read_tables_within(&csv, MAX_SHEET_BYTES, text(4)), Err(QuizFileError::SpreadsheetTooLarge)));

        // Cells that all name one shared string count it each time.
        let path = dir.join("quiz.xlsx");
        let shared = |cell: &str| format!(r#"<c r="{cell}" t="s"><v>0</v></c>"#);
        let strings = r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><si><t>Paris</t></si></sst>"#;
        let sheet = format!(r#"<row r="1">{}{}</row>"#, shared("A1"), shared("B1"));
        workbook_with_strings(&path, &[("One", false, &sheet), ("Two", false, &sheet)], strings);
        // Each sheet: its name (3) and two cells (5 each).
        assert_eq!(read_tables_within(&path, MAX_SHEET_BYTES, text(26)).unwrap().len(), 2);
        assert!(matches!(read_tables_within(&path, MAX_SHEET_BYTES, text(25)), Err(QuizFileError::SpreadsheetTooLarge)));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_sheet_without_cells_is_left_out_and_takes_nothing() {
        let dir = temp_dir("empty");
        let path = dir.join("quiz.xlsx");
        let cell = r#"<row r="1"><c r="A1" t="inlineStr"><is><t>Q</t></is></c></row>"#;
        workbook(&path, &[("Q", false, cell), ("A rather long name", false, ""), ("R", false, cell)]);
        let tables = read_tables_within(&path, MAX_SHEET_BYTES, Room { rows: 2, text: 4, ..Room::FULL }).unwrap();
        assert_eq!(tables.iter().map(|table| table.name.as_str()).collect::<Vec<_>>(), ["Q", "R"]);
        fs::write(dir.join("empty.csv"), "").unwrap();
        assert_eq!(read_tables(&dir.join("empty.csv")).unwrap(), []);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_report_of_the_most_a_room_holds_is_within_its_bound() {
        // The worst case: a table for each row, every row as wide as allowed,
        // all text control characters, which JSON writes six bytes long.
        let room = Room { rows: 3, text: 30, typed: 3 };
        let tables: Vec<Table> = (0..room.rows)
            .map(|i| Table {
                name: if i == 0 { "\u{1}".repeat(room.text) } else { String::new() },
                first_row: u32::MAX,
                rows: vec![vec![String::new(); MAX_SHEET_COLUMNS]],
                typed: vec![TypedCell { row: u32::MAX, column: u32::MAX, kind: CellType::DateTime }],
            })
            .collect();
        assert_eq!(tables.iter().map(text_bytes).sum::<usize>(), room.text);
        let report = serde_json::to_string(&SheetRead::Tables(tables)).unwrap();
        assert!(report.len() <= report_bound(room), "{} > {}", report.len(), report_bound(room));
        assert!(report.len() + 10 > report_bound(room), "the bound stays close: {} < {}", report.len(), report_bound(room));
    }

    #[test]
    fn the_reader_process_reports_tables_or_why_there_are_none() {
        let dir = temp_dir("report");
        let csv = dir.join("quiz.csv");
        fs::write(&csv, "Q\nOne?\n").unwrap();
        let read = SheetRead::of(&csv);
        let sent: SheetRead = serde_json::from_str(&serde_json::to_string(&read).unwrap()).unwrap();
        assert_eq!(sent.into_result().unwrap()[0].rows, [vec!["Q"], vec!["One?"]]);
        fs::write(dir.join("notes.xlsx"), b"not a zip").unwrap();
        let SheetRead::Unreadable(reason) = SheetRead::of(&dir.join("notes.xlsx")) else { panic!("read") };
        assert!(!reason.starts_with("the spreadsheet cannot be read"), "{reason}");
        assert!(matches!(SheetRead::TooLarge.into_result(), Err(QuizFileError::SpreadsheetTooLarge)));
        let gone = dir.join("gone.csv");
        let missing = fs::metadata(&gone).unwrap_err().to_string();
        assert_eq!(SheetRead::of(&gone), SheetRead::Unreadable(missing), "the system's own message");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_import_copies_the_media_its_cells_name_into_the_quiz() {
        let dir = temp_dir("import");
        let (sheets, root) = (dir.join("sheets"), dir.join("draft"));
        fs::create_dir_all(sheets.join("pictures")).unwrap();
        fs::create_dir_all(&root).unwrap();
        fs::write(sheets.join("pictures").join("flag.png"), b"png").unwrap();
        fs::write(sheets.join("anthem.mp3"), b"mp3").unwrap();
        let csv = "Otázka;Obrázek;Zvuk;Pozadí\n\
                   Flag?;pictures\\flag.png;anthem.mp3;\n\
                   Again?;pictures/flag.png;C:\\Users\\Ann\\anthem.mp3;stage.jpg\n";
        fs::write(sheets.join("quiz.csv"), csv).unwrap();

        let imported = import_sheet(&sheets.join("quiz.csv"), &read_tables(&sheets.join("quiz.csv")).unwrap(), &[], &root, 1, QuizLanguage::Cs).unwrap();
        assert_eq!(imported.slides.len(), 2);
        for slide in &imported.slides {
            assert_eq!(slide.picture.as_deref(), Some("media/flag.png"));
            assert_eq!(slide.sound, Some(SoundClip::new("media/anthem.mp3")), "found by its name next to the sheet");
        }
        assert_eq!(imported.slides[1].background, None);
        assert_eq!(fs::read(root.join("media/flag.png")).unwrap(), b"png");
        assert_eq!(fs::read_dir(root.join("media")).unwrap().count(), 2, "each file is copied once");
        assert_eq!(
            imported.notes,
            [ImportNote { issue: ImportIssue::FileNotFound { file: "stage.jpg".into() }, places: vec![Place { sheet: String::new(), row: 3 }] }]
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_import_notes_files_from_outside_the_sheets_folder_and_never_reads_a_network_path() {
        let dir = temp_dir("outside");
        let (sheets, root) = (dir.join("sheets"), dir.join("draft"));
        fs::create_dir_all(&sheets).unwrap();
        fs::create_dir_all(&root).unwrap();
        fs::write(dir.join("private.png"), b"private").unwrap();
        fs::write(sheets.join("near.png"), b"near").unwrap();
        let full = dir.join("private.png").display().to_string();
        // On Linux this names the same file, so the file not being taken shows it was not read.
        let share = format!("//{}", full.trim_start_matches('/'));
        let csv = format!("Question;Picture\nUp?;../private.png\nFull?;{full}\nShare?;{share}\nNear?;\\\\server\\share\\near.png\nNt?;\\??\\UNC\\server\\near.png\n");
        fs::write(sheets.join("quiz.csv"), csv).unwrap();

        let imported = import_sheet(&sheets.join("quiz.csv"), &read_tables(&sheets.join("quiz.csv")).unwrap(), &[], &root, 1, QuizLanguage::Cs).unwrap();
        let pictures: Vec<Option<&str>> = imported.slides.iter().map(|slide| slide.picture.as_deref()).collect();
        assert_eq!(pictures, [Some("media/private.png"), Some("media/private.png"), None, Some("media/near.png"), Some("media/near.png")]);
        let note = |issue, row| ImportNote { issue, places: vec![Place { sheet: String::new(), row }] };
        assert_eq!(
            imported.notes,
            [
                note(ImportIssue::FileOutsideSheetFolder { file: "../private.png".into() }, 2),
                note(ImportIssue::FileOutsideSheetFolder { file: full }, 3),
                note(ImportIssue::NetworkPath { file: share }, 4),
            ]
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_export_writes_a_csv_file_with_the_media_beside_it_and_imports_again() {
        let dir = temp_dir("export");
        let (root, out) = (dir.join("draft"), dir.join("out"));
        fs::create_dir_all(root.join("media/round 2")).unwrap();
        fs::create_dir_all(&out).unwrap();
        fs::write(root.join("media/flag.png"), b"one").unwrap();
        fs::write(root.join("media/round 2/flag.png"), b"two").unwrap();
        fs::write(root.join("media/waves.mp4"), b"mp4").unwrap();
        // A file of the user's with the same name stays.
        fs::write(out.join("waves.mp4"), b"mine").unwrap();

        let mut first = Slide::new("a", SlideContent::Billboard { title: "Round 1".into(), text: String::new() });
        first.picture = Some("media/flag.png".into());
        first.background = Some(Background::new("media/waves.mp4"));
        let mut second = Slide::new("b", SlideContent::Billboard { title: "Round 2".into(), text: String::new() });
        second.picture = Some("media/round 2/flag.png".into());
        second.background = Some(Background::new("media/waves.mp4"));
        second.sound = Some(SoundClip::new("media/gone.mp3"));
        let quiz = Quiz::new("Quiz", vec![first, second]);

        let report = export_sheet(&quiz, &root, &out.join("quiz.csv"), b';', QuizLanguage::Cs).unwrap();
        assert_eq!(report, SheetExport { media: 3, missing: vec!["media/gone.mp3".into()], refused: Vec::new(), unmarked: Vec::new() });
        let bytes = fs::read(out.join("quiz.csv")).unwrap();
        assert!(bytes.starts_with(UTF8_BOM));
        let text = String::from_utf8(bytes[UTF8_BOM.len()..].to_vec()).unwrap();
        assert!(text.starts_with("Typ;Otázka;Odpověď 1;"), "{text}");
        assert!(text.contains("\r\nSekce;Round 2;;;;;;;;;;flag-2.png;waves-2.mp4\r\n"), "{text}");
        assert_eq!(fs::read(out.join("flag-2.png")).unwrap(), b"two");
        assert_eq!(fs::read(out.join("waves.mp4")).unwrap(), b"mine");

        let draft = dir.join("draft-2");
        let back = import_sheet(&out.join("quiz.csv"), &read_tables(&out.join("quiz.csv")).unwrap(), &[], &draft, 1, QuizLanguage::Cs).unwrap();
        assert!(back.notes.is_empty(), "{:?}", back.notes);
        assert_eq!(back.slides[1].picture.as_deref(), Some("media/flag-2.png"));
        assert_eq!(back.slides[0].background, Some(Background::new("media/waves-2.mp4")));
        assert_eq!(fs::read(draft.join("media/waves-2.mp4")).unwrap(), b"mp4");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_export_copies_only_the_media_its_sheet_names() {
        let dir = temp_dir("export-named");
        let (root, out) = (dir.join("draft"), dir.join("out"));
        fs::create_dir_all(root.join("media")).unwrap();
        fs::create_dir_all(&out).unwrap();
        for name in ["flag.png", "logo.png", "intro.mp4", "lobby.mp3", "films.png", "placed.png"] {
            fs::write(root.join("media").join(name), name).unwrap();
        }
        let quiz = Quiz::from_json(&serde_json::json!({
            "schemaVersion": quiz_core::SCHEMA_VERSION, "title": "Quiz",
            "slides": [{ "id": "a", "type": "billboard", "title": "Round 1", "picture": "media/flag.png", "category": "c",
                         "layout": [{ "x": 0, "y": 0, "w": 100, "h": 100, "kind": "picture", "file": "media/placed.png" }] }],
            "categories": [{ "id": "c", "name": "Films", "background": { "file": "media/films.png" } }],
            "sounds": { "slots": { "lobbyMusic": { "file": "media/lobby.mp3" } } },
            "welcome": { "on": true, "logo": "media/logo.png", "intro": "media/intro.mp4" }
        }).to_string()).unwrap();
        assert_eq!(quiz.media_files().len(), 6, "the quiz uses each file");

        let report = export_sheet(&quiz, &root, &out.join("quiz.csv"), b';', QuizLanguage::Cs).unwrap();
        assert_eq!(report, SheetExport { media: 1, missing: Vec::new(), refused: Vec::new(), unmarked: Vec::new() });
        let mut written: Vec<_> = fs::read_dir(&out).unwrap().map(|e| e.unwrap().file_name()).collect();
        written.sort();
        assert_eq!(written, ["flag.png", "quiz.csv"]);

        // A file the sheet would not name is not reported missing either.
        fs::remove_dir_all(&out).unwrap();
        fs::create_dir_all(&out).unwrap();
        fs::remove_file(root.join("media/intro.mp4")).unwrap();
        let report = export_sheet(&quiz, &root, &out.join("quiz.csv"), b';', QuizLanguage::Cs).unwrap();
        assert_eq!(report, SheetExport { media: 1, missing: Vec::new(), refused: Vec::new(), unmarked: Vec::new() });
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_export_copies_no_file_from_outside_the_quiz() {
        let dir = temp_dir("export-outside");
        let (root, out) = (dir.join("draft"), dir.join("out"));
        fs::create_dir_all(root.join("media")).unwrap();
        fs::create_dir_all(&out).unwrap();
        fs::write(dir.join("id_ed25519"), b"secret").unwrap();
        let outside = [
            "media/../../id_ed25519".to_string(),
            "../id_ed25519".to_string(),
            dir.join("id_ed25519").to_string_lossy().into_owned(),
        ];
        let slides = outside.iter().enumerate().map(|(i, file)| {
            let mut slide = Slide::new(format!("s{i}"), SlideContent::Billboard { title: "Round".into(), text: String::new() });
            slide.picture = Some(file.clone());
            slide
        });
        let quiz = Quiz::new("Quiz", slides.collect());

        let report = export_sheet(&quiz, &root, &out.join("quiz.csv"), b';', QuizLanguage::Cs).unwrap();
        let mut refused = outside.to_vec();
        refused.sort();
        assert_eq!(report, SheetExport { media: 0, missing: Vec::new(), refused, unmarked: Vec::new() });
        let written: Vec<_> = fs::read_dir(&out).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(written, ["quiz.csv"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_export_copies_only_pictures_sounds_and_videos() {
        let dir = temp_dir("export-type");
        let (root, out) = (dir.join("draft"), dir.join("out"));
        fs::create_dir_all(root.join("media")).unwrap();
        fs::create_dir_all(&out).unwrap();
        let slides = ["media/film.exe", "media/flag.png", "media/photo.png.lnk"].iter().enumerate().map(|(i, file)| {
            fs::write(root.join(file), b"content").unwrap();
            let mut slide = Slide::new(format!("s{i}"), SlideContent::Billboard { title: "Round".into(), text: String::new() });
            slide.picture = Some(file.to_string());
            slide
        });
        let quiz = Quiz::new("Quiz", slides.collect());

        let report = export_sheet(&quiz, &root, &out.join("quiz.csv"), b';', QuizLanguage::Cs).unwrap();
        assert_eq!(report.refused, ["media/film.exe", "media/photo.png.lnk"]);
        let mut written: Vec<_> = fs::read_dir(&out).unwrap().map(|e| e.unwrap().file_name()).collect();
        written.sort();
        assert_eq!(written, ["flag.png", "quiz.csv"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A sheet of a test workbook: its name, whether it is hidden, its rows as XML.
    type SheetXml<'a> = (&'a str, bool, &'a str);

    /// A minimal Excel workbook with these sheets.
    fn workbook(path: &Path, sheets: &[SheetXml]) {
        workbook_with_strings(path, sheets, "");
    }

    /// A minimal Excel workbook with these sheets and, unless empty, this
    /// shared strings part.
    fn workbook_with_strings(path: &Path, sheets: &[SheetXml], strings: &str) {
        const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
        const RELS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
        const DOC: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
        let mut add = |name: &str, xml: String| {
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut zip, xml.as_bytes()).unwrap();
        };
        let numbered = |f: &dyn Fn(usize, &SheetXml) -> String| sheets.iter().enumerate().map(|(i, sheet)| f(i + 1, sheet)).collect::<String>();
        let overrides = numbered(&|n, _| {
            format!(r#"<Override PartName="/xl/worksheets/sheet{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#)
        });
        add(
            "[Content_Types].xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>{overrides}</Types>"#
            ),
        );
        add("_rels/.rels", format!(r#"<Relationships xmlns="{RELS}"><Relationship Id="rId1" Type="{DOC}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#));
        let entries = numbered(&|n, (name, hidden, _)| {
            let state = if *hidden { r#" state="hidden""# } else { "" };
            format!(r#"<sheet name="{name}" sheetId="{n}"{state} r:id="rId{n}"/>"#)
        });
        add("xl/workbook.xml", format!(r#"<workbook xmlns="{MAIN}" xmlns:r="{DOC}"><sheets>{entries}</sheets></workbook>"#));
        let links = numbered(&|n, _| format!(r#"<Relationship Id="rId{n}" Type="{DOC}/worksheet" Target="worksheets/sheet{n}.xml"/>"#));
        add("xl/_rels/workbook.xml.rels", format!(r#"<Relationships xmlns="{RELS}">{links}</Relationships>"#));
        for (n, (_, _, rows)) in sheets.iter().enumerate() {
            add(&format!("xl/worksheets/sheet{}.xml", n + 1), format!(r#"<worksheet xmlns="{MAIN}"><sheetData>{rows}</sheetData></worksheet>"#));
        }
        if !strings.is_empty() {
            add("xl/sharedStrings.xml", strings.to_string());
        }
        zip.finish().unwrap();
    }

    #[test]
    fn a_workbook_gives_a_table_per_visible_sheet() {
        let dir = temp_dir("workbook");
        let text = |cell: &str, value: &str| format!(r#"<c r="{cell}" t="inlineStr"><is><t>{value}</t></is></c>"#);
        let round = format!(
            r#"<row r="2">{}{}</row><row r="3">{}<c r="C3"><v>30</v></c><c r="D3"><v>1.5</v></c></row>"#,
            text("B2", "Q"),
            text("C2", "ANSWER-TIME"),
            text("B3", "Capital?")
        );
        let path = dir.join("quiz.xlsx");
        workbook(&path, &[("Round 1", false, &round), ("Answers", true, &format!(r#"<row r="1">{}</row>"#, text("A1", "Q")))]);
        let tables = read_tables(&path).unwrap();
        assert_eq!(tables.len(), 1, "the hidden sheet is left out");
        assert_eq!((tables[0].name.as_str(), tables[0].first_row), ("Round 1", 2));
        assert_eq!(tables[0].rows, [vec!["", "Q", "ANSWER-TIME", ""], vec!["", "Capital?", "30", "1.5"]]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn typed_answers_are_noted_and_flags_follow_the_quiz_language() {
        let dir = temp_dir("typed");
        let text = |cell: &str, value: &str| format!(r#"<c r="{cell}" t="inlineStr"><is><t>{value}</t></is></c>"#);
        let headings = ["Question", "Answer 1", "Answer 2", "Answer 3", "Points"];
        let heading_cells: String = headings.iter().zip('A'..).map(|(heading, column)| text(&format!("{column}1"), heading)).collect();
        let sheet = format!(
            r#"<row r="1">{heading_cells}</row><row r="2">{}<c r="B2" t="b"><v>1</v></c><c r="C2" t="b"><v>0</v></c><c r="D2"><v>0.71</v></c><c r="E2"><v>20</v></c></row>"#,
            text("A2", "True?")
        );
        let path = dir.join("quiz.xlsx");
        workbook(&path, &[("Round", false, &sheet)]);
        let tables = read_tables(&path).unwrap();
        let place = Place { sheet: "Round".into(), row: 2 };
        let note = |column: &str, value: &str| ImportNote { issue: ImportIssue::TypedValue { column: column.into(), value: value.into() }, places: vec![place.clone()] };

        let imported = import_sheet(&path, &tables, &[], &dir, 1, QuizLanguage::En).unwrap();
        let SlideContent::Question(question) = &imported.slides[0].content else { panic!("a question") };
        assert_eq!(question.answers, ["TRUE", "FALSE", "0.71"]);
        assert_eq!(imported.notes, [note("Answer 1", "TRUE"), note("Answer 2", "FALSE"), note("Answer 3", "0.71")], "not the whole number of points");

        let imported = import_sheet(&path, &tables, &[], &dir, 1, QuizLanguage::Cs).unwrap();
        let SlideContent::Question(question) = &imported.slides[0].content else { panic!("a question") };
        assert_eq!(question.answers, ["PRAVDA", "NEPRAVDA", "0.71"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_formula_error_in_an_opendocument_sheet_is_empty() {
        use std::io::Write;
        let dir = temp_dir("ods-errors");
        let path = dir.join("quiz.ods");
        let text = |value: &str| format!(r#"<table:table-cell office:value-type="string"><text:p>{value}</text:p></table:table-cell>"#);
        // As LibreOffice saves `=1/0`.
        let error = |value: &str| {
            format!(r#"<table:table-cell table:formula="of:=1/0" office:value-type="string" office:string-value="" calcext:value-type="error"><text:p>{value}</text:p></table:table-cell>"#)
        };
        let row = |cells: &[String]| format!("<table:table-row>{}</table:table-row>", cells.concat());
        let formula = |value: &str| format!(r#"<table:table-cell table:formula="of:=[.A9]" office:value-type="string" calcext:value-type="string"><text:p>{value}</text:p></table:table-cell>"#);
        let rows = [
            row(&["Q", "A", "B", "C", "D", "E", "F"].map(text)),
            row(&[text("Error?"), text("#N/A"), error("#DIV/0!"), error("#N/A"), error("Err:502"), formula("#1 hit"), formula("#FF0000")]),
        ];
        let content = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:calcext="urn:org:documentfoundation:names:experimental:calc:xmlns:calcext:1.0"><office:body><office:spreadsheet><table:table table:name="Round">{}</table:table></office:spreadsheet></office:body></office:document-content>"#,
            rows.concat()
        );
        let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        let manifest = r#"<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0"/>"#;
        for (name, bytes) in [("mimetype", "application/vnd.oasis.opendocument.spreadsheet"), ("META-INF/manifest.xml", manifest), ("content.xml", &content)] {
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        // The text a quiz writer typed stays, a formula's error does not.
        assert_eq!(read_tables(&path).unwrap()[0].rows[1], ["Error?", "#N/A", "", "", "", "#1 hit", "#FF0000"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_last_half_second_of_an_opendocument_time_stays_in_its_minute() {
        assert_eq!(iso_date_time_text("2024-02-29T23:59:59.999").as_deref(), Some("29.2.2024 23:59:59"));
    }

    #[test]
    fn a_file_that_is_no_spreadsheet_is_refused() {
        let dir = temp_dir("refused");
        fs::write(dir.join("notes.xlsx"), b"not a zip").unwrap();
        assert!(matches!(read_tables(&dir.join("notes.xlsx")), Err(QuizFileError::Spreadsheet(_))));
        fs::write(dir.join("songs.csv"), "Title,Artist\nSong,Band\n").unwrap();
        let songs = dir.join("songs.csv");
        assert!(matches!(import_sheet(&songs, &read_tables(&songs).unwrap(), &[], &dir, 1, QuizLanguage::Cs), Err(QuizFileError::Sheet(_))));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn results_export_as_a_csv_file_with_formulas_written_as_text() {
        let dir = temp_dir("results");
        let dest = dir.join("results.csv");
        let rows = vec![vec!["Place".to_string(), "Name".into(), "Score".into()], vec!["1".into(), "=1+1".into(), "-15".into()]];
        export_results(rows, &dest, b';').unwrap();
        let bytes = fs::read(&dest).unwrap();
        assert!(bytes.starts_with(UTF8_BOM));
        assert_eq!(&bytes[UTF8_BOM.len()..], b"Place;Name;Score\r\n1;'=1+1;-15\r\n", "a negative score stays a number");
        fs::remove_dir_all(&dir).unwrap();
    }
}
