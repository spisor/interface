//! What a caller hands in, read into what the library works with.

use std::ffi::{CStr, c_char};

use ratatui::style::Color;

use super::guard::Why;
use super::sized;
use super::table;
use crate::canvas::{Canvas, Put};
use crate::keys::{ALL_KEYS, ESCAPE, SEARCH, TAB, is_a_key};
use crate::refused::Refused;
use crate::sheet::{
    Align, Area, Bar, Cell, Choice, Column, Cut, Field, Key, Kind, Part, Row, Sheet, Tab,
    many_lines, one_line,
};
use crate::theme::{Palette, Rgb, Role, RoleColour, RoleUse, Scheme, Theme};

const WHAT_A_TEXT_IS_FOR: &str = "name one of the roles that are for text";

/// The colours of the 16 in the order terminals number them.
const SIXTEEN: [Color; 16] = [
    Color::Black,
    Color::Red,
    Color::Green,
    Color::Yellow,
    Color::Blue,
    Color::Magenta,
    Color::Cyan,
    Color::Gray,
    Color::DarkGray,
    Color::LightRed,
    Color::LightGreen,
    Color::LightYellow,
    Color::LightBlue,
    Color::LightMagenta,
    Color::LightCyan,
    Color::White,
];

/// The caller's text, none for NULL; bytes that are no UTF-8 are shown as such instead of losing the page.
pub unsafe fn text(callers: *const c_char) -> Option<String> {
    (!callers.is_null()).then(|| {
        unsafe { CStr::from_ptr(callers) }
            .to_string_lossy()
            .into_owned()
    })
}

/// A word of the program's own, none for NULL and an empty one. It is given back, so it has to come back unchanged.
unsafe fn own_word(callers: *const c_char) -> Result<Option<String>, Why> {
    if callers.is_null() {
        return Ok(None);
    }
    let word = unsafe { CStr::from_ptr(callers) }.to_str().map_err(|_| {
        Refused::new(
            "a word the program is given back is no UTF-8",
            "make ids and names of UTF-8 text",
        )
    })?;
    Ok((!word.is_empty()).then(|| word.to_owned()))
}

/// The caller's text on one line, with nothing in it a terminal would obey.
pub unsafe fn line(callers: *const c_char) -> String {
    one_line(&unsafe { text(callers) }.unwrap_or_default())
}

fn text_role(number: u32) -> Result<Role, Why> {
    role(number)
        .filter(|role| role.role_use() == RoleUse::Text)
        .ok_or_else(|| {
            Refused::new(
                format!("the role {number} is none a text is drawn in"),
                WHAT_A_TEXT_IS_FOR,
            )
            .into()
        })
}

fn role(number: u32) -> Option<Role> {
    Role::ALL.get(number as usize).copied()
}

pub struct Options {
    pub name: String,
    /// The name of the first page.
    pub page: String,
    pub theme: Theme,
}

pub unsafe fn options(callers: *const table::Options, shown: Scheme) -> Result<Options, Why> {
    let given = unsafe { sized::read(callers) }.ok_or(Why::Malformed)?;
    if given.name.is_null() || (given.colours.is_null() && given.colour_count > 0) {
        return Err(Why::Malformed);
    }
    let forced = match given.scheme {
        0 => None,
        1 => Some(Scheme::Light),
        2 => Some(Scheme::Dark),
        other => {
            return Err(Refused::new(
                format!("the scheme {other} is none that is known"),
                "name the light one, the dark one or the terminal's own",
            )
            .into());
        }
    };
    let scheme = forced.unwrap_or(shown);
    let theme = if given.colour_count == 0 {
        Theme::of_the_terminal(scheme)
    } else {
        let colours = unsafe { std::slice::from_raw_parts(given.colours, given.colour_count) };
        Theme::new(scheme, palette(colours, forced)?)
    };
    Ok(Options {
        name: unsafe { line(given.name) },
        page: unsafe { own_word(given.page) }?.unwrap_or_default(),
        theme,
    })
}

type Gathered = [[Option<RoleColour>; Role::ALL.len()]; 2];

fn gathered(colours: &[table::Colour]) -> Result<Gathered, Refused> {
    let mut gathered = Gathered::default();
    for (at, given) in colours.iter().enumerate() {
        let wrong = |what: &str| {
            Refused::new(
                format!("the theme's colour {at} {what}"),
                "give each role one colour in each scheme",
            )
        };
        let role = role(given.role).ok_or_else(|| wrong("names no role"))?;
        let scheme = match given.scheme {
            1 => Scheme::Light,
            2 => Scheme::Dark,
            _ => {
                return Err(wrong(
                    "is neither for the light scheme nor for the dark one",
                ));
            }
        };
        let sixteen = SIXTEEN
            .get(given.sixteen as usize)
            .ok_or_else(|| wrong("names none of the terminal's 16 colours"))?;
        if given.colour > 0x00ff_ffff {
            return Err(wrong("is no colour of three bytes"));
        }
        let [_, red, green, blue] = given.colour.to_be_bytes();
        let colour = RoleColour {
            rgb: Rgb::new(red, green, blue),
            sixteen: *sixteen,
        };
        let place = &mut gathered[scheme as usize][role as usize];
        if place.replace(colour).is_some() {
            return Err(wrong(&format!("is the second for {}", role.name())));
        }
    }
    Ok(gathered)
}

/// Every role in each scheme that may be shown: the one forced, else both.
fn palette(colours: &[table::Colour], forced: Option<Scheme>) -> Result<Palette, Refused> {
    let gathered = gathered(colours)?;
    let whole = |scheme: Scheme| {
        let mut colours = [RoleColour {
            rgb: Rgb::new(0, 0, 0),
            sixteen: Color::Reset,
        }; Role::ALL.len()];
        for role in Role::ALL {
            colours[role as usize] = gathered[scheme as usize][role as usize].ok_or_else(|| {
                Refused::new(
                    format!("the theme has no colour for {} in {scheme:?}", role.name()),
                    "give every role a colour in each scheme that may be shown, or no colour at all",
                )
            })?;
        }
        Ok(colours)
    };
    Ok(match forced {
        Some(only) => [whole(only)?; 2],
        None => [whole(Scheme::Light)?, whole(Scheme::Dark)?],
    })
}

pub unsafe fn title(sheet: &mut Sheet, title: *const c_char, beside: *const c_char) {
    sheet.title = unsafe { line(title) };
    sheet.beside = unsafe { line(beside) };
}

pub unsafe fn told(sheet: &mut Sheet, callers: *const c_char, role: u32) -> Result<(), Why> {
    let text = unsafe { text(callers) }.ok_or(Why::Malformed)?;
    sheet.parts.push(Part::Text {
        text: many_lines(&text),
        role: text_role(role)?,
    });
    Ok(())
}

/// The elements the caller counted; NULL beside a count is a fault of the caller's.
unsafe fn counted<'a, T>(first: *const T, count: usize) -> Result<&'a [T], Why> {
    match (first.is_null(), count) {
        (_, 0) => Ok(&[]),
        (true, _) => Err(Why::Malformed),
        (false, count) => Ok(unsafe { std::slice::from_raw_parts(first, count) }),
    }
}

/// An id nothing of the page has yet.
unsafe fn own_id(sheet: &Sheet, callers: *const c_char) -> Result<Option<String>, Why> {
    let id = unsafe { own_word(callers) }?;
    match id {
        Some(id) if sheet.has(&id) => Err(Refused::new(
            format!("two parts of the page have the id {}", one_line(&id)),
            "give each row to choose, each field and each tab of a page an id of its own",
        )
        .into()),
        id => Ok(id),
    }
}

fn number_refused(what: &str, number: u32) -> Why {
    Refused::new(
        format!("the {what} {number} is none that is known"),
        "hand in one of the numbers the contract lists",
    )
    .into()
}

pub unsafe fn heading(sheet: &mut Sheet, callers: *const c_char) {
    sheet.parts.push(Part::Heading(unsafe { line(callers) }));
}

/// A column beside the one before it, or the first of new columns.
pub unsafe fn column(sheet: &mut Sheet, callers: *const table::Column) -> Result<(), Why> {
    let given = unsafe { sized::read(callers) }.ok_or(Why::Malformed)?;
    let column = Column {
        label: unsafe { line(given.label) },
        align: match given.align {
            0 => Align::Start,
            1 => Align::End,
            other => return Err(number_refused("alignment", other)),
        },
        cut: match given.cut {
            0 => Cut::End,
            1 => Cut::Start,
            other => return Err(number_refused("cut", other)),
        },
        rank: given.rank,
    };
    if let Some(Part::Columns(columns)) = sheet.parts.last_mut() {
        columns.push(column);
    } else {
        sheet.parts.push(Part::Columns(vec![column]));
    }
    Ok(())
}

/// How many columns a row said now stands in, none where it stands in none.
fn columns_now(sheet: &Sheet) -> Option<usize> {
    let ends = |part: &&Part| matches!(part, Part::Heading(_) | Part::Columns(_));
    match sheet.parts.iter().rev().find(ends) {
        Some(Part::Columns(columns)) => Some(columns.len()),
        _ => None,
    }
}

pub unsafe fn row(sheet: &mut Sheet, callers: *const table::Row) -> Result<(), Why> {
    let given = unsafe { sized::read(callers) }.ok_or(Why::Malformed)?;
    if given.label.is_null() {
        return Err(Why::Malformed);
    }
    let cells = unsafe { counted(given.cells, given.cell_count) }?
        .iter()
        .map(|cell| {
            Ok(Cell {
                text: unsafe { line(cell.text) },
                role: text_role(cell.role)?,
            })
        })
        .collect::<Result<Vec<Cell>, Why>>()?;
    if let Some(columns) = columns_now(sheet).filter(|columns| cells.len() >= *columns) {
        let room = columns - 1;
        return Err(Refused::new(
            format!(
                "the row has {} cells and the columns room for {room}",
                cells.len()
            ),
            "call `column` for each cell too, the first one being for the labels",
        )
        .into());
    }
    let about = unsafe { text(given.about) }.unwrap_or_default();
    let id = unsafe { own_id(sheet, given.id) }?;
    let mut keys = Vec::new();
    for key in unsafe { counted(given.keys, given.key_count) }? {
        let key = unsafe { new_key(sheet, &keys, key.key, key.label) }?;
        refuse_the_way_out(key.name == ESCAPE)?;
        keys.push(key);
    }
    if id.is_none() && !keys.is_empty() {
        return Err(Refused::new(
            "a row without an id has keys, and the cursor never stands on it",
            "give the row an id, or its keys to the page",
        )
        .into());
    }
    let row = Row {
        id,
        label: unsafe { line(given.label) },
        cells,
        about: many_lines(&about),
        keys,
    };
    sheet.parts.push(Part::Row(row));
    Ok(())
}

pub unsafe fn bar(sheet: &mut Sheet, callers: *const table::Bar) -> Result<(), Why> {
    let given = unsafe { sized::read(callers) }.ok_or(Why::Malformed)?;
    if given.label.is_null() {
        return Err(Why::Malformed);
    }
    if given.is_known != 0 && given.thousandths > 1000 {
        return Err(Refused::new(
            format!(
                "a bar is full at 1000, and {} was handed in",
                given.thousandths
            ),
            "hand in how much is full of a thousand",
        )
        .into());
    }
    sheet.parts.push(Part::Bar(Bar {
        label: unsafe { line(given.label) },
        thousandths: (given.is_known != 0).then_some(given.thousandths),
        role: text_role(given.role)?,
        detail: unsafe { line(given.detail) },
    }));
    Ok(())
}

pub unsafe fn field(sheet: &mut Sheet, callers: *const table::Field) -> Result<(), Why> {
    let given = unsafe { sized::read(callers) }.ok_or(Why::Malformed)?;
    if given.label.is_null() {
        return Err(Why::Malformed);
    }
    refuse_beside_tabs(!sheet.tabs.is_empty())?;
    let kind = match given.kind {
        0 => Kind::Text,
        1 => Kind::Secret,
        2 => Kind::Number,
        3 => Kind::Switch,
        4 => Kind::Choice,
        other => return Err(number_refused("kind of field", other)),
    };
    let value = unsafe { own_word(given.value) }?.unwrap_or_default();
    if kind == Kind::Secret && !value.is_empty() {
        return Err(Refused::new(
            "a secret was handed in to be shown",
            "leave `value` out and set `is_held` where the program keeps a secret",
        )
        .into());
    }
    let choices = unsafe { counted(given.choices, given.choice_count) }?
        .iter()
        .map(|choice| {
            let value = unsafe { own_word(choice.value) }?.unwrap_or_default();
            let label = unsafe { line(choice.label) };
            let label = if label.is_empty() {
                one_line(&value)
            } else {
                label
            };
            Ok(Choice { value, label })
        })
        .collect::<Result<Vec<Choice>, Why>>()?;
    let field = Field {
        id: unsafe { own_id(sheet, given.id) }?.ok_or(Why::Malformed)?,
        label: unsafe { line(given.label) },
        kind,
        value,
        is_held: given.is_held != 0,
        choices,
        help: unsafe { line(given.help) },
        problem: unsafe { line(given.problem) },
    };
    sheet.parts.push(Part::Field(field));
    Ok(())
}

/// More lines than any window has are a fault, and would be memory for nothing.
const MOST_LINES: u32 = 1000;

pub unsafe fn area(sheet: &mut Sheet, callers: *const table::Area) -> Result<(), Why> {
    let given = unsafe { sized::read(callers) }.ok_or(Why::Malformed)?;
    if !(1..=MOST_LINES).contains(&given.lines) {
        return Err(Refused::new(
            format!("an area of {} lines was asked for", given.lines),
            format!("ask for 1 to {MOST_LINES}"),
        )
        .into());
    }
    let area = Area {
        id: unsafe { own_id(sheet, given.id) }?.ok_or(Why::Malformed)?,
        lines: given.lines as usize,
    };
    sheet.parts.push(Part::Area(area));
    Ok(())
}

pub unsafe fn put(canvas: &mut Canvas, callers: *const table::Put) -> Result<(), Why> {
    let given = unsafe { sized::read(callers) }.ok_or(Why::Malformed)?;
    if given.text.is_null() {
        return Err(Why::Malformed);
    }
    let background = role(given.background)
        .filter(|role| role.role_use() == RoleUse::Background)
        .ok_or_else(|| {
            Refused::new(
                format!("the role {} is none for a background", given.background),
                "name one of the roles that are for a background",
            )
        })?;
    let drawn = role(given.role)
        .filter(|role| role.role_use() != RoleUse::Background)
        .ok_or_else(|| {
            Refused::new(
                format!("the role {} is none anything is drawn in", given.role),
                "name one of the roles that are for text or for a border",
            )
        })?;
    canvas.put(Put {
        column: given.column as usize,
        line: given.line as usize,
        text: unsafe { line(given.text) },
        role: drawn,
        background,
        is_bold: given.is_bold != 0,
    });
    Ok(())
}

fn refuse_beside_tabs(has_both: bool) -> Result<(), Why> {
    if has_both {
        return Err(Refused::new(
            "the page has fields and tabs, and the Tab key is for both",
            "put the fields on a page of their own",
        )
        .into());
    }
    Ok(())
}

pub unsafe fn tab(
    sheet: &mut Sheet,
    id: *const c_char,
    label: *const c_char,
    is_shown: u32,
) -> Result<(), Why> {
    refuse_beside_tabs(sheet.fields().next().is_some())?;
    refuse_the_tab_key(keys_of_all(sheet).any(|key| key.name == TAB))?;
    let id = unsafe { own_id(sheet, id) }?.ok_or(Why::Malformed)?;
    if is_shown != 0 && sheet.tabs.iter().any(|tab| tab.is_shown) {
        return Err(Refused::new(
            "two tabs of the page are shown",
            "say of one tab alone that it is shown",
        )
        .into());
    }
    sheet.tabs.push(Tab {
        id,
        label: unsafe { line(label) },
        is_shown: is_shown != 0,
    });
    Ok(())
}

pub unsafe fn search(sheet: &mut Sheet, callers: *const c_char) -> Result<(), Why> {
    refuse_the_search_key(keys_of_all(sheet).any(|key| is_the_search_key(&key.name)))?;
    sheet.search = Some(unsafe { line(callers) });
    Ok(())
}

/// The keys of the page and of each of its rows.
fn keys_of_all(sheet: &Sheet) -> impl Iterator<Item = &Key> {
    let of_the_rows = sheet.parts.iter().flat_map(|part| match part {
        Part::Row(row) => row.keys.as_slice(),
        _ => &[],
    });
    sheet.keys.iter().chain(of_the_rows)
}

fn is_the_search_key(name: &str) -> bool {
    name.chars().eq([SEARCH])
}

fn refuse_the_search_key(is_taken: bool) -> Result<(), Why> {
    if is_taken {
        return Err(Refused::new(
            format!("the page is searched with {SEARCH} and takes the key for itself"),
            "name another key",
        )
        .into());
    }
    Ok(())
}

fn refuse_the_key_for_all_keys(is_taken: bool) -> Result<(), Why> {
    if is_taken {
        return Err(Refused::new(
            format!("{ALL_KEYS} shows all keys on every page"),
            "name another key",
        )
        .into());
    }
    Ok(())
}

fn refuse_the_way_out(is_taken: bool) -> Result<(), Why> {
    if is_taken {
        return Err(Refused::new(
            format!("a row takes {ESCAPE}, the way out of the page"),
            "name another key, or give this one to the page",
        )
        .into());
    }
    Ok(())
}

fn refuse_the_tab_key(is_taken: bool) -> Result<(), Why> {
    if is_taken {
        return Err(Refused::new(
            "the page has tabs and goes through them with the Tab key",
            "name another key",
        )
        .into());
    }
    Ok(())
}

pub unsafe fn status(sheet: &mut Sheet, callers: *const c_char, role: u32) -> Result<(), Why> {
    let text = many_lines(&unsafe { text(callers) }.unwrap_or_default());
    let role = text_role(role)?;
    sheet.status = Some(Cell { text, role });
    Ok(())
}

pub unsafe fn stand(sheet: &mut Sheet, callers: *const c_char) -> Result<(), Why> {
    sheet.stand = unsafe { own_word(callers) }?;
    Ok(())
}

/// The name of a page, which is any text of the program's own, an empty one too.
pub unsafe fn page(callers: *const c_char) -> Result<String, Why> {
    if callers.is_null() {
        return Err(Why::Malformed);
    }
    Ok(unsafe { own_word(callers) }?.unwrap_or_default())
}

pub unsafe fn key(sheet: &mut Sheet, name: *const c_char, label: *const c_char) -> Result<(), Why> {
    let key = unsafe { new_key(sheet, &sheet.keys, name, label) }?;
    sheet.keys.push(key);
    Ok(())
}

/// A key beside those `taken` on the same page or row.
unsafe fn new_key(
    sheet: &Sheet,
    taken: &[Key],
    name: *const c_char,
    label: *const c_char,
) -> Result<Key, Why> {
    let (Some(name), false) = (unsafe { text(name) }, label.is_null()) else {
        return Err(Why::Malformed);
    };
    let refused = |what: &str| {
        Refused::new(
            format!("the key {} {what}", one_line(&name)),
            "name each key once: one character, or enter, esc, tab, space, delete or backspace",
        )
    };
    if !is_a_key(&name) {
        return Err(refused("is none a page can take").into());
    }
    refuse_the_key_for_all_keys(name.chars().eq([ALL_KEYS]))?;
    refuse_the_search_key(sheet.search.is_some() && is_the_search_key(&name))?;
    refuse_the_tab_key(!sheet.tabs.is_empty() && name == TAB)?;
    if taken.iter().any(|taken| taken.name == name) {
        return Err(refused("is named twice").into());
    }
    let label = unsafe { line(label) };
    Ok(Key { name, label })
}

#[cfg(test)]
mod tests {
    use std::mem::offset_of;
    use std::ptr::null;

    use super::{Key, Part, Sheet, Why, row, table};

    /// Hands in a row with one key, as a caller has it for whom it is `size` bytes long.
    fn hand_in_a_row_of(size: usize, sheet: &mut Sheet) -> Result<(), Why> {
        let keys = [table::Key {
            key: c"d".as_ptr(),
            label: c"shut".as_ptr(),
        }];
        let given = table::Row {
            size: u32::try_from(size).unwrap(),
            id: c"tap".as_ptr(),
            label: c"Tap".as_ptr(),
            cells: null(),
            cell_count: 0,
            about: null(),
            keys: keys.as_ptr(),
            key_count: keys.len(),
        };
        // SAFETY: every text ends with a NUL, and all of it outlives the call.
        unsafe { row(sheet, &raw const given) }
    }

    #[test]
    fn a_row_is_read_with_its_keys_and_one_that_ends_before_them_is_malformed() {
        let mut sheet = Sheet::default();
        assert!(hand_in_a_row_of(size_of::<table::Row>(), &mut sheet).is_ok());
        let Some(Part::Row(read)) = sheet.parts.pop() else {
            panic!("no row was read");
        };
        let shut = Key {
            name: "d".to_owned(),
            label: "shut".to_owned(),
        };
        assert_eq!(read.keys, [shut]);
        let short = hand_in_a_row_of(offset_of!(table::Row, keys), &mut sheet);
        assert!(matches!(short, Err(Why::Malformed)));
    }
}
