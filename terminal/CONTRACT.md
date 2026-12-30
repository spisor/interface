# The contract `terminal.pages.0`

What a program in any language calls to have pages in a terminal. `include/terminal/pages.contracts` of spisor/library
holds every operation and struct with its kinds, and this library carries that text inside. A change of the contract begins
there and comes here with the pin. This page says what they do, which the text has no words for.
The id ends in `.0`: the contract is unstable and may still break. Once two programs draw all their pages with it, it is
frozen as revision 1 of `terminal.pages`.

`weivel-library header pages.contracts` writes a C header, `weivel-library layout pages.contracts` every offset. That
header defines `spisor_refusal` itself, so it cannot be included beside `spisor/status.h`, which defines it too. A program
in C that uses spisor's headers takes `terminal/pages.h` from spisor/library, which has the refusal and the status from there.

## How it goes

1. `open` takes the program's name, the name of its first page, its colours and its table `terminal_program`. It answers the
   terminal, which `run`, `leave` and `close` are given, and a `terminal_writer`, with which its pages are made.
2. `run` takes the terminal and draws until the pages end. It blocks, and says why they ended.
3. The program's table serves all its pages, each known by a name:

   | The program is | when |
   |---|---|
   | asked `tell` | the page is opened, after each of the others, and after `changed`. It answers by calling the writer's `title`, `text`, `row` and the other parts |
   | told `chosen` | the user pressed Enter on a row, or a key the page takes |
   | told `filled` | the user left a field with another value |
   | asked `draw` | an area of the page is to be filled: after each `tell`, and when the window has another width. Not where the window has no column for it |
   | told `left` | the page is open no more |

4. `close` gives everything back. The table and what its `context` points at must live until then.

**The writer** is a table with a context of its own, `writer->title(writer->context, ...)`, bound to the terminal it was
answered with. It holds what a page does and neither `run` nor `close`, so a program can hand it to a library that makes
some of them; only `back` on the first page ends the `run`. It is handed over as a member of a struct,
`const terminal_writer *writer`, beside the prefix its pages take. That library answers a `terminal_program` of its own,
and the program passes on what it is told of a page with that prefix.

Whoever is handed a writer has not asked for the contract, so its `size` is all that tells what it holds: an operation added
after `stand` is called only where `size` covers it. A program looks at the `size` of a `terminal_program` it is answered in
the same way.

## Rules for every call

- **Threads.** `run` is called on the thread that called `open`, and refuses another. Every call into the program comes
  on that thread, inside `run`. `changed` and `leave` may be called from any thread.
- **`close` comes last.** No `leave` may be running when it begins, and the terminal is gone afterwards: of the library's own
  table only `open` and `release_refusal` may still be called. A program ends its workers first.
- **A writer outlives its terminal.** After `close` each of its calls does nothing and answers 3, from any thread, also inside
  the page that closed. It stays for the rest of the process, about 1 KiB for each `open`, and is not released.
- **Who frees.** Everything handed in is copied before the call returns, and so must the program do with what it is told.
  The only thing answered that is to be released is a refusal, by `release_refusal`.
- **Structs that begin with `size`.** The caller sets it to the size it was built with. Only the bytes it covers are read
  or written. One below the first shape is malformed. **A program zeroes the whole struct first**, so that a member it does not
  set is none and not whatever lay there.
- **Texts** are UTF-8 and end with a NUL. Other bytes are shown as unknown characters. Control characters become spaces,
  so no text can command the terminal; `text`, `status` and `about` keep their line breaks. An id, the name of a page and a
  value come back unchanged, so other bytes are refused there.
- **Statuses** are weivel's: 0 done, 2 called wrongly, 3 refused, with a refusal where the operation takes one.
- **A panic** inside becomes status 3. The terminal is put back, `run` refuses with what happened, and nothing but
  `close` does anything afterwards. The program is not told `left` then.
- **The way out is `run`'s own.** A program that calls `exit` inside a page, or lets an exception of its own pass through
  the library, leaves the terminal as it is then.

`tell` and the others answer 0. Any other answer ends `run` with a refusal: what went wrong for the user is said on the page.
**They return at once**, but for a `chosen` that handed the terminal over. Nothing is drawn while they run. Slow work belongs on a thread of the program's own: the page says
that it runs, and is told anew after `changed`.

## The pages

The program's own, with the terminal:

| Operation | What it does |
|---|---|
| `open` | refuses when standard output is no terminal, or when the theme is not whole |
| `run` | draws the frame with the program's name first, then asks the first page. Afterwards the terminal is as it was, so `run` may be called again, and begins anew |
| `leave` | ends `run`, which answers the `code` given here. Outside a `run` it does nothing, and a signal goes before it |
| `close` | ends a `run` that is still going on another thread, and returns once the program is called no more. Inside `run` nothing more is told, `left` neither |

The writer's:

| Operation | What it does |
|---|---|
| `changed` | has the page seen asked again |
| `go` | opens a page over the one seen. One that is open already is returned to, and those over it are left |
| `back` | leaves the page seen, as Esc does. On the first page that ends `run` |
| `hand_over` | puts the terminal back for another program, below |
| `await_key` | has the user press a key before the page is drawn over what the other program said last, below |

- **A name** is any text of the program's own, the empty one too. The library reads nothing in it, so a page for one thing of
  many has the thing in its name, as `tree/pear`. A program that joins pages of several makers gives each a prefix.
- `go` and `back` are called inside `tell`, `chosen` or `filled`. They are followed in their order once that returned: a
  form is left and another page opened by `back`, then `go`. What `filled` asks for waits for the `chosen` that comes with
  it. A page whose thing is gone calls `back` in `tell`. Two pages
  that send the user back and forth end `run` with a refusal that names both.
- The cursor and what is scrolled stay as they were on the pages below.
- `left` comes once for each page, also for every open one when `run` ends, by a signal too, the one seen first. It does not
  come after a panic of the library. A program clears there what it kept of a form, a secret above all.

## The parts of a page

All of them are the writer's, and do something only inside `tell`. What is wrong with one is also what `run` refuses
with, so a page need not look at each answer. The ids of rows, fields and tabs of a page are one set, and none stands
twice.

| Operation | What it is |
|---|---|
| `title` | the page's own title, and `beside` at the right edge where there is room. The library writes the way to the page: the program's name with the first page's title behind it, or with those of the pages above it |
| `text` | a paragraph in a role for text, broken between words |
| `heading` | a gap and the name of the group that follows, or the gap alone for an empty text. It ends the columns before it |
| `column` | one column of the rows that follow, the first for their labels. Called once for each, side by side. A row with more cells than there are columns is refused |
| `row` | a `label` and `cells`. With an `id` it can be chosen; without one it only tells. `about` is told beneath the page while the cursor is on the row, so it is handed in for every row. `keys` are those that count on this row alone, below |
| `bar` | how much of something is full, in `thousandths`, 1000 being all. `is_known` 0 shows a bar whose value is not known yet. It looks full only at 1000, and empty only at 0 |
| `field` | something the user fills in |
| `area` | `lines` of the page, 1 to 1000, that the program draws itself, below. It only tells and is never chosen |
| `tab` | one of two or more views of the page. The Tab key tells `chosen` with the id of the next and the key `tab`, and the program shows that one |
| `search` | lets the user search the rows, and names what for. `/` begins it, the library narrows the rows by their label, cells and `about`, and the program hears nothing of it. While something is typed, every key belongs to the search, but for those that go through the rows |
| `status` | what runs, was done or failed, kept in sight beneath the page |
| `key` | a key the page takes on every row, and what it does, shown in the last line in the order given |
| `stand` | where the cursor stands. It counts when the page is opened, when `go` or `back` returns to it, and after `chosen` and `filled`, until the user presses the next key. So it also reaches a page that is told anew when slow work is done. Otherwise the cursor is the user's, also after Esc. An id that is not there does nothing |

**Columns.** `align` 1 puts a column at its right edge, for numbers. `cut` 1 cuts a text at its beginning, for a path. Where the
window is too narrow, wide columns are cut first, then the one with the highest `rank` goes; one with 0 never goes, nor does the first column.

**A question** is a page with a text and two rows, the harmless one first, since the cursor stands on the first row.

**What a row or field needs that is slow to learn** belongs on a page of its own: the program does not hear the cursor move.

## Drawing by hand

An `area` is for what no part fits, such as a picture or a curve. The program is asked `draw` with its id and its size in
cells, and calls `put` for each text: where it begins, counted from 0, its role, the background it stands on, and whether
it is bold. A text may be one cell or many, and a later one is drawn over an earlier one. What lies outside the area is not
drawn. `put` does something only inside `draw`, and what is wrong with it ends `run` as in `tell`. The area moves with the page
when it is scrolled. For a picture that moves, the program calls `changed`.

## Another program in the terminal

Inside `chosen` the program calls `hand_over`, starts the other program, waits for its end, and returns. Until then the
terminal is as it was before `run`, and the user's Ctrl+C is for the other program alone; any other signal still counts, and
`run` ends with it once `chosen` returned. There is no call to take the terminal back: the library does it when `chosen`
returns, and draws the page anew. What has to be prepared for the other program is done inside `chosen` too, after
`hand_over`, and said on the plain terminal.

**A program looks at what `hand_over` answers** and starts nothing where it is refused, or the other program would stand in
its page. It is refused outside `chosen`, and `run` then ends with that refusal.

It takes the terminal back however it was left, also by a program that was killed: its modes, the colours, the cursor, the
mouse, the part of the window that scrolls, and on POSIX the foreground, which it never takes from the shell. What was typed
meanwhile and not read is dropped. A `close` inside that `chosen` leaves the terminal as it was before `run`, and one from
another thread waits until the other program ended.

**What the other program said last can be read** when the program calls `await_key` with a line of its own, such as "Press a key
to go back", anywhere between `hand_over` and the end of that `chosen`. Once `chosen` returned, that line stands beneath
those words, and the page is drawn after the next key, which is for nothing else: not even Ctrl+C does more. A signal, `leave`
and `close` end the wait. The program decides after the other one ended, so it can wait after a failure alone. It is refused
where nothing was handed over, and `run` then ends with that refusal.

**Ctrl+Z**, on POSIX: when the other program stops, the library stops the program with it, so the shell has the keyboard, and
`fg` brings both back; after `bg` the other one runs on until it reads. Where no shell would do that, the other program goes on
at once. The program does nothing for it. It may start the other one in its own group of processes, or in another that it puts
into the terminal's foreground, as a shell does. One it left in the background gets the foreground when it asks for the
keyboard. So whatever else the program runs meanwhile leaves the terminal alone: its standard input is not the terminal, and
it does not open `/dev/tty`. A program that handles SIGTSTP itself is not stopped by the library, and the other one goes on at
once.

To leave the pages for good and then start a program, call `leave` instead, and start it after `run`.

## Fields

| `kind` | `value`, and what `filled` hands over |
|---|---|
| `TEXT` | the text |
| `SECRET` | handed over only. `is_held` shows that the program keeps one, and a `value` handed in is refused |
| `NUMBER` | the number as it was typed, with a point, or an empty text. What is none stays in its field, and nothing is chosen meanwhile |
| `SWITCH` | `on` or `off`; anything else handed in is off |
| `CHOICE` | the `value` of one of the `choices`, whose `label` is shown. One of very many is better a page with rows and a search |

The user changes a switch or a choice with Space, Left and Right, which the last line shows, and types into the others.

- **`filled` comes when a field is left, if its value changed, and always before `chosen`.** The user sends a form by choosing a
  row, so `chosen` is the sign that nothing more comes. The program keeps the values and hands them in again as `value`.
- After a refusal of its own the program hands in `problem` with the field. After a `chosen` the cursor goes to the first
  field with one, unless `stand` says where, for as long as `stand` counts.
- What is being typed stays when the page is told anew. Esc drops it, and leaves only then. Ctrl+C, `leave` and a signal
  drop it too. What was handed over already is the program's: Esc then leaves without a word.
- While the cursor is on a field, `chosen` gets the field's id. Characters go into a field that is typed in, so the page's
  keys of one character are not heard there, nor `space`, `delete` and `backspace`, and are not shown meanwhile. `enter` and
  `tab` go to the next field.
- **A secret left empty is unchanged, and nothing is told.** To take a stored secret out, a page offers a `key` or a row for it.
  The library shows a mask of one length, and wipes its copies once `filled` returned or the page was left. What the
  terminal and the system keep of the keys is out of its reach. A secret of spaces is one.
- A page has tabs or fields, not both, since the Tab key is for both.

## Keys

A key is one character that can be seen, or `enter`, `esc`, `tab`, `space`, `delete` or `backspace`. A page with tabs keeps
`tab` for them, and one with a search keeps `/`: naming those is refused, for the page and for a row. `esc` is for the page
alone and refused for a row. `chosen` gets the row the cursor is on, empty where none is in sight, and the key's name.

**What can be done with one row only is a key of that row**: `terminal_row` takes `keys`, each a `key` and its `label`. They are
shown and heard while the cursor is on the row, before those of the page, and one the page names too is the row's there. So
`d remove` stands on the rows that can be removed, and Enter says on each what it does: `enter sign in` on one, `enter open` on
the next. A row without an `id` takes none. With the row out of sight the last line leaves them out, and they only bring it
back, as Enter does.

**A key can meet a row the user has not seen.** Between what they read and what they press, the row under the cursor can go away
and the next one stand there, or its key can mean something else by then. So what cannot be undone asks on a page of its own,
and opposite actions get different keys: not `d` for "turn on" and "turn off".

A key of the page counts with no row in sight too, and on fields, but for those a field keeps: Enter, Tab and Space on each, and
where it is typed in every character, `delete` and `backspace`.

The last line shows the keys that count at that moment. While a search is typed those are only the two that end it. **Where
not all have room it shows whole ones in the order given, then `? all keys` and the way out**, so a program names the keys
used most first and need not know how wide the window is. `?` shows every key that counts, those of the row, of the page and
of every page apart, and Esc or `?` goes back to the page as it was. The program hears nothing of it. Meanwhile the list
stands in place of the whole page, so a `status` told then is seen only once the user is back, and a paste goes nowhere. `?`
is the library's on every page and refused as a key, however wide the window is; where the user types it is a character like
any other.

Enter on a row is always told to the program. Esc leaves the page, unless the page takes it: the last line then ends with the
label the page gave it. Ctrl+C always ends `run`. Up, Down, Page Up, Page Down, Home, End, `j` and `k` move the cursor, unless
the row or the page takes the letter; Enter, Tab and Shift+Tab go from field to field. The cursor stays on its row by the id
when the page changes. A paste goes into a field that is typed in, as one line, and nowhere else.

A page opens at its beginning. Where no row is left in a direction, or the cursor's own is out of sight, the same keys scroll
the page. Enter then only brings the row back, so nothing unseen is chosen.

## Colours

A role says what a colour is for. A theme gives each role one colour for each scheme, `colour` as `0xRRGGBB` and `sixteen` as the
number, 0 to 15, of the terminal's own colour that stands for it where there are no more. A theme is whole or not given:
with a scheme forced only that one is needed. Without a theme the terminal's own colours are used. **A role added later falls
back to a named older one**, so a theme that was whole stays whole.

`terminal_scheme` 0 follows the terminal. How many colours it shows, and whether the user wants none (`NO_COLOR`), is
found out here.

## Signals

While `run` runs, SIGHUP, SIGINT, SIGQUIT, SIGTERM and a console's events end it with `TERMINAL_REASON_SIGNAL` and the
system's number, the terminal put back, also where the signal came with a terminal that is gone. The program then ends its own
work and closes the pages last: until `close` the signals stay the library's. Afterwards a signal does what it did before. On Windows the system ends the program as soon as the pages are closed, or after 4.5 seconds.
Elsewhere a second signal puts the terminal back and ends the program at once, but for SIGHUP: a shell with jobs passes on
what the system told the program already, so repeated hangups count as one.

## Limits

- One `run` at a time in a process, since there is one terminal.
- The library stays loaded once it was opened: the system answers a change of the window's size inside it.
- A field takes no keys of its own. What can be done with one field only gets a row beside it.
- The search takes letters as they are stored: one with its accent beside it, as in file names from a Mac, is not found by the
  one written as a single character.
- Ctrl+Z in another program is seen where that is one the program started itself. A program behind a script, which stops itself
  alone and not the script with it, is not seen: the system tells it to the script only. The user then has no prompt until
  they send it SIGCONT from another window. Start the program itself, or let the script end in `exec`.
- A Windows console is asked whether it marks a paste, and counts as one that does not until it says yes. Nothing tells a
  paste from typed keys on one that does not: there, keys read within 20 milliseconds of each other are taken for a paste,
  so keys typed while a page is busy can be lost. A paste during which the console first says yes arrives as two.
- A pseudo console of Windows reads its input 4096 bytes at a time and spoils a mark that two reads cut. Where the end
  of a paste is spoiled, the paste is over once nothing came for 2 seconds, or with Ctrl+C or Esc pressed after a pause of
  300 milliseconds; any other key typed before that goes into it. For 7 seconds from then on, keys that come within 20
  milliseconds of each other count as its rest, and so does a key right before a late mark. A paste that pauses longer is
  told no more. An arrow among characters that came at once in those 7 seconds is told after them. **Where the
  beginning is spoiled, nothing tells the paste, and its text acts as keys.**
- Elsewhere a paste may pause as long as it likes. One whose end is lost takes every key into it, until Ctrl+C is pressed
  after a pause of 300 milliseconds or the terminal changes hands. What still comes of it then acts as keys.
- On macOS standard input is the terminal, or `run` is refused: the system cannot wait for one that is opened as `/dev/tty`.
- Keys typed ahead on Windows go to the program the terminal is handed to. A paste nobody read yet is dropped, but on a console
  that marks none it goes there as keys.
- A program that is killed outright on Windows leaves the console telling keys as text (`ESC [ ? 9001 h` and the input's own
  mode), so what is typed next in that window may be unreadable. A new window ends it.
- The library's own words are English: "esc leave", "esc back", "esc show all", "esc drop what you changed", "enter done", "space change", "? all keys" and what stands in that list, "on", "off",
  "This is not a number.", "What you pasted has several lines, and this takes one.", "Nothing here has that in it.".
