//! Every part a page is made of, drawn wide and narrow, and what the user does with it. The application is invented.

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use ratatui::crossterm::event::{Event, KeyCode};
use support::told::{Told, assert_snapshot, painter, press, typed};
use terminal_pages::canvas::Put;
use terminal_pages::keys::handle;
use terminal_pages::open::Open;
use terminal_pages::paint::Painter;
use terminal_pages::sheet::{
    Align, Area, Bar, Cell, Choice, Column, Cut, Field, Key, Kind, Part, Row, Sheet, Tab,
};
use terminal_pages::theme::{ColourDepth, Rgb, Role, RoleColour, Scheme, Theme};
use terminal_pages::walk::{Ending, Move};

const WIDE: (u16, u16) = (80, 24);
const NARROW: (u16, u16) = (50, 24);

fn cell(text: &str, role: Role) -> Cell {
    Cell {
        text: text.to_owned(),
        role,
    }
}

fn row(id: &str, label: &str, cells: &[(&str, Role)], about: &str) -> Part {
    Part::Row(Row {
        id: (!id.is_empty()).then(|| id.to_owned()),
        label: label.to_owned(),
        cells: cells.iter().map(|(text, role)| cell(text, *role)).collect(),
        about: about.to_owned(),
        ..Row::default()
    })
}

/// A row with keys of its own.
fn keyed(id: &str, keys: &[(&str, &str)]) -> Part {
    let Part::Row(plain) = row(id, id, &[], "") else {
        unreachable!("a row is made");
    };
    let keys = keys.iter().map(|(name, label)| key(name, label)).collect();
    Part::Row(Row { keys, ..plain })
}

/// A tap that can be shut and a wall where nothing can be done but look at it.
fn yard() -> Sheet {
    Sheet {
        title: "Yard".to_owned(),
        parts: vec![
            keyed("tap", &[("enter", "turn on"), ("d", "shut"), ("j", "jam")]),
            row("wall", "wall", &[], ""),
        ],
        keys: vec![key("c", "look at all"), key("enter", "open")],
        ..Sheet::default()
    }
}

fn last_line(program: &Told, keys: &[KeyCode]) -> String {
    let drawn = program.after(WIDE, keys);
    drawn.lines().last().expect("a last line").to_owned()
}

fn heading(text: &str) -> Part {
    Part::Heading(text.to_owned())
}

fn column(label: &str, align: Align, cut: Cut, rank: u32) -> Column {
    Column {
        label: label.to_owned(),
        align,
        cut,
        rank,
    }
}

fn key(name: &str, label: &str) -> Key {
    Key {
        name: name.to_owned(),
        label: label.to_owned(),
    }
}

fn tab(id: &str, label: &str, is_shown: bool) -> Tab {
    Tab {
        id: id.to_owned(),
        label: label.to_owned(),
        is_shown,
    }
}

fn bar(label: &str, thousandths: Option<u32>, detail: &str) -> Part {
    Part::Bar(Bar {
        label: label.to_owned(),
        thousandths,
        role: Role::AccentText,
        detail: detail.to_owned(),
    })
}

fn field(id: &str, label: &str, kind: Kind, value: &str) -> Field {
    Field {
        id: id.to_owned(),
        label: label.to_owned(),
        kind,
        value: value.to_owned(),
        is_held: false,
        choices: Vec::new(),
        help: String::new(),
        problem: String::new(),
    }
}

fn home() -> Sheet {
    Sheet {
        title: "2.1".to_owned(),
        beside: "~/projects/orchard   main".to_owned(),
        parts: vec![
            row(
                "",
                "The well",
                &[("open until 14 February", Role::SuccessText)],
                "",
            ),
            bar("Today", Some(410), "new at 16:20"),
            bar("This week", Some(714), "new on Monday 09:00, 2 min ago"),
            bar("This month", None, "asking"),
            heading(""),
            row(
                "start",
                "Start",
                &[("the pump, at once", Role::TextMuted)],
                "",
            ),
            row(
                "continue",
                "Continue",
                &[("the last round in this field", Role::TextMuted)],
                "",
            ),
            heading(""),
            row(
                "trees",
                "Trees",
                &[
                    ("3 open", Role::Text),
                    ("1 waits for you", Role::WarningText),
                ],
                "",
            ),
            row(
                "harvest",
                "Harvest",
                &[("14 baskets", Role::Text), ("6 crates", Role::Text)],
                "",
            ),
        ],
        keys: vec![key("enter", "open"), key("s", "start"), key("h", "help")],
        ..Sheet::default()
    }
}

fn trees() -> Sheet {
    Sheet {
        title: "Trees".to_owned(),
        tabs: vec![tab("here", "this field", false), tab("all", "all", true)],
        parts: vec![
            heading("Open now"),
            Part::Columns(vec![
                column("tree", Align::Start, Cut::End, 0),
                column("state", Align::Start, Cut::End, 1),
                column("fruit", Align::End, Cut::End, 3),
                column("field", Align::Start, Cut::Start, 2),
            ]),
            row(
                "old-pear",
                "old-pear",
                &[
                    ("! waits for a ladder", Role::WarningText),
                    ("12", Role::Text),
                    (
                        "~/projects/orchard/by-the-river/behind-the-shed",
                        Role::TextMuted,
                    ),
                ],
                "old-pear is reached from the other side, so the ladder is brought there.",
            ),
            row(
                "young-plum",
                "young-plum",
                &[
                    ("grows", Role::SuccessText),
                    ("1,204", Role::Text),
                    ("~/projects/orchard", Role::TextMuted),
                ],
                "",
            ),
            heading("Last year"),
            row("cherry", "cherry", &[("felled", Role::TextMuted)], ""),
        ],
        search: Some("search".to_owned()),
        status: Some(cell("The ladder is on its way.", Role::TextMuted)),
        keys: vec![key("enter", "look at it"), key("c", "stop")],
        ..Sheet::default()
    }
}

fn form() -> Sheet {
    let mut fruit = field("fruit", "Fruit", Kind::Choice, "plum");
    fruit.choices = ["pear", "plum", "cherry"]
        .map(|value| Choice {
            value: value.to_owned(),
            label: value.to_uppercase(),
        })
        .to_vec();
    let mut code = field("code", "Code of the gate", Kind::Secret, "");
    code.is_held = true;
    code.help = "It stays on this machine.".to_owned();
    let mut count = field("count", "Trees", Kind::Number, "12");
    count.problem = "The field has room for 10.".to_owned();
    Sheet {
        title: "New tree".to_owned(),
        parts: vec![
            Part::Text {
                text: "What is to be planted?".to_owned(),
                role: Role::Text,
            },
            Part::Field(field("name", "Name", Kind::Text, "")),
            Part::Field(fruit),
            Part::Field(count),
            Part::Field(code),
            Part::Field(field("water", "Water it", Kind::Switch, "on")),
            heading(""),
            row("plant", "Plant it", &[], ""),
        ],
        keys: vec![key("x", "clear")],
        ..Sheet::default()
    }
}

/// A program whose first page is `first` and which has `trees` and `form` too.
fn orchard(first: Sheet) -> Told {
    Told::new([first])
        .with("trees", [trees()])
        .with("form", [form()])
}

#[test]
fn every_part_wide_and_narrow() {
    let is_opened = |to: &'static str| {
        orchard(home()).then(move |heard, asked| {
            if heard == "start:enter" {
                asked.send(Move::Go(to.to_owned()));
            }
        })
    };
    let into = [KeyCode::Enter];
    for (name, size) in [("wide", WIDE), ("narrow", NARROW)] {
        let snapshot =
            |page: &str, drawn: &str| assert_snapshot(&format!("{page}-{name}.txt"), drawn);
        snapshot("home", &orchard(home()).after(size, &[]));
        snapshot("table", &is_opened("trees").after(size, &into));
        snapshot("form", &is_opened("form").after(size, &into));
    }
}

#[test]
fn the_way_out_stays_in_the_narrowest_window() {
    let drawn = orchard(trees()).after((30, 24), &[]);
    let last = drawn.lines().last().expect("a last line");
    assert!(last.ends_with("esc leave"), "{last}");
}

#[test]
fn a_column_that_may_go_goes_before_one_that_may_not_is_cut() {
    for width in 20..100 {
        let drawn = orchard(trees()).after((width, 24), &[]);
        let head = drawn
            .lines()
            .find(|line| line.contains("  tree"))
            .expect("a head");
        let has = |column: &str| head.contains(column);
        assert!(has("state") || !has("field"), "{width}: {head}");
        assert!(has("field") || !has("fruit"), "{width}: {head}");
        if (70..90).contains(&width) {
            assert!(
                has("fruit") && drawn.contains("\u{2026}"),
                "{width}: {drawn}"
            );
        }
    }
}

#[test]
fn a_field_that_is_left_is_handed_over_if_it_changed_and_always_before_a_choice() {
    let mut form = form();
    let Part::Field(count) = &mut form.parts[3] else {
        panic!("the number stands there");
    };
    count.problem.clear();
    let program = orchard(form);
    let mut keys = typed("oak");
    keys.extend([KeyCode::Enter, KeyCode::Right, KeyCode::Tab, KeyCode::Down]);
    keys.extend(typed("s3cret"));
    keys.extend([KeyCode::Down, KeyCode::Char(' '), KeyCode::Char('x')]);
    keys.extend([KeyCode::Down, KeyCode::Enter]);
    program.after(WIDE, &keys);
    assert_eq!(
        *program.heard.borrow(),
        [
            "name=oak",
            "fruit=cherry",
            "code=s3cret",
            "water=off",
            "water:x",
            "plant:enter"
        ]
    );
}

#[test]
fn a_number_that_is_none_stays_and_nothing_is_chosen_meanwhile() {
    let mut sheet = form();
    sheet.keys.push(key("tab", "next"));
    let program = orchard(sheet);
    let mut keys = vec![KeyCode::Down, KeyCode::Down];
    keys.extend(typed("x"));
    keys.extend([KeyCode::Down, KeyCode::Enter, KeyCode::Tab]);
    let drawn = program.after(WIDE, &keys);
    assert!(
        drawn.contains("12x_") && drawn.contains("This is not a number."),
        "{drawn}"
    );
    assert_eq!(*program.heard.borrow(), Vec::<String>::new());
    let program = orchard(form());
    let mut keys = vec![KeyCode::Down, KeyCode::Down, KeyCode::Char(' ')];
    keys.extend(typed("7"));
    keys.push(KeyCode::Backspace);
    keys.push(KeyCode::Backspace);
    keys.extend(typed(".5"));
    keys.push(KeyCode::Down);
    let drawn = program.after(WIDE, &keys);
    assert_eq!(*program.heard.borrow(), ["count=12.5"], "{drawn}");
}

#[test]
fn esc_drops_what_was_changed_first_and_leaves_then() {
    let program = orchard(form());
    let mut keys = typed("oak");
    let changed = program.after(WIDE, &keys);
    assert!(changed.contains("oak_") && changed.contains("esc drop what you changed"));
    keys.push(KeyCode::Esc);
    let dropped = program.after(WIDE, &keys);
    assert!(
        !dropped.contains("oak") && dropped.contains("esc leave"),
        "{dropped}"
    );
    keys.push(KeyCode::Esc);
    let events: Vec<Event> = keys.into_iter().map(press).collect();
    let (_, ending) = program.walk(WIDE, events, &painter(ColourDepth::None));
    assert_eq!(ending, Ok(Ending::Left));
    assert_eq!(*program.heard.borrow(), Vec::<String>::new());
}

#[test]
fn a_secret_is_never_drawn_and_left_empty_means_unchanged() {
    let program = orchard(form());
    let to_the_code = [KeyCode::Down; 3];
    let mut keys = to_the_code.to_vec();
    keys.extend(typed("s3cret"));
    let drawn = program.after(WIDE, &keys);
    assert!(!drawn.contains("s3"), "{drawn}");
    let mut keys = to_the_code.to_vec();
    keys.extend([KeyCode::Char('a'), KeyCode::Backspace, KeyCode::Down]);
    program.after(WIDE, &keys);
    assert_eq!(*program.heard.borrow(), Vec::<String>::new());
}

#[test]
fn what_is_typed_stays_when_the_page_is_told_anew_and_a_page_s_letters_are_not_heard_meanwhile() {
    let mut told_anew = form();
    told_anew.beside = "told anew".to_owned();
    let program = orchard(form()).then(|_, asked| asked.change());
    program.say("", told_anew);
    let drawn = program.after(WIDE, &typed("xx"));
    assert!(
        drawn.contains("xx_") && drawn.contains("told anew"),
        "{drawn}"
    );
    assert_eq!(*program.heard.borrow(), Vec::<String>::new());
}

#[test]
fn a_paste_goes_into_the_field_as_one_line() {
    let program = orchard(form());
    let paste = |text: &str| Event::Paste(text.to_owned());
    let (_, _) = program.walk(
        WIDE,
        vec![paste(" oak\n"), press(KeyCode::Down)],
        &painter(ColourDepth::None),
    );
    let several = vec![paste("oak\nplum"), press(KeyCode::Down)];
    let (_, _) = program.walk(WIDE, several, &painter(ColourDepth::None));
    assert_eq!(*program.heard.borrow(), ["name=oak"]);
}

#[test]
fn after_a_choice_the_cursor_goes_to_the_first_field_with_a_problem_unless_the_program_says_where()
{
    let program = orchard(form());
    let end = [KeyCode::PageDown, KeyCode::Enter];
    assert!(program.after(WIDE, &end).contains("\u{203a} Trees"));
    let mut stands = form();
    stands.stand = Some("water".to_owned());
    let program = orchard(stands);
    assert!(
        program.after(WIDE, &[]).contains("\u{203a} Water it"),
        "a page opens there"
    );
    let moved = program.after(WIDE, &[KeyCode::Up]);
    assert!(
        moved.contains("\u{203a} Code"),
        "moving is the user's: {moved}"
    );
    assert!(program.after(WIDE, &end).contains("\u{203a} Water it"));
}

#[test]
fn tabs_are_told_by_their_id_in_both_directions() {
    let program = orchard(trees());
    program.after(WIDE, &[KeyCode::Tab, KeyCode::BackTab]);
    assert_eq!(*program.heard.borrow(), ["here:tab", "here:tab"]);
}

#[test]
fn a_search_leaves_the_rows_that_hold_it_and_esc_shows_all_again() {
    let program = orchard(trees());
    let mut keys = vec![KeyCode::Char('/')];
    keys.extend(typed("GROW"));
    let narrowed = program.after(WIDE, &keys);
    assert!(narrowed.contains("/ GROW_") && narrowed.contains("\u{203a} young-plum"));
    assert!(
        !narrowed.contains("old-pear") && !narrowed.contains("cherry"),
        "{narrowed}"
    );
    keys.extend([KeyCode::Enter, KeyCode::Enter, KeyCode::Char('c')]);
    let after = program.after(WIDE, &keys);
    assert_eq!(
        *program.heard.borrow(),
        ["young-plum:enter", "young-plum:c"],
        "{after}"
    );
    keys.push(KeyCode::Esc);
    let all = program.after(WIDE, &keys);
    assert!(
        all.contains("old-pear") && all.contains("\u{203a} young-plum"),
        "{all}"
    );
    let nothing = [vec![KeyCode::Char('/')], typed("oak")].concat();
    assert!(
        program
            .after(WIDE, &nothing)
            .contains("Nothing here has that in it.")
    );
}

#[test]
fn pages_open_over_each_other_and_are_told_when_they_are_left() {
    let program = orchard(home()).then(|heard, asked| match heard {
        "continue:enter" => asked.send(Move::Go("trees".to_owned())),
        "trees/young-plum:enter" => {
            asked.send(Move::Back);
            asked.send(Move::Go("form".to_owned()));
        }
        "form/plant:enter" => asked.send(Move::Go(String::new())),
        _ => {}
    });
    let to_the_form = [KeyCode::Down, KeyCode::Enter, KeyCode::Down, KeyCode::Enter];
    let trees = program.after(WIDE, &to_the_form[..2]);
    assert!(
        trees.contains(" Orchard / Trees ") && trees.contains("esc back"),
        "{trees}"
    );
    assert_eq!(program.left.take(), ["trees", ""]);
    let back = program.after(WIDE, &[&to_the_form[..2], &[KeyCode::Esc]].concat());
    assert!(
        back.contains(" Orchard 2.1 ") && back.contains("\u{203a} Continue"),
        "{back}"
    );
    assert_eq!(program.left.take(), ["trees", ""]);
    let form = program.after(WIDE, &to_the_form);
    assert!(form.contains(" Orchard / New tree "), "{form}");
    assert_eq!(program.left.take(), ["trees", "form", ""]);
    let home = [&to_the_form[..], &[KeyCode::PageDown, KeyCode::Enter]].concat();
    let home = program.after(WIDE, &home);
    assert!(home.contains(" Orchard 2.1 "), "{home}");
    assert_eq!(program.left.take(), ["trees", "form", ""]);
}

#[test]
fn a_page_whose_thing_is_gone_goes_back_and_two_that_send_each_other_on_are_named() {
    let is_gone = Rc::new(RefCell::new(false));
    let gone = Rc::clone(&is_gone);
    let program = orchard(home()).then(move |heard, asked| match heard {
        "start:enter" => asked.send(Move::Go("trees".to_owned())),
        "tell trees" if *gone.borrow() => asked.send(Move::Back),
        "trees/old-pear:c" => *gone.borrow_mut() = true,
        _ => {}
    });
    let keys = [
        KeyCode::Enter,
        KeyCode::Down,
        KeyCode::Up,
        KeyCode::Char('c'),
    ];
    let drawn = program.after(WIDE, &keys);
    assert!(drawn.contains(" Orchard 2.1 "), "{drawn}");
    let program = orchard(home()).then(|heard, asked| match heard {
        "tell " => asked.send(Move::Go("trees".to_owned())),
        "tell trees" => asked.send(Move::Back),
        _ => {}
    });
    let (_, ending) = program.walk(
        WIDE,
        vec![Event::FocusGained; 400],
        &painter(ColourDepth::None),
    );
    let why = ending.expect_err("they never end").detail;
    assert!(why.contains("\"trees\"") && why.contains("\"\""), "{why}");
    assert_eq!(program.left.borrow().last().map(String::as_str), Some(""));
}

fn thing_named(id: &str) -> Part {
    row(id, id, &[], "")
}

#[test]
fn where_the_program_wants_the_cursor_counts_until_the_next_key() {
    let added = |stand: Option<&str>| Sheet {
        parts: ["pear", "plum", "cherry"].map(thing_named).to_vec(),
        stand: stand.map(str::to_owned),
        ..Sheet::default()
    };
    // The page says twice that it adds, and names the new row only then, as slow work does.
    let slow = || {
        let sheets = [added(None), added(None), added(None), added(Some("cherry"))];
        Told::new(sheets).then(|heard, asked| {
            if heard == "tell " {
                asked.change();
            }
        })
    };
    let after = |events: &[Event]| {
        let quiet = [Event::FocusGained, Event::FocusGained, Event::FocusGained];
        let events = [events, &quiet].concat();
        let (terminal, _) = slow().walk(WIDE, events, &painter(ColourDepth::None));
        support::told::drawn(&terminal)
    };
    let drawn = after(&[]);
    assert!(drawn.contains("\u{203a} cherry"), "{drawn}");
    let moved = after(&[press(KeyCode::Down)]);
    assert!(
        moved.contains("\u{203a} plum"),
        "the cursor is the user's again: {moved}"
    );
}

#[test]
fn a_page_come_back_to_with_esc_keeps_its_cursor_and_the_program_that_goes_back_may_move_it() {
    let mut always_stands = home();
    always_stands.stand = Some("harvest".to_owned());
    let program = orchard(always_stands).then(|heard, asked| match heard {
        "start:enter" => asked.send(Move::Go("trees".to_owned())),
        "trees/old-pear:c" => asked.send(Move::Back),
        _ => {}
    });
    let to_the_trees = [KeyCode::Home, KeyCode::Enter];
    let esc = program.after(WIDE, &[&to_the_trees[..], &[KeyCode::Esc]].concat());
    assert!(esc.contains("\u{203a} Start"), "{esc}");
    let sent = [
        &to_the_trees[..],
        &[KeyCode::Down, KeyCode::Up, KeyCode::Char('c')],
    ]
    .concat();
    let sent = program.after(WIDE, &sent);
    assert!(sent.contains("\u{203a} Harvest"), "{sent}");
}

#[test]
fn a_search_finds_what_is_told_beneath_a_row() {
    let program = orchard(trees());
    let keys = [vec![KeyCode::Char('/')], typed("Other Side")].concat();
    let found = program.after(WIDE, &keys);
    assert!(
        found.contains("\u{203a} old-pear") && found.contains("reached from the other side"),
        "{found}"
    );
    assert!(!found.contains("young-plum"), "{found}");
}

#[test]
fn every_key_belongs_to_the_search_while_it_is_typed() {
    let mut sheet = trees();
    sheet.keys.push(key("delete", "fell it"));
    let program = orchard(sheet);
    let begun = [KeyCode::Char('/'), KeyCode::Char('p')];
    let others = [
        KeyCode::Delete,
        KeyCode::Left,
        KeyCode::Tab,
        KeyCode::BackTab,
        KeyCode::Insert,
    ];
    let drawn = program.after(WIDE, &[&begun[..], &others[..]].concat());
    assert!(drawn.contains("/ p_"), "{drawn}");
    assert_eq!(*program.heard.borrow(), Vec::<String>::new());
    program.after(
        WIDE,
        &[&begun[..], &[KeyCode::Enter, KeyCode::Delete]].concat(),
    );
    assert_eq!(*program.heard.borrow(), ["old-pear:delete"]);
}

#[test]
fn the_last_line_shows_how_a_field_is_changed_and_no_key_that_is_not_heard() {
    let program = orchard(form());
    assert_eq!(last_line(&program, &[]), " esc leave");
    assert_eq!(
        last_line(&program, &[KeyCode::Down]),
        " space change   x clear   esc leave"
    );
}

#[test]
fn the_last_line_shows_the_keys_of_the_row_the_cursor_is_on_before_the_page_s() {
    let program = orchard(yard());
    assert_eq!(
        last_line(&program, &[]),
        " enter turn on   d shut   j jam   c look at all   esc leave"
    );
    assert_eq!(
        last_line(&program, &[KeyCode::Down]),
        " c look at all   enter open   esc leave"
    );
}

#[test]
fn the_last_line_shows_no_key_of_the_page_while_a_search_is_typed() {
    let program = orchard(Sheet {
        search: Some("search".to_owned()),
        tabs: vec![tab("here", "here", true), tab("all", "all", false)],
        ..yard()
    });
    let typing = [KeyCode::Char('/'), KeyCode::Char('a')];
    assert_eq!(last_line(&program, &typing), " enter done   esc show all");
    let done = [&typing[..], &[KeyCode::Enter]].concat();
    assert_eq!(
        last_line(&program, &done),
        " enter turn on   d shut   j jam   c look at all   ? all keys   esc show all"
    );
}

#[test]
fn the_way_out_a_page_names_itself_comes_last_and_is_never_cut_off() {
    let mut sheet = yard();
    sheet.keys.insert(0, key("esc", "stop watering"));
    sheet.search = Some("search every tree there is".to_owned());
    let program = orchard(sheet);
    let shown = last_line(&program, &[]);
    assert!(
        shown.ends_with("   ? all keys   esc stop watering"),
        "{shown}"
    );
    assert_eq!(shown.matches("esc").count(), 1, "{shown}");
    let searching = last_line(&program, &[KeyCode::Char('/'), KeyCode::Enter]);
    assert!(searching.ends_with("   esc show all"), "{searching}");
    assert_eq!(searching.matches("esc").count(), 1, "{searching}");
}

/// A yard whose tap has more keys than a narrow window shows.
fn busy_yard() -> Sheet {
    let mut sheet = yard();
    sheet.search = Some("search".to_owned());
    sheet.keys.push(key("p", "paint the fence"));
    sheet
}

#[test]
fn keys_without_room_are_left_out_whole_and_the_last_line_says_how_to_see_them() {
    let program = orchard(busy_yard());
    let last = |width| {
        let drawn = program.after((width, 24), &[]);
        drawn.lines().last().expect("a last line").to_owned()
    };
    let all = " enter turn on   d shut   j jam   c look at all   p paint the fence   / search   esc leave";
    assert_eq!(last(90), all);
    let fewer = " enter turn on   d shut   j jam   c look at all   ? all keys   esc leave";
    assert_eq!(last(89), fewer);
    assert_eq!(last(40), " enter turn on   ? all keys   esc leave");
    assert_eq!(last(30), " ? all keys   esc leave");
    assert_eq!(last(12), " esc leave");
}

#[test]
fn all_keys_are_shown_on_request_and_the_page_is_then_as_it_was() {
    let program = orchard(busy_yard());
    let shown = program.after(NARROW, &[KeyCode::Char('?')]);
    let shown_words = shown
        .split_whitespace()
        .filter(|word| *word != "\u{2502}")
        .collect::<Vec<_>>()
        .join(" ");
    for part in [
        "On this row",
        "enter turn on",
        "d shut",
        "On this page",
        "c look at all",
        "p paint the fence",
        "/ search",
        "On every page",
        "up, down, k move",
        "esc leave",
        "ctrl+c leave all pages",
    ] {
        assert!(shown_words.contains(part), "{part} is not in {shown}");
    }
    assert!(!shown_words.contains("enter open"), "{shown}");
    assert_eq!(shown.lines().last(), Some(" esc back"));
    assert_snapshot("keys-narrow.txt", &shown);
    let down = [KeyCode::Down];
    let before = program.after(NARROW, &down);
    for back in [KeyCode::Char('?'), KeyCode::Esc] {
        let meanwhile = [
            KeyCode::Down,
            KeyCode::Char('?'),
            KeyCode::Up,
            KeyCode::Char('c'),
            KeyCode::Enter,
            back,
        ];
        assert_eq!(program.after(NARROW, &meanwhile), before);
    }
    assert_eq!(*program.heard.borrow(), Vec::<String>::new());
}

#[test]
fn a_long_list_of_keys_is_gone_through() {
    let program = orchard(busy_yard());
    let low = (80, 8);
    let first = program.after(low, &[KeyCode::Char('?')]);
    assert!(
        first.contains("turn on") && !first.contains("ctrl+c"),
        "{first}"
    );
    let end = program.after(low, &[KeyCode::Char('?'), KeyCode::End]);
    assert!(end.contains("ctrl+c") && !end.contains("turn on"), "{end}");
    for list in [&first, &end] {
        let last = list.lines().last();
        assert_eq!(last, Some(" up, down move   esc back"));
    }
    let up = program.after(low, &[KeyCode::Char('?'), KeyCode::End, KeyCode::PageUp]);
    assert!(!up.contains("ctrl+c"), "{up}");
}

/// The words of the list of all keys once `keys` were pressed on the page.
fn listed(sheet: Sheet, keys: &[KeyCode]) -> String {
    let keys = [keys, &[KeyCode::Char('?')]].concat();
    let shown = orchard(sheet).after(WIDE, &keys);
    let words = shown.split_whitespace().filter(|word| *word != "\u{2502}");
    words.collect::<Vec<_>>().join(" ")
}

#[test]
fn the_list_has_the_keys_nobody_named_too() {
    let wall = || Sheet {
        parts: vec![row("wall", "wall", &[], "")],
        tabs: vec![
            tab("here", "here", true),
            tab("there", "there", false),
            tab("all", "everything", false),
        ],
        ..Sheet::default()
    };
    let list = listed(wall(), &[]);
    for part in [
        "On this row enter choose On this page",
        "tab there",
        "shift+tab everything",
    ] {
        assert!(list.contains(part), "{part} is not in {list}");
    }
    let mut named = wall();
    named.keys.push(key("enter", "look"));
    let list = listed(named, &[]);
    assert!(
        list.contains("enter look") && !list.contains("choose"),
        "{list}"
    );
    let switch = Sheet {
        parts: vec![Part::Field(field("water", "Water", Kind::Switch, "off"))],
        ..Sheet::default()
    };
    let list = listed(switch, &[]);
    for part in [
        "space change",
        "left, right the one before or after",
        "enter, tab next field",
        "shift+tab field before",
    ] {
        assert!(list.contains(part), "{part} is not in {list}");
    }
    assert!(!list.contains("choose"), "{list}");
}

#[test]
fn tab_is_for_the_fields_where_the_cursor_is_on_one() {
    let sheet = Sheet {
        parts: vec![Part::Field(field("water", "Water", Kind::Switch, "off"))],
        tabs: vec![tab("here", "here", true), tab("there", "there", false)],
        ..Sheet::default()
    };
    let program = orchard(sheet.clone());
    assert_eq!(last_line(&program, &[]), " space change   esc leave");
    assert!(!listed(sheet, &[]).contains("tab there"));
}

#[test]
fn a_page_the_program_left_with_its_list_open_is_seen_again_without_it() {
    let told = RefCell::new(0);
    let program = Told::new([yard()])
        .with("trees", [trees()])
        .then(move |heard, asked| {
            if heard != "tell " {
                return;
            }
            *told.borrow_mut() += 1;
            match *told.borrow() {
                1 | 2 => asked.change(),
                3 => asked.send(Move::Go("trees".to_owned())),
                _ => {}
            }
        });
    let back = program.after(WIDE, &[KeyCode::Char('?'), KeyCode::Up, KeyCode::Esc]);
    assert_eq!(*program.left.borrow(), ["trees", ""], "{back}");
    assert!(
        back.contains("wall") && !back.contains("On this row"),
        "{back}"
    );
}

#[test]
fn a_question_mark_goes_where_the_user_types() {
    let program = orchard(Sheet {
        search: Some("search".to_owned()),
        parts: vec![Part::Field(field("name", "Name", Kind::Text, ""))],
        ..Sheet::default()
    });
    let typed = program.after(WIDE, &[KeyCode::Char('?')]);
    assert!(typed.contains("?_"), "{typed}");
    let program = orchard(busy_yard());
    let searched = program.after(WIDE, &[KeyCode::Char('/'), KeyCode::Char('?')]);
    assert!(searched.contains("/ ?_"), "{searched}");
}

#[test]
fn nothing_is_pasted_into_a_field_behind_the_list_of_keys() {
    let mut open = Open::new(String::new());
    open.tell(yard());
    let Event::Key(asks) = press(KeyCode::Char('?')) else {
        unreachable!("a key is pressed");
    };
    handle(&asks, &mut open);
    open.tell(Sheet {
        parts: vec![Part::Field(field("code", "Code", Kind::Secret, ""))],
        ..Sheet::default()
    });
    open.paste("s3cret");
    let draft = open.draft.expect("the cursor is on the field");
    assert_eq!(draft.editing.buffer, "");
}

#[test]
fn the_last_line_offers_the_search_only_where_its_key_is_not_typed_into_a_field() {
    let program = orchard(Sheet {
        search: Some("search".to_owned()),
        parts: vec![
            Part::Field(field("name", "Name", Kind::Text, "")),
            Part::Field(field("water", "Water", Kind::Switch, "off")),
        ],
        ..Sheet::default()
    });
    assert_eq!(last_line(&program, &[]), " esc leave");
    assert_eq!(
        last_line(&program, &[KeyCode::Down]),
        " space change   / search   esc leave"
    );
}

#[test]
fn a_key_of_a_row_is_heard_there_alone_and_goes_before_what_every_page_does_with_it() {
    let program = orchard(yard());
    let pressed = [
        KeyCode::Char('d'),
        KeyCode::Char('j'),
        KeyCode::Enter,
        KeyCode::Char('c'),
        KeyCode::Down,
        KeyCode::Char('d'),
        KeyCode::Enter,
    ];
    program.after(WIDE, &pressed);
    assert_eq!(
        *program.heard.borrow(),
        ["tap:d", "tap:j", "tap:enter", "tap:c", "wall:enter"]
    );
}

#[test]
fn a_key_of_a_row_out_of_sight_only_brings_the_row_back() {
    let long = Part::Text {
        text: "grass\n".repeat(60),
        role: Role::Text,
    };
    let program = orchard(Sheet {
        parts: vec![keyed("tap", &[("d", "shut")]), long],
        keys: vec![key("d", "shut all"), key("enter", "open"), key("c", "look")],
        ..Sheet::default()
    });
    let away = [KeyCode::PageDown, KeyCode::PageDown];
    let gone = program.after(WIDE, &away);
    assert!(!gone.contains("tap"), "{gone}");
    assert_eq!(last_line(&program, &away), " c look   esc leave");
    let pressed = [&away[..], &[KeyCode::Char('d')]].concat();
    let back = program.after(WIDE, &pressed);
    assert!(back.contains("\u{203a} tap"), "{back}");
    let shown = " d shut   enter open   c look   esc leave";
    assert_eq!(last_line(&program, &pressed), shown);
    assert_eq!(last_line(&program, &[]), shown, "in the first picture too");
    assert_eq!(*program.heard.borrow(), Vec::<String>::new());
    program.after(WIDE, &[&pressed[..], &[KeyCode::Char('d')]].concat());
    assert_eq!(*program.heard.borrow(), ["tap:d"]);
}

#[test]
fn a_bar_is_full_only_when_all_of_it_is_and_empty_only_when_nothing_is() {
    let shown = |thousandths: u32| {
        let sheet = Sheet {
            parts: vec![bar("Well", Some(thousandths), "")],
            ..Sheet::default()
        };
        let drawn = Told::new([sheet]).after(WIDE, &[]);
        let before = drawn.split('%').next().expect("a share");
        let percent = before.rsplit([' ', '\u{2588}', '\u{2591}']).next();
        (
            drawn.matches('\u{2588}').count(),
            percent.unwrap_or_default().to_owned(),
        )
    };
    let expected = [
        (0, 0, "0"),
        (1, 1, "1"),
        (510, 10, "51"),
        (999, 19, "99"),
        (1000, 20, "100"),
    ];
    for (thousandths, blocks, percent) in expected {
        assert_eq!(
            shown(thousandths),
            (blocks, percent.to_owned()),
            "{thousandths}"
        );
    }
}

#[test]
fn a_secret_whose_field_becomes_another_kind_is_not_shown() {
    let only = |kind| Sheet {
        parts: vec![Part::Field(field("code", "Code", kind, ""))],
        ..Sheet::default()
    };
    let mut open = Open::new(String::new());
    open.tell(only(Kind::Secret));
    open.paste("s3cret");
    open.tell(only(Kind::Text));
    let draft = open.draft.expect("the cursor is on the field");
    assert_eq!(draft.editing.buffer, "");
}

#[test]
fn what_is_typed_and_why_it_is_wrong_are_in_sight() {
    let lines: Vec<String> = (1..=40).map(|line| format!("line {line}")).collect();
    let mut count = field("count", "Trees", Kind::Number, "");
    count.problem = "The field has room for 10.".to_owned();
    let text = Part::Text {
        text: lines.join("\n"),
        role: Role::Text,
    };
    let program = Told::new([Sheet {
        parts: vec![text, Part::Field(count)],
        ..Sheet::default()
    }]);
    assert!(!program.after(WIDE, &[]).contains("Trees"));
    let typed = program.after(WIDE, &[KeyCode::Char('7')]);
    assert!(
        typed.contains("7_") && typed.contains("room for 10."),
        "{typed}"
    );
}

fn put(column: usize, line: usize, text: &str, role: Role, background: Role) -> Put {
    Put {
        column,
        line,
        text: text.to_owned(),
        role,
        background,
        is_bold: false,
    }
}

fn with_an_area() -> Sheet {
    Sheet {
        parts: vec![
            thing_named("above"),
            Part::Area(Area {
                id: "map".to_owned(),
                lines: 4,
            }),
            thing_named("below"),
        ],
        ..Sheet::default()
    }
}

#[test]
fn an_area_is_drawn_by_the_program_cell_by_cell_and_nothing_gets_out_of_it() {
    let drawing = vec![
        put(0, 0, "\u{2588}", Role::SuccessText, Role::Background),
        put(3, 1, "a tree", Role::Text, Role::Selection),
        put(5, 1, "T", Role::DangerText, Role::Background),
        put(
            70,
            2,
            "\u{65e5}\u{672c}\u{8a9e} cut at the edge",
            Role::Text,
            Role::Background,
        ),
        put(0, 4, "below it", Role::Text, Role::Background),
        put(500, 0, "beside it", Role::Text, Role::Background),
    ];
    let program = Told::new([with_an_area()]).drawing(drawing);
    let (terminal, _) = program.walk(WIDE, Vec::new(), &painter(ColourDepth::Ansi16));
    let drawn = support::told::drawn(&terminal);
    let lines: Vec<&str> = drawn.lines().collect();
    let first = lines
        .iter()
        .position(|line| line.contains('\u{2588}'))
        .expect("it is drawn");
    assert!(lines[first].starts_with("\u{2502}  \u{2588}"), "{drawn}");
    assert!(lines[first + 1].contains("     a Tree"), "{drawn}");
    assert!(
        lines[first + 2].contains('\u{65e5}') && !lines[first + 2].contains("edge"),
        "{drawn}"
    );
    assert!(
        lines[first + 4].contains("below") && !drawn.contains("below it"),
        "{drawn}"
    );
    assert!(
        !drawn.contains("beside it") && lines[first + 2].ends_with('\u{2502}'),
        "{drawn}"
    );
    let cells = &terminal.backend().buffer().content;
    let danger = cells
        .iter()
        .find(|cell| cell.symbol() == "T")
        .expect("the T");
    assert_eq!(danger.fg, ratatui::style::Color::Red);
    assert_eq!(*program.drew.borrow(), ["map 74x4"]);
}

#[test]
fn an_area_without_a_column_is_not_asked_for() {
    let program = Told::new([with_an_area()]);
    program.after((6, 24), &[]);
    assert_eq!(*program.drew.borrow(), Vec::<String>::new());
    program.after((7, 24), &[]);
    assert_eq!(*program.drew.borrow(), ["map 1x4"]);
}

#[test]
fn an_area_nobody_draws_in_has_the_page_s_background_and_a_later_text_is_drawn_over_a_wide_one() {
    let colour = RoleColour {
        rgb: Rgb::new(1, 2, 3),
        sixteen: ratatui::style::Color::Blue,
    };
    let themed = Painter {
        theme: Theme::new(Scheme::Dark, [[colour; Role::ALL.len()]; 2]),
        depth: ColourDepth::TrueColour,
    };
    let drawing = vec![
        put(0, 1, "\u{65e5}\u{672c}", Role::Text, Role::Background),
        put(1, 1, "x", Role::Text, Role::Background),
    ];
    let program = Told::new([with_an_area()]).drawing(drawing);
    let (terminal, _) = program.walk(WIDE, Vec::new(), &themed);
    let cells = &terminal.backend().buffer().content;
    let ours = ratatui::style::Color::Rgb(1, 2, 3);
    assert!(
        cells.iter().all(|cell| cell.bg == ours),
        "a cell has another background"
    );
    let drawn = support::told::drawn(&terminal);
    assert!(
        drawn.contains("   x\u{672c}") && !drawn.contains('\u{65e5}'),
        "{drawn}"
    );
}

#[test]
fn an_area_is_drawn_again_only_when_the_page_is_told_anew() {
    let program = Told::new([with_an_area()]);
    program.after(NARROW, &[KeyCode::Down, KeyCode::Up]);
    assert_eq!(*program.drew.borrow(), ["map 44x4"]);
    program.after(NARROW, &[KeyCode::Enter]);
    assert_eq!(program.drew.borrow().len(), 3);
}
