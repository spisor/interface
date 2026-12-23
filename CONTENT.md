## What this is

spisor's interface: one Rust program, `spisor-interface`, that draws `runtime`'s `ui` service, in a terminal and in a
window, from one model. It is an interface item in the catalog like any other, started by `spisor-host ui` with the
command line every interface item accepts, `ui <runtime library> [<loader>] [--window] [--screen <screen>]`, and it reads every fact
through `runtime`, which it loads through `weivel-rust` from the path it is given. Running it needs only the binary
and the `weivel_core` and `weivel_standard` shared libraries beside it.

The `ui` word reads the session C answers for the loader it is given (or spisor-host's own) and draws it in the
terminal, refusing when its output is no terminal, or with `--window` in a window. For spisor-host itself it shows the
navigation, a plugin's settings, an action and the Plugins screen.

**A loader's home** is a list of pages, each opened over the one before and left by Esc: Start, Providers, Accounts,
Models, Settings and Leave, and beneath them each plugin that cannot start, with why and what to do. `--screen` opens on
`providers`, `accounts`, `models` or `settings`. `src/pages.rs` decides what each page says for both renderers, and names
no plugin and no application: the application's name, what its providers provide and where its models are mapped come
with the session, and what can be done with an account comes from what the plugin's manifest declares of its actions
(the library's CONTENT.md has the members).

- **Start** ends the interface with exit code 90, on which spisor-host starts the application in the same terminal. A
  window has none to hand over, so it offers no start.
- Each provider that lists its items is asked on a thread of its own when the home opens, after each action and on `r`,
  and one that answers nothing for 20 seconds is stopped and said to be silent, while everything else stays usable. A page
  says only what the provider told: a key it saved is "key saved" and never "works".
- An action with a `confirm` asks first and stands on No. A secret is masked at one length, kept in no history, and in no
  Debug output.
- **Models** shows the chain chosen for each model the application asks for, "then" between a target and the one tried
  after it, and writes the front door's setting whole, slots it does not show kept.

A text too long for the window is wrapped, or cut with a mark that says so, and below 56 columns what stands beside a row
stands beneath it.

Running an action asks `runtime`'s child start for it on a worker thread, with a cancel,
and shows the result or the failure C answers. The user's cancel, a quit and a terminal's signal (SIGHUP, SIGINT,
SIGQUIT or SIGTERM; a console's Ctrl+C, Ctrl+Break or close) each request it, and the interface ends only once every
running action was stopped: a POSIX action leads a process group of its own, so the signal never reaches it. The
component enum is generated at build time from `runtime`'s `ui.h` at the commit `repo.json` pins, and every renderer
matches it without a wildcard, so a component C adds fails the build until it is drawn. Every colour comes from one token file, `theme/tokens.json`, through a role, in
truecolour, the 256 or the 16 colour palette, or none at all when the session C answers says `NO_COLOR` asks for none.

## What it is not

It decides nothing C can answer and starts no child process but the user's browser, for the address a sign-in names: every decision, every child start and every file it
shows is `runtime`'s. It reads no manifest and no settings file. It is not the only interface: another renderer
replaces it by being chosen in spisor-host's settings.

## Building and testing

`rust-toolchain.toml` pins the toolchain, which rustup acquires on the first `cargo` call, so rustup, CMake 3.19 or
later and a C compiler are the prerequisites. `repo.json` pins `weivel/rust`, `spisor/library` and the library's own
siblings by commit, read from `siblings/rust`, `siblings/library` and `siblings/library/siblings/<name>`; CI checks
them out there, and locally each is a clone of, or a link to, a checkout at the pinned commit. Cargo builds
`weivel-rust` from `siblings/rust`, so the commit `repo.json` pins is the one compiled, and the `install_pins` test runs
the library's `cmake/check_install_pins.cmake` over these pins, the one check every install answers to.

With `CARGO_TARGET_DIR=build/cargo`, `cargo run -p native` builds the library's `runtime`, `runtime-testing` and action
fixture and the core and standard they link, in Release, into `build/native`, and `cargo test --workspace --locked` then runs every
test. `cargo test --profile smallest --test size` prints the size of the binary an interface item ships.
