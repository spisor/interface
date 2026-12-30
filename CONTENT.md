## What this is

spisor's interface: one Rust program, `spisor-interface`, that draws `runtime`'s `ui` service in a
terminal. It is an interface item in the catalog like any other, started by `spisor-host ui` with the
command line every interface item accepts, `ui <runtime library> [<loader>] [--screen <screen>]`, and it reads every fact
through `runtime`, which it loads through `weivel-rust` from the path it is given. Running it needs only the binary
and the `weivel_core` and `weivel_standard` shared libraries beside it.

The `ui` word reads the session C answers for the loader it is given (or spisor-host's own) and draws it in the
terminal, refusing when its output is no terminal. For spisor-host itself it shows the
navigation, a plugin's settings, an action and the Plugins screen.

**A loader's home** is a list of pages, each opened over the one before and left by Esc: Start, Providers, Accounts,
Models, Settings and Leave, and beneath them each plugin that cannot start, with why and what to do. `--screen` opens on
`providers`, `accounts`, `models` or `settings`. `src/pages.rs` decides what each page says, and names
no plugin and no application: the application's name, what its providers provide and where its models are mapped come
with the session, and what can be done with an account comes from what the plugin's manifest declares of its actions
(the library's CONTENT.md has the members).

- **Start** ends the interface with exit code 90, on which spisor-host starts the application in the same terminal.
- Each provider that lists its items is asked on a thread of its own when the home opens, after each action and on `r`,
  and one that answers nothing for 20 seconds is stopped and said to be silent, while everything else stays usable. A page
  says only what the provider told: a key it saved is "key saved" and never "works". What a run's answer has as
  `said` stands beside its "done".
- An action with a `confirm` asks first and stands on No, and so does every change of what a plugin may reach, by the
  very address C answers (`action_reach`), which the run is handed as agreed to. A secret is masked at one length, kept in
  no history, and in no Debug output.
- "+ Add a provider" shows first what plugins have ready to pick, as `actions.<action>.ready` and the catalog give it, that of
  plugins that are not on yet too, and starts no process for it. Picking one tells its notes and asks for what it leaves
  open; nothing runs before the form is sent. A plugin that is not on is installed or switched on first, once the user
  agreed.
- Choices an action's answer offers are a page of their own, the marked ones taken to begin with. Typing shows those with
  that part in their name. An address the user agreed to is not asked about again when the action runs once more with what
  its question was answered with; another address is.
- A provider is switched off and on on its own page, for this loader alone. Before it goes, and before an item is taken
  out, the page says who answers what it answered (`src/model/answering.rs`, which decides that as routing does). The
  models of an item that is gone leave the map with it, also when its action was stopped halfway, which is then said.
- While no model is chosen the application's own login answers, whichever providers are on. The home and Models say so and
  how to choose one, and before the last chosen model goes the page says that the login answers then. An application whose
  own login a map cannot name has nobody to answer it then.
- The home and Models say when a request has nobody to answer it: once a model is chosen, the login answers only where it is
  chosen. A chosen model that is gone is followed by the next one of its own chain alone, never by one that is called like
  what is asked for; what nobody chose a model for is answered by the default, else by the first chain chosen. Settings of the
  front door that cannot be read are said too, and never shown as no choice.
- Chosen models that are missing are told from none, where the front door declares the setting of its map `remembered`: the home
  and Models then say that nothing is sent, and the user chooses again or picks the entry that has their own login answer.
- **Models** shows the chain chosen for each model the application asks for, "then" between a target and the one tried
  after it, and writes the front door's setting whole, slots it does not show kept. It says when two of a chain are
  served by one item, which a limit stops together. An application whose front door maps no models has no such page, and
  `--screen models` says why.
- A plugin's settings that its manifest calls `advanced` stand below the others.

**A paste is one text on every page** and goes into a field alone, as one line: line breaks at its end are dropped, one
within is refused. A Windows console records a pasted key just as a typed one, so there `terminal/src/console.rs` asks it to
mark its pastes and to write every key out as its whole record, which `terminal/src/records.rs` reads: keys that queued up
while a page was busy stay keys, and a paste is never taken for keys. A console is read as it is
until it says that it can do that, and there `terminal/src/paste.rs` still takes keys that come sooner after each other than
a hand types them as one paste. What
still comes when the interface is left is dropped, so no part of it reaches the shell. Control with Alt is a character,
since that is how a Windows console tells of AltGr.

A text too long for the window is wrapped, or cut with a mark that says so, and below 56 columns what stands beside a row
stands beneath it.

Running an action asks `runtime`'s child start for it on a worker thread, with a cancel,
and shows the result or the failure C answers. The user's cancel, a quit and a terminal's signal (SIGHUP, SIGINT,
SIGQUIT or SIGTERM; a console's Ctrl+C, Ctrl+Break or close) each request it, and the interface ends only once every
running action was stopped: a POSIX action leads a process group of its own, so the signal never reaches it. The
component enum is generated at build time from `runtime`'s `ui.h` at the commit `repo.json` pins, and the drawing
matches it without a wildcard, so a component C adds fails the build until it is drawn. Every colour comes from one token file, `theme/tokens.json`, through a role, in
truecolour, the 256 or the 16 colour palette, or none at all when the session C answers says `NO_COLOR` asks for none.

**The terminal library** is a crate of its own in `terminal/`, and knows nothing of spisor. It draws pages for a program in
any language, as a shared library whose contract `terminal.pages.0` the pinned library offers in
`include/terminal/pages.contracts`; what each operation does is in `terminal/CONTRACT.md`. This program is built from the
same crate in Rust: rows, frame, wrapping, typing, paste, colours by role, signals and putting the terminal back are the library's, while the pages, the model and the
token file are this program's. The library is built with `--profile smallest-library`, since a panic must end in a refusal
there and not end the program. `terminal/library.json` states the `libraryForm` the pinned library knows, without which a
catalog leaves the library out.

## What it is not

It decides nothing C can answer and starts no child process but the user's browser, for the address a sign-in names: every decision, every child start and every file it
shows is `runtime`'s. It reads no manifest and no settings file. It is not the only interface: another one
replaces it by being chosen in spisor-host's settings.

## Building and testing

`rust-toolchain.toml` pins the toolchain, which rustup acquires on the first `cargo` call, so rustup, CMake 3.19 or
later and a C compiler are the prerequisites. `repo.json` pins `weivel/rust`, `spisor/library` and the library's own
siblings by commit, read from `siblings/rust`, `siblings/library` and `siblings/library/siblings/<name>`; CI checks
them out there, and locally each is a clone of, or a link to, a checkout at the pinned commit. Cargo builds
`weivel-rust` from `siblings/rust`, so the commit `repo.json` pins is the one compiled, and the `install_pins` test runs
the library's `cmake/check_install_pins.cmake` over these pins, the one check every install answers to.

With `CARGO_TARGET_DIR=build/cargo`, `cargo run -p native` builds the library's `runtime`, `runtime-testing`, action
fixture and `spisor-host` and the core and standard they link, in Release, into `build/native`, beside weivel's tool for the authors of
libraries, which it fetches at the commit it names, and `cargo test --workspace --locked` then runs every
test. `cargo test --profile smallest --test size` prints the size of the binary an interface item ships and of the terminal
library. Its tests run the finished library in a pseudo terminal, called through what it says of itself.
