//! What an author of a library checks of it: that it says of itself what it is, and that its structs lie in memory as
//! its text says.

mod support;

use std::ffi::OsString;
use std::mem::{offset_of, size_of};
use std::path::Path;

use support::described::{
    Described, MALFORMED, REFUSED, Struct, built_library, crate_folder, layout, native_folder,
    weivel_library, weivel_tool,
};
use terminal_pages::contract::table::{
    Area, Bar, Cell, Choice, Colour, Column, Ending, Field, Key, Options, Pages, Program, Put,
    Refusal, Row, Writer,
};

#[test]
fn the_library_and_what_it_says_of_itself_agree() {
    let declaration = crate_folder().join("library.json");
    let (is_right, printed) = weivel_library(&[Path::new("check"), &declaration, &built_library()]);
    assert!(is_right, "{printed}");
}

/// The lines of a definition of a text, up to the next one.
fn definition<'a>(text: &'a str, name: &str) -> Vec<&'a str> {
    let begins = format!("definition {name} ");
    text.lines()
        .skip_while(|line| !line.starts_with(&begins))
        .enumerate()
        .take_while(|(at, line)| {
            *at == 0 || !(line.starts_with("definition ") || line.starts_with("end "))
        })
        .map(|(_, line)| line)
        .collect()
}

#[test]
fn a_library_of_somebody_else_takes_the_writer_in_a_struct_of_its_own() {
    let described = Path::new(env!("CARGO_TARGET_TMPDIR")).join("beehive.contracts");
    let headers = [
        native_folder()
            .join("include")
            .join("terminal")
            .join("pages.h"),
        crate_folder().join("tests/beehive/include/beehive/pages.h"),
    ];
    let mut arguments: Vec<OsString> = ["--text"].map(OsString::from).to_vec();
    arguments.push(described.clone().into());
    arguments.extend(
        [
            ["--contract", "beehive.pages.0"],
            ["--definition", "beehive_pages"],
            ["--answered-by", "beehive_pages_table"],
            ["--status", "weivel_status"],
            ["--refusal", "spisor_refusal"],
        ]
        .concat()
        .into_iter()
        .map(OsString::from),
    );
    arguments.extend(headers.map(OsString::from));
    let (is_described, printed) = weivel_tool("weivel-describe", &arguments);
    assert!(is_described, "{printed}");
    let (is_read, printed) = weivel_library(&[Path::new("layout"), &described]);
    assert!(is_read, "{printed}");
    assert!(
        printed.contains("member beehive_open_argument writer definition 8 8\n"),
        "{printed}"
    );
    let theirs = std::fs::read_to_string(&described)
        .unwrap()
        .replace('\r', "");
    let ours = include_str!("../library.contracts").replace('\r', "");
    for name in ["terminal_writer", "terminal_program"] {
        assert_eq!(definition(&theirs, name), definition(&ours, name));
        assert!(definition(&ours, name).len() > 1);
    }
}

/// Programs in C build against the header that library makes from its copy, so a change here has to arrive there too.
#[test]
fn the_text_is_the_one_the_pinned_library_offers() {
    let pinned = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../siblings/library/include/terminal/pages.contracts");
    let theirs = std::fs::read_to_string(&pinned)
        .unwrap_or_else(|error| panic!("{} could not be read: {error}", pinned.display()));
    let ours = include_str!("../library.contracts");
    assert_eq!(ours.replace('\r', ""), theirs.replace('\r', ""));
}

#[test]
fn every_member_lies_where_the_text_says() {
    let mut ours = String::new();
    macro_rules! print_struct {
        ($type:ty, $name:literal, [$($member:ident)*], [$($operation:ident)*]) => {
            ours += &format!("struct {} {}\n", $name, size_of::<$type>());
            $(ours += &format!("member {} {} {}\n", $name, stringify!($member), offset_of!($type, $member));)*
            $(ours += &format!("operation {} {} {}\n", $name, stringify!($operation), offset_of!($type, $operation));)*
        };
    }
    print_struct!(Options, "terminal_options", [size name page scheme colours colour_count], []);
    print_struct!(Colour, "terminal_colour", [role scheme colour sixteen], []);
    print_struct!(Refusal, "spisor_refusal", [size detail fix storage], []);
    print_struct!(Ending, "terminal_ending", [size reason code signal], []);
    print_struct!(Column, "terminal_column", [size label align cut rank], []);
    print_struct!(Row, "terminal_row", [size id label cells cell_count about keys key_count], []);
    print_struct!(Key, "terminal_key", [key label], []);
    print_struct!(Cell, "terminal_cell", [text role], []);
    print_struct!(Bar, "terminal_bar", [size label is_known thousandths role detail], []);
    print_struct!(Field, "terminal_field",
        [size id label kind value is_held choices choice_count help problem], []);
    print_struct!(Choice, "terminal_choice", [value label], []);
    print_struct!(Area, "terminal_area", [size id lines], []);
    print_struct!(Put, "terminal_put", [size column line text role background is_bold], []);
    print_struct!(Pages, "terminal_pages", [size context],
        [open run leave close release_refusal]);
    print_struct!(Writer, "terminal_writer", [size context],
        [changed go back hand_over await_key title text heading column row bar field area put tab search status key stand]);
    print_struct!(Program, "terminal_program", [size context], [tell chosen filled left draw]);

    let texts: String = layout()
        .lines()
        .filter_map(|line| {
            let words: Vec<&str> = line.split(' ').collect();
            match words.as_slice() {
                ["struct", name, size, _] => Some(format!("struct {name} {size}\n")),
                ["member", owner, name, _, offset, _] => {
                    Some(format!("member {owner} {name} {offset}\n"))
                }
                ["operation", ..] => Some(format!("{line}\n")),
                _ => None,
            }
        })
        .collect();
    let in_order = |text: &str| {
        let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
        lines.sort_unstable();
        lines
    };
    assert_eq!(in_order(&ours), in_order(&texts));
}

unsafe extern "C" fn says_nothing(_: usize, _: usize) -> u32 {
    0
}

unsafe extern "C" fn hears_nothing(_: usize, _: usize, _: usize, _: usize) -> u32 {
    0
}

fn silent_program(described: &Described) -> Struct<'_> {
    let mut program = described.new_struct("terminal_program");
    described.set_function(&mut program, "tell", says_nothing as *const _);
    described.set_function(&mut program, "chosen", hears_nothing as *const _);
    described.set_function(&mut program, "filled", hears_nothing as *const _);
    described.set_function(&mut program, "left", says_nothing as *const _);
    described.set_function(&mut program, "draw", draws_nothing as *const _);
    program
}

unsafe extern "C" fn draws_nothing(_: usize, _: usize, _: usize, _: u32, _: u32) -> u32 {
    0
}

/// `open` under the test's own harness, where standard output is no terminal, or with something wrong.
fn open(described: &Described, options: usize, program: usize, refusal: usize) -> (u32, usize) {
    let (mut terminal, mut writer) = (usize::MAX, usize::MAX);
    let status = described.call(
        "open",
        &[
            ("options", options),
            ("program", program),
            ("terminal", &raw mut terminal as usize),
            ("writer", &raw mut writer as usize),
            ("refusal", refusal),
        ],
    );
    assert_eq!(terminal, writer, "both are answered or none");
    (status, terminal)
}

#[test]
fn a_caller_s_struct_is_filled_and_released_only_as_far_as_its_size_says() {
    let described = Described::load();
    let mut options = described.new_struct("terminal_options");
    options.set_text("name", "Orchard");
    options.set("scheme", 9);
    let mut program = silent_program(&described);
    let first = described.first_shape("spisor_refusal", "storage");
    for size in [first, first + 16] {
        let mut refusal = described.struct_of("spisor_refusal", size);
        let (status, terminal) = open(
            &described,
            options.address(),
            program.address(),
            refusal.address(),
        );
        assert_eq!((status, terminal), (REFUSED, 0));
        assert!(refusal.text("detail").contains("the scheme 9"));
        assert!(!refusal.text("fix").is_empty());
        assert!(refusal.is_untouched_behind(size));
        let detail = refusal.get("detail");
        let again = open(
            &described,
            options.address(),
            program.address(),
            refusal.address(),
        );
        assert_eq!(again.0, MALFORMED, "a refusal still held is left alone");
        assert_eq!(refusal.get("detail"), detail);
        for _ in 0..2 {
            described.call("release_refusal", &[("refusal", refusal.address())]);
            assert_eq!(refusal.get("size"), size, "the size stays the caller's");
            assert_eq!(refusal.get("detail"), 0);
            assert_eq!(refusal.get("storage"), 0);
            assert!(refusal.is_untouched_behind(size));
        }
    }
    let mut small = described.struct_of("spisor_refusal", first - 8);
    let (status, _) = open(
        &described,
        options.address(),
        program.address(),
        small.address(),
    );
    assert_eq!(status, MALFORMED);
    assert_eq!(small.get("detail"), 0);
    described.call("release_refusal", &[("refusal", 0)]);
}

#[test]
fn what_is_handed_in_below_its_first_shape_or_without_what_it_needs_is_malformed() {
    let described = Described::load();
    let first = described.first_shape("terminal_options", "colour_count");
    let mut program = described.new_struct("terminal_program");
    described.set_function(&mut program, "tell", says_nothing as *const _);
    let mut small = described.struct_of("terminal_options", first - 8);
    small.set_text("name", "Orchard");
    let mut whole = described.struct_of("terminal_options", first);
    whole.set_text("name", "Orchard");
    let status = |options: usize, program: usize| open(&described, options, program, 0).0;
    assert_eq!(status(small.address(), program.address()), MALFORMED);
    assert_eq!(status(whole.address(), 0), MALFORMED);
    assert_eq!(status(0, program.address()), MALFORMED);
    assert_eq!(
        status(whole.address(), program.address()),
        MALFORMED,
        "a program that cannot be told what was chosen"
    );
    let mut program = silent_program(&described);
    assert_eq!(
        status(whole.address(), program.address()),
        REFUSED,
        "no terminal is there under a test"
    );
    for operation in described.not_called() {
        let Some(parameters) = described.parameters(&operation) else {
            continue;
        };
        let nothing: Vec<(String, usize)> =
            parameters.iter().map(|name| (name.clone(), 0)).collect();
        let nothing: Vec<(&str, usize)> = nothing
            .iter()
            .map(|(name, value)| (name.as_str(), *value))
            .collect();
        let status = described.call(&operation, &nothing);
        if !["close", "release_refusal"].contains(&operation.as_str()) {
            assert_eq!(status, MALFORMED, "{operation}");
        }
    }
}

#[test]
fn a_theme_is_whole_or_refused_saying_what_is_missing() {
    let described = Described::load();
    let mut program = silent_program(&described);
    let dark = 2;
    let mut colours: Vec<[u32; 4]> = (0..9).map(|role| [role, dark, 0x0010_2030, 7]).collect();
    let mut refused_with = |colours: &[[u32; 4]], scheme: usize| {
        let mut options = described.new_struct("terminal_options");
        options.set_text("name", "Orchard");
        options.set("scheme", scheme);
        options.set("colours", colours.as_ptr() as usize);
        options.set("colour_count", colours.len());
        let mut refusal = described.new_struct("spisor_refusal");
        let (status, _) = open(
            &described,
            options.address(),
            program.address(),
            refusal.address(),
        );
        assert_eq!(status, REFUSED);
        let detail = refusal.text("detail");
        described.call("release_refusal", &[("refusal", refusal.address())]);
        detail
    };
    assert!(refused_with(&colours, dark as usize).contains("needs a terminal"));
    assert!(refused_with(&colours, 0).contains("no colour for text in Light"));
    colours[3][0] = 2;
    assert!(
        refused_with(&colours, 2).contains("the theme's colour 3 is the second for accent-text")
    );
    colours[3] = [3, dark, 0x0100_0000, 7];
    assert!(refused_with(&colours, 2).contains("no colour of three bytes"));
    colours[3] = [3, dark, 0, 16];
    assert!(refused_with(&colours, 2).contains("16 colours"));
}
