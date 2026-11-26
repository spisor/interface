## What this is

spisor's interface: one Rust program, `spisor-interface`, that draws `runtime`'s `ui` service, in a terminal and in a
window, from one model. It is an interface item in the catalog like any other, started by `spisor-host ui` with the
command line every interface item accepts, `ui <runtime library> [<loader>] [--window]`, and it reads every fact
through `runtime`, which it loads through `weivel-rust` from the path it is given. Running it needs only the binary
and the `weivel_core` and `weivel_standard` shared libraries beside it.

Today the `ui` word binds `runtime`'s `ui` service, asks it for the navigation and says there is nothing to draw yet.
The component enum is generated at build time from `runtime`'s `ui.h` at the commit `repo.json` pins, so a component
C adds reaches the program at its next build.

## What it is not

It decides nothing C can answer and starts no child process: every decision, every child start and every file it
shows is `runtime`'s. It reads no manifest and no settings file. It is not the only interface: another renderer
replaces it by being chosen in spisor-host's settings.

## Building and testing

`rust-toolchain.toml` pins the toolchain, which rustup acquires on the first `cargo` call, so rustup, CMake 3.19 or
later and a C compiler are the prerequisites. `repo.json` pins `weivel/rust`, `spisor/library` and the library's own
siblings by commit, read from `siblings/rust`, `siblings/library` and `siblings/library/siblings/<name>`; CI checks
them out there, and locally each is a clone of, or a link to, a checkout at the pinned commit.

With `CARGO_TARGET_DIR=build/cargo`, `cargo run -p native` builds the library's `runtime` and `runtime-testing` and
the core and standard it links, in Release, into `build/native`, and `cargo test --workspace --locked` then runs every
test. `cargo test --profile smallest --test size` prints the size of the binary an interface item ships.
