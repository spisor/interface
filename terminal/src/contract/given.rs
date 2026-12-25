//! What a caller hands in, read into what the library works with.

use std::ffi::{CStr, c_char};

use ratatui::style::Color;

use super::guard::Why;
use super::sized;
use super::table;
use crate::keys::is_a_key;
use crate::refused::Refused;
use crate::sheet::{Key, Part, Row, Sheet, many_lines, one_line};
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

unsafe fn line(callers: *const c_char) -> String {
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

pub unsafe fn row(sheet: &mut Sheet, callers: *const table::Row) -> Result<(), Why> {
    let given = unsafe { sized::read(callers) }.ok_or(Why::Malformed)?;
    if given.label.is_null() {
        return Err(Why::Malformed);
    }
    let id = unsafe { own_word(given.id) }?;
    if let Some(id) = id.as_deref()
        && sheet.choices().any(|choice| choice == id)
    {
        return Err(Refused::new(
            format!("two rows of the page have the id {}", one_line(id)),
            "give each row that can be chosen an id of its own",
        )
        .into());
    }
    sheet.parts.push(Part::Row(Row {
        id,
        label: unsafe { line(given.label) },
        detail: unsafe { line(given.detail) },
        role: text_role(given.role)?,
    }));
    Ok(())
}

pub unsafe fn key(sheet: &mut Sheet, name: *const c_char, label: *const c_char) -> Result<(), Why> {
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
    if sheet.keys.iter().any(|taken| taken.name == name) {
        return Err(refused("is named twice").into());
    }
    let label = unsafe { line(label) };
    sheet.keys.push(Key { name, label });
    Ok(())
}
