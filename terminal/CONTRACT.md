# The contract `terminal.pages.0`

What a program in any language calls to have pages in a terminal. `library.contracts` holds every operation and struct
with its kinds, and the library carries that text inside. This page says what they do, which the text has no words for.
The id ends in `.0`: the contract is unstable and may still break. Once two programs draw all their pages with it, it is
frozen as revision 1 of `terminal.pages`.

`weivel-library header library.contracts` writes a C header, `weivel-library layout library.contracts` every offset.

## How it goes

1. `open` takes the program's name, its colours and its first page, and answers what every later call is given.
2. `run` takes the terminal and draws until the pages end. It blocks, and says why they ended.
3. The page is a table the program hands in. `tell` is asked what stands on the page and answers by calling `title`,
   `text`, `row` and `key`. `chosen` is told what the user chose.
4. `close` gives everything back. The page and what its `context` points at must live until then.

## Rules for every call

- **Threads.** `run` is called on the thread that called `open`, and refuses another. Every call into the program comes
  on that thread, inside `run`. `changed` and `leave` may be called from any thread.
- **`close` comes last.** No other call but `run` may be running when it begins or be made after it, so a program ends its workers
  first. What `open` answered is gone afterwards.
- **Who frees.** Everything handed in is copied before the call returns. The only thing answered that is to be released
  is a refusal, by `release_refusal`.
- **Structs that begin with `size`.** The caller sets it to the size it was built with. Only the bytes it covers are read
  or written. One below the first shape is malformed.
- **Texts** are UTF-8 and end with a NUL. Other bytes are shown as unknown characters, but refused in an `id`, which comes back unchanged. Control characters become spaces,
  so no text can command the terminal; only `text` keeps its line breaks.
- **Statuses** are weivel's: 0 done, 2 called wrongly, 3 refused, with a refusal where the operation takes one.
- **A panic** inside becomes status 3. The terminal is put back at once, `run` refuses with what happened, and nothing but
  `close` does anything afterwards.
- **The way out is `run`'s own.** A program that calls `exit` inside a page, or lets an exception of its own pass through
  the library, leaves the terminal as it is then.

## The operations

| Operation | What it does |
|---|---|
| `open` | refuses when standard output is no terminal, or when the theme is not whole |
| `run` | draws the frame with the program's name first, then asks the page. Afterwards the terminal is as it was, so `run` may be called again |
| `changed` | has the page asked again. A program calls it when slow work of its own is done |
| `leave` | ends `run`, which answers the `code` given here. Outside a `run` it does nothing, and a signal goes before it |
| `title` | what stands behind the program's name, and `beside` at the right edge where there is room |
| `text` | a paragraph in a role for text, broken between words |
| `row` | a line with a `label` and a `detail` in a role. With an `id` it can be chosen, and the id is given back; without one it only tells. No two rows share an id |
| `key` | a key the page takes, and what it does, shown in the last line in the order given |
| `close` | ends a `run` that is still going on another thread, and returns once the program is called no more. Inside a page it ends the `run` it is in |

`title`, `text`, `row` and `key` do something only inside `tell`. What is wrong with them is also what `run` refuses with,
so a page need not look at each answer. `tell` and `chosen` answer 0. Any other answer ends `run` with a refusal: what
went wrong for the user is said on the page.

**`tell` and `chosen` return at once.** Nothing is drawn while they run. Slow work belongs on a thread of the program's own:
the page says that it runs, and is told anew after `changed`.

## Keys

A key is one character that can be seen, or `enter`, `esc`, `tab`, `space`, `delete` or `backspace`. `chosen` gets the row the
cursor is on, empty where none can be chosen, and the key's name.

Enter on a row is always told to the page. Esc leaves, unless the page takes it. Ctrl+C always leaves. Up, Down, Page Up,
Page Down, Home, End, `j` and `k` move the cursor, unless the page takes the letter. The cursor stays on its row by the id when
the page changes. A paste does nothing.

Where no row is left that way, the same keys scroll the page, so a page of text alone is read to its end. While the
cursor's row is out of sight, a key of the page is told with an empty row, and Enter only brings the row back.

## Colours

A role says what a colour is for. A theme gives each role one colour for each scheme, `colour` as `0xRRGGBB` and `sixteen` as the
number, 0 to 15, of the terminal's own colour that stands for it where there are no more. A theme is whole or not given:
with a scheme forced only that one is needed. Without a theme the terminal's own colours are used.

`terminal_scheme` 0 follows the terminal. How many colours it shows, and whether the user wants none (`NO_COLOR`), is
found out here.

## Signals

While `run` runs, SIGHUP, SIGINT, SIGQUIT, SIGTERM and a console's events end it with `TERMINAL_REASON_SIGNAL` and the
system's number, the terminal put back. The program then ends its own work and closes the pages last. Afterwards a signal
does what it did before. On Windows the system ends the program as soon as the pages are closed, or after 4.5 seconds.
Elsewhere a second signal puts the terminal back and ends the program at once.

## Limits

- One `run` at a time in a process, since there is one terminal.
- The library stays loaded once it was opened: the system answers a change of the window's size inside it.
