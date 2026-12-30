# Changelog

Written for people who use it to write, not for the commit log: each line says what you can *do*, and what changed under you. The numbers are the feature table in `docs/development.md` §5.2.

## Unreleased

### Changed

- **yumete reads the code tables of newer Yume packages.** Those packages ship the four 宇浩 tables as their sources, `data/lexicon.txt` and `schemes/<scheme>.codes.txt`, in place of the compiled `schemes/<scheme>.ytab`; both forms work, whichever one the installed Yume or yumete itself carries. A table is built from its sources the first time its scheme is used and kept in `~/.cache/yumete/ime` (`$XDG_CACHE_HOME/yumete/ime` when that is set, `%LOCALAPPDATA%\yumete\cache\ime` on Windows), a folder that can be deleted at any time. yumete 0.33.0 and earlier do not read the new packages: update yumete before Yume.

## 0.33.0 · 2026-12-25

### Added

- **Ghost text: a local language model goes on with your sentence.** Pause in Insert mode and its guess at the rest of the sentence appears in grey after the cursor; it is not in the file until you take it. `Tab` writes the whole guess in, `→` (`↓` in vertical layout) as far as the next clause mark, typing the guess's next character keeps the rest, and any other key puts it away and does what it always does. It asks a model server you run yourself, `llama-server` from llama.cpp or Ollama, and sends the text before the cursor, up to a few paragraphs, to the address in `endpoint`, which is this machine unless you change it. It asks at the end of a line, or before nothing but closing marks, and never in front matter, code, tables or formulas, during input-method composition, or with the completion panel open. A paragraph wrapped by hand is sent as one line, and the last 32 answers are kept, so going back or undoing shows the same guess at once. Off by default: set `on = true` under `[ghost_text]`, beside `server`, `endpoint`, `model`, `pause` (half a second) and `infill`, which also sends the text after the cursor to a model trained to fill in the middle. `:ghost-text` turns it on or off for the session, and the `ghost_text_ask` action, bound to a key of yours, asks without the pause. [Ghost text](https://yumete.shurufa.app/writing/ghost-text) has the three steps to set it up.
- **The path of the current heading at the top of each window**: `:view-heading-path` (or `[editor] heading_path = true`) keeps the first row of every Markdown or Typst window for the headings the cursor is under, the outermost first — `第二卷 渡口 › 第七章 守燈人 › 第3節 潮`. It is always one row, so the text never moves as you cross a heading; a path wider than the window shortens the outer levels with `…` first, then leaves the middle ones out, and cuts the innermost last, each keeping its beginning. Click a heading in the row to go to it (`C-o` comes back); rest the pointer on a shortened one to read it whole. Each window of a split has its own, a vertical window writes it across its top, and previews, zen and code have none. Off by default; the session remembers it.
- **Windows can be sized**, by the cell. `C-w +` and `C-w -` make the window a row taller or shorter and `C-w >` and `C-w <` a column wider or narrower, each with a count (`5 C-w >`); `C-w _` and `C-w |` make it as tall or as wide as its neighbours allow, or with a count that many rows or columns; `C-w =` shares every row and column equally again. `:window-width` and `:window-height` take `40`, `+5` or `-5` and say the size when bare (`:resize` and `:res` are the height, as in vim), and `:window-equal` is `C-w =`. They are vim's keys and counts and do the same under the helix keys, where they are the flavour's `window_sizes` item. A height is the rows above the window's status line, as vim's `:resize` is: `:window-height 12` leaves twelve rows of text (a heading-path row is one of them, as vim counts a `winbar`). The room comes from the next window of the row, or the one before for the last; no window goes under 8 columns or 2 rows of text, a width set inside a column moves the column's edge, and a size the window already has changes nothing.
- **Drag the edge between two windows**: the `│` between windows side by side now carries the grip a sidebar's border has, `⣿`, and the whole of it is a handle; between windows one above the other the handle is the upper window's status line, anywhere along it. The edge follows the pointer cell by cell, only the two windows beside it change, and a double click on it shares that row equally again. A drag that begins in the text still selects text.
- **Sizes last**: they are shares of the room, so a resized terminal keeps each window's proportion and gives back the same cells at the same size. When the terminal shrinks or a sidebar opens, no window is drawn under the smallest size while its row has room for every window's, and the shares you set are back when the room is. In a row you have sized, a split halves only the window you split and a closed window's room goes to the one before it (the next, for the first), so a window split and closed again leaves every size as it was; a row you have not sized stays equal. A very uneven split still turns with `C-w t`, the smaller half drawn at the smallest size. The session keeps the sizes, and a session written by 0.32 opens with its rows equal.
- **Zoom a window**: `C-w m` or `:window-zoom` lays the window you are in over the whole text area and the same key brings the others back, layout and sizes untouched (`:window-zoom on`, `off`). Its status line says which window it is, `zoom 2/3`. Going to another window, or splitting, closing, moving or sizing one, ends the zoom first; a command that ends up doing nothing (a split with no room, `C-w f` where no file is named) leaves it on, going into a sidebar does not end it, and a session does not keep it. `:view-zen` is separate and can be on at the same time.
- **The scrollbar marks your selections**: with more than one selection — after `%s` or `C`, say — each selection's line gets a `▐` in the cursor's colour, so the ones off the page show where the next key will land. A single cursor marks nothing, a selection's mark is drawn over any other kind in its cell, and the pointer resting on one says how many selections the cell holds. It is the `selections` kind, on by default: `:view-scrollbar-marks selections off`, or leave it out of `[editor] scrollbar_marks`. A vertical page marks them on the bar along its foot.
- **`.editorconfig` files are read**, as helix and Neovim read them (`[editor] editorconfig`, on): the ones in a file's folder and the folders above it, up to one that says `root = true`, set its `indent_style`, `indent_size` and `tab_width`, the width `:hard-wrap` and `gq` fill to (`max_line_length`; `off` leaves your own width, and the page's text width and wrapping are left alone), whether a save adds a final line break (`insert_final_newline`; `false` adds none and never takes one away), and whether a save you type takes the spaces and tabs off the ends of lines (`trim_trailing_whitespace`): in Markdown two or more spaces stay as two, the line break they make, and code blocks are left alone; an ideographic space and a CRLF stay; a recovery copy, the session and an export are written as the text stands, and `u` after `:w` brings the blanks back. `:trim` does the same to the current file at once, with or without an `.editorconfig`. A new file also takes `end_of_line` and `charset`; a file with text in it keeps the line endings and encoding it has. A modeline or a setting typed for the file comes first, and EditorConfig over the indentation the file itself shows. `:reload`, renaming and saving under another name read them again; a setting typed with `:indent-width` or `:indent-tab` stays over them on a new name, as a modeline does, while `:reload` reads everything afresh. `:info` names the files and what was taken from them, and any it skipped because it could not read them.
- **New files start from a template**: put a plain text file called `new.md` (or `new.typ`, `new.txt`, any extension) in `templates/` beside your `config.toml`, or in a project's `.yumete/templates/`, and a file of that extension opened by a name that does not exist yet (`ye 第三章.md`, `:e 夜雨.md`) starts with it filled in. `{{title}}` is the file's name without its extension, `{{date}}` today's date (`{{date:YYYY年M月D日}}` in a form of your own, with `YYYY` `YY` `MM` `M` `DD` `D` `HH` `mm`), `{{time}}` the time, and `{{cursor}}` where the cursor lands; anything else is left as written. The file still counts as unchanged and nothing is written until `:w`; an existing empty file, a buffer with no name, piped input and a recovered draft are never filled. A project's template comes before yours of the same name. `:template name` puts any template in at the cursor, in place of the selection, as one undo step (`:template new` takes `new.md` in a Markdown file and `new.typ` in a Typst one), and `:template` alone lists them, a project's marked, with each one shown beside the list.
- **Two keys the terminal or an input method changed say so, once**: an unbound key still says nothing, except these. On macOS, Option with a letter types a symbol unless the terminal sends it as Alt; when such a symbol arrives in Normal or Select mode, unbound, and the key it came from has an `A-` binding (`π` for `A-p`), the status line says that Option typed it and names the setting that makes Option send Alt in Ghostty, kitty, WezTerm, Alacritty, iTerm2 or Terminal, or points to the manual in another terminal. On macOS and Linux, 漢字, kana or hangul arriving as keys in Normal mode is another input method's text: with `[ime] others` off, and not over SSH, the status line says an input method typed it and that `[ime] others = "aside"` switches to English there; 宇浩, which stands aside by its own signal, gets no such line. Each is said once per installation, recorded in the data directory, and neither is said in Insert mode, after a key that waits for a character (`f`, `r`, a register, a mark), for a paste, or under `--private`. The symbol is never run as the `A-` key, and one you bound yourself does what you bound.
- **Under the vim keys, `g_` goes to the last non-blank character of the line**, a count going that many lines less one down, as in vim; a full-width space and a no-break space count as blanks, as they do for yumete's `^`, where vim takes them for text. On a blank or empty line it is the first column, in Visual mode the selection reaches it, and after an operator it is an inclusive motion, as vim's is: `dg_` deletes to the last non-blank, `cg_` changes up to it, and `d2g_` from the line's start takes both lines whole, the cursor keeping its column as after `dj`. It is the `vim_goto_last_nonwhitespace` action.
- **`g|` under the helix keys goes to the column a count names**, as helix's does: `5g|` is the fifth character of the line (a Chinese character counts as one), stopping at the line's end, every selection on its own line, and `C-o` comes back; in select mode it extends each selection.
- **Under the helix keys, a prompt takes helix's `C-s` and `A-d`**: on the `:` and `/` lines and the other prompts, `C-s` puts in helix's word under the cursor in the text, the run of letters and digits or of punctuation the cursor is on and nothing on a space, and `A-d` deletes the word after the caret, up to where `A-f` would go; `A-d` works in a picker's query too, where `C-s` still opens the entry in a split. They are the `insert_word_under_cursor` and `delete_word_forward` commands of `[keys.prompt]`. vim's command line gives neither key a meaning, so the vim keys leave them alone.
- **Under the vim keys, Insert `C-a` types the last Insert's text again**, as vim's does: after `Afoo` `Esc`, `A` `C-a` writes another `foo`. What it puts in is part of this Insert, so `.` and `".` have all of it, and a line break in it is typed as Enter. It is the `insert_last_inserted` action; with the flavour's Insert extras on, `C-a` still goes to the line's start.
- **Under the vim keys, `gI` inserts at column 1**, before the indent, as vim's does, where `gI` did nothing and the `x` typed after it deleted a character: `gIx` on `  ef` gives `x  ef`, `3gIx` types `xxx`, and `.` does it again at column 1. It is the `vim_insert_at_column_one` action, on the `g` menu.
- **Zig is coloured too**: `.zig` and `.zon` files and ```` ```zig ```` fences get colours, tags in comments, indent, `//` comments, the outline, `]f` `[f` and the text objects, `mi T` on a `test` block among them. `zls`, helix's server for Zig, is filled in as `[lsp.zig]`; installing it is enough.
- **Mojo 1.3**: `enum`, `union` and `guard` are coloured and parsed, with the type in `except T as e`, bare lambdas, `abi(.c)` and `__accesses(…)`; an enum and a union are in the outline and `]c` steps to them, and a `__accesses(` left open at a line's end indents the next line.
- **`:gd`** is short for `:git-diff`.
- **`:yank` copies lines into a register**, as vim's does, under either keymap, with `:y` and `:ya` for short: `:3,5y a` copies lines 3 to 5 into register `a`, `:y 3` three lines from the cursor's, and the cursor stays where it is.
- **The full-screen table view has a scrollbar** in its rightmost column, as every window of text does. It shows where the page is in the table; it is not dragged and carries no marks.
- **In Markdown and Typst, `o`, `O` and Enter keep the line's indent**, as in Neovim and helix, where the new line used to start at the left edge: `o` under `  - 今天` or under a line going on with that item starts where that line does, so the next line of a nested list needs no spaces typed. `o` and `O` add no marker; Enter on an item still starts the next one, and on a line without a marker it keeps the indent alone. A full-width space at a paragraph's start is not carried, and plain text files are as they were.

### Changed

- **A `-` no longer joins the two ends of a `:` range**; only the comma does, as in vim. `:1-40s/a/b/` used to change lines 1 to 40 and is now refused, since `1-40` counts 40 lines back from line 1, and `:9-4d` deletes line 5: write `:1,40s/a/b/`.
- **`:y` copies the line**, as vim's does, where it turned the Yume input method on or off; that is `:yume`, `:yum` for short.
- **A repository's own git filters wait for the folder question**: a filter is a program git runs on files as it compares them, and one named in a repository's `.git/config` (as git-crypt and `git lfs install --local` write it) used to run as soon as you listed changed files or turned on `:view-blame` in a folder you had only just cloned. yumete now has git leave such filters out until you trust the folder, and asks the question it asks about a project's own language server, naming the command git would run, the first time you open a file there. Until the answer is yes, encrypted or LFS files are listed as changed and have no blame notes; after it they read as before. `:workspace-trust`, `:workspace-exclude` and `:workspace-untrust` cover it too. Filters in your own `~/.gitconfig` always run, and a repository with no filter of its own is never asked about. A filter whose name is not UTF-8 waits like any other, and one that a work tree's own git folder brings waits for the folder you opened, even when that git folder names a trusted repository as the one it shares; a work tree made with `git worktree add` goes by its repository's answer.
- **`Space g` and `:git-changed` no longer list a submodule for uncommitted changes inside it**, only for standing on another commit: looking inside ran git under the submodule's own settings.
- **Switching windows no longer touches the system input method after an external command**: once `:!`, lazygit or a file manager had run, yumete asked the terminal to report focus and from then on handed 宇浩 (or your input source) back at every change of window and took it again on return; a session that had run none never did. It no longer asks, so a session behaves one way throughout.
- **Under the vim keys, `!` in Visual mode filters the selected lines**: it opens the command line at `:pipe`, and the command's output replaces the lines, so `Vj!sort` sorts two lines as in vim. Whole lines go to the command from `v` and `C-v` too, each with its line break, and Visual mode ends when the line does. It is the `vim_filter_lines` action, and does not depend on the flavour's `shell_on_bang`, which is Normal mode's `!`. helix's select mode still opens `:!`.
- **Under the vim keys, a count can follow `C-w`**: `C-w 5 +` is `5 C-w +` and `C-w 3 w` goes to the third window, wherever a count before `C-w` is read (the size keys and `w` `W` `x` `c`); a count before and one after multiply (`2 C-w 3 +` is six rows), and `Del` takes a digit back, as in vim.
- **`goto_column` counts characters, as helix's does, and vim's `|` is `vim_goto_column`**, which counts screen columns, a Chinese character two. A binding of `goto_column` in your config now moves by characters. After an operator vim's `|` is an exclusive motion, as in vim: `d5|` deletes up to the fifth column, either side of the cursor, and a column past the line's end is its last character, so `0d99|` keeps it.
- **Under the vim keys, the rest of the window keys take a count**, as vim's do: `3 C-w j` goes three windows down, stopping at the last, `2 C-w s` and `2 C-w n` open a window two rows high and `20 C-w v` one twenty columns wide, `2 C-w q` closes window 2 and `2 C-w o` keeps only it, and `2 C-w r` turns the windows two places; `C-w 3 j` is the same. In a side-by-side view `C-w h` and `C-w l` still cross its two columns first, a count going on over the windows beyond. With a sidebar holding the keys a count typed there reaches `C-w` too, and `C-w 2 q` closes window 2, the keys staying in the sidebar. They are the `vim_jump_view_left` … `vim_jump_view_right`, `vim_hsplit`, `vim_vsplit`, `vim_new_window_down`, `vim_wclose` and `vim_wonly` actions; helix's keys still take no count.
- **Under the vim keys, `C-a` and `C-x` in Visual mode step a number on every selected line**, as vim's do, where they used to change only the cursor's line: the first number in the selected part of each line, so `Vjj C-a` turns three `1`s into `2`s, from `v` only what lies inside the selection and from `C-v` only what the block covers. A count is added to each (`3 C-a`), and `g C-a` and `g C-x` step them progressively, the second number by twice the count and the third by three times, so `Vjj g C-a` over three `0`s numbers them 1, 2, 3 — the usual way to renumber a list. A `0b` binary or `0x` hexadecimal number is stepped as such. Visual mode ends with the cursor at the selection's start, `.` does it again over as many lines, and `u` takes it back at once. They are the `vim_increment_progressive` and `vim_decrement_progressive` actions; helix's keys still step each selection.
- **A `:` range takes `+N` and `-N` after an address**, as vim's does: `:.,+2s/a/b/` changes the cursor's line and the two below, `:.-1,.d` deletes the cursor's line and the one above, `:$-2,$d` the last three, `:'a+1d` the line under mark `a`, and a bare `+N` or `-N` counts from the cursor's line (`:+1,+3d`). An address past the last line or before the first is refused and nothing changes.

### Fixed

- **Under the vim keys, `C-a` and `C-x` read numbers as vim's do**: a `0b` binary number is stepped in binary (`0b101` to `0b110`), where its `0` became `1b101`; a `0x` or `0b` number is found from any of its characters, its `0` and its letter too, so `C-x` on the `0` of `0x1f` gives `0x1e`, not `-1x1f`; both wrap round 64 bits, so `0x0` `C-x` is `0xffffffffffffffff`, and keep their digit count and the case of their last letter. A decimal number counts up to 18446744073709551615 before it turns over to the other sign, as in vim, where it used to stop at 9223372036854775807. The cursor ends on the number's last character, where vim leaves it.
- **Under the vim keys, a count on `.` after a Visual change is not used**, as in vim: the repeat covers as much text as the change did, with its own count, so `Vj C-a jj 2.` steps two lines, not three. `.` after `~`, `u` or `U` on a block changes the case of a block of the same size again, and `.` after a Visual `r` with a character from the input method writes over as many characters again.
- **Reading a repository runs none of the programs its settings name**: besides the file-system monitor already turned off, git is now asked with no hook, neither a file in the hooks folder nor one named in the configuration (a comparison could run `post-index-change`), no signature check when a commit is dated for `:git-changed <commit>` (which started `gpg.program`), no pager, and no external diff or text conversion on any comparison. A file's committed text is read as that file alone, so a submodule standing where a file was is no text, where its commit was printed through those programs, and a commit's subject can no longer add a row of its own making to `:history` or the `:git-changed` list. Nothing is fetched whatever protocol the repository allows by name: with a git too old to know `GIT_NO_LAZY_FETCH`, a repository missing a blob could have its remote's command run.
- **Opening a file no longer hangs in a repository whose `HEAD` names a pipe, a device, a huge file or a place outside the repository**: the look at which commit `HEAD` stands on, which tells the change bar a commit was made, now follows only a branch name under `refs/`, and reads only plain files and no more than a ref can hold.
- **A space can be typed at the end of a Markdown table cell**: in the grid, the letter after a space typed into an empty cell, or after the last word of a filled one, was refused with "not inside a cell; Tab moves into one", so `a b` came out as `a`. A cell now takes text anywhere between its two `|`; only before a row's first `|` and after its last is text still refused. Spaces at a cell's two ends are its padding as before, and go when the table is laid out again; the ones between words stay.
- **`cmd | ye +2 -` opens what is piped in at line 2**, as vim does, where it was refused for naming no file; `ye - +2` and a bare `+` for the last line work too.
- **`:git-changed main...` on a branch that shares no commit with `main` says so**, where the message ended at its colon.
- **`:git-changed` alone no longer reads every commit's whole message at once**: the list reads one line a commit, and a message whole only for the commit under the highlight, so a repository with a very long history opens its list without the wait. What the list and its preview show is unchanged.
- **A file new since the commit a changed-files list counts from opens alone and says it is new**, where the status line carried git's own error (`fatal: path … exists on disk, but not in …`).
- **`:reload` asks the disk again whether the file can be written**: a file opened read-only and since made writable (`chmod u+w`) is unlocked by the reload, and one made read-only is locked. A lock you set or lifted yourself with `:readonly` stays as you left it.
- **A file you may write, in a folder where you may not create files, is saved in place**: it still opens read-only, and after `:readonly off`, `:w` now writes it, where it failed with `Permission denied`. The old text is kept in yumete's `drafts` folder until the new one is on disk. A file that cannot be opened for writing is refused with its name and left untouched, and if a save fails halfway and the old text cannot be put back, a window names the copy that holds it, with its whole path, under `:wa` and `:wqa` too.
- **A misspelt `[editor] ambiguous_width` lists every word it takes**: `auto`, `ask`, `terminal`, `wide`, `double`, `full`, `narrow`, `single` and `half`, where it listed three of them.
- **The `:` panel no longer covers the row the line is typed on in a short window**: its help is cut from the end, with `…`, to what fits above that row, and the list of commands stays. In a ten-row terminal `!` used to draw its six rows of help over the prompt, and in a nine-row one no panel at all.
- **The names `Tab` offers on a shell line (`:!`, `:sh`, `:pipe`) stand above the `:` panel**, where they covered the panel's help; in a window with fewer than three rows above the panel they stand over it as before.
- **What a scrollbar mark says under the pointer stays clear of the status line and the command row**: it goes above the pointer when it does not fit between it and the status line, as the hover on a word does now too.
- **The trust question shortens a folder whose name has spaces in the middle**, keeping its last name, where it cut the name's end off.
- **The trust question still says which program and where in a short window**: it gives up the rows under it and its blank row before it cuts its text, so an eight-row terminal shows the program, its place and the choices, and a seven-row one the program and its place. In a window too small even for the choices, the bottom row says a question is waiting and that `Esc` answers no.
- **`C-o` after `%` comes back to where the cursor was**: helix's `%` selects the whole file and now leaves the place it left on the jump list; under the vim keys `%` pressed on a bracket is a jump as it already was off one, as in vim.
- **`ye notes.md:1:70` lands on the start of a very long cluster**: a column inside a run of more than thirty-two flags, or inside one joined emoji sequence longer than 64 characters, put the cursor one character off, in the middle of a cluster.
- **A count on `C-o` goes that many places back**: after `5G10G20G`, `2 C-o` went to line 10 and `3 C-o` to line 5, one place short, because the place `C-o` noted on the way back was counted as a step. It now lands on 5 and 1, as in helix and vim, and `C-i` with a count goes forward from there. A plain `C-o` is unchanged. Under the vim keys the newest place goes when the cursor stands on its line, and the place noted on the way back keeps an older one on its line, as in vim: after `5G10G20G10k`, `2 C-o` reaches line 1, and after `5G10G20G15k`, `2 C-o` stays on line 5.
- **Under the vim keys, `g;` and `g,` take a count**: `2g;` goes two changes back, as in vim, where every count walked one; a count past the oldest or the newest change stops there. `g;` at the oldest change says so, as `g,` at the newest does.
- **vim's ex commands that yumete does not have are no longer answered with an unrelated one**: `:j` said you wanted `:split-join` or `:table-jump`, `:marks` `:view-scrollbar-marks`, `:t` `:convert t`, `:ret` `:genda-retry` and `:ce` `:view-centre`, commands whose names only begin with the same letters. These words, and about a hundred more spellings of vim commands (`:g`, `:v`, `:k`, `:ju`, `:copy`, `:global`, `:changes` and others), now get the plain 「no such command」, while a vim command yumete has under another name points to it alone: `:fold` to `:view-fold`, `:next` to `:buffer-next`, `:fo` to `:view-fold` and `:prev` to `:buffer-previous` (they ran `:format` and `:preview`), `:hide` to `:quit-window`, `:file` to `:info`, `:ve` to `:version`, `:as` and `:ascii` to `:character-info`, `:dis` and `:display` to `:clipboard`, and `:vis` and `:visual` to `:open`. `:ed`, `:edi` and `:clos` are `:edit` and `:close`.
- **Under the vim keys, `|` in Visual mode extends the selection to the column**, as in vim, so `v5|d` deletes five characters; it dropped the selection and only moved the cursor.
- **`:-5` from line 3 says there is no line -2 because lines start at 1**, where it said the file had only 12 lines, which it has; an address past the end still says how many lines there are. Line 0 is the line before the first, as in vim, so `:0+1` is line 1 where it was line 2, and `:0-1` is refused; a range alone is looked at by its last end, as vim's is, so `:-5,2` on line 3 goes to line 2.
- **Under the vim keys, a count on `.` replaces the count typed after the operator too**, as in vim: after `d3w`, `2.` deletes two words, where it deleted six, and after `2d3w`, `4.` deletes four; after `d3|`, `2.` deletes to the second column.
- **Under the vim keys, `|` counts a tab as the columns it covers**, as in vim, where it counted one: on `a⇥bcdefgh`, `6|` lands on the tab and `9|` on `b`, and `d9|` from the `d` deletes `bc`.
- **Under the vim keys, a mark alone on the `:` line goes to its line**, as in vim: `:'a` to the line of mark `a`, `:'a-1` and `:'a+1` to the lines around it, where they said there was no such command.
- **Under the helix keys, `C-a` and `C-x` read numbers as helix's do**: a `0o` number is octal (`0o17` to `0o20`); a `_` between digits stays where it stood (`1_000` to `1_001`, `9_999` to `10_000`); a `0x` number is written in capitals only when most of its letters were (`0xaB1c` to `0xab1d`), and `0X` is not a prefix; a `0x`, `0o` or `0b` number is read 128 bits wide.
- **A side-by-side diff pages past a long deletion**: where the lines missing on one side fill more than a page, `Space Space`, the half-page and scrolling keys, the wheel and the scrollbar stopped at them; they now go past, as vim's do.
- **A line break replaced by a space is marked as that space** on the other side of a diff, where a line-break sign was drawn; so are lines joined with their indent, as in a list.
- **A table's columns no longer flicker while it scrolls**: when a wider cell came onto the page, the rows above it kept the old widths for one frame.
- **`:table-check`'s help says what it checks**: duplicate row names, wrong column counts and quotes that run on.

## 0.32.0 · 2026-12-08

### Added

- **`!` in Normal mode opens the command line at `:!`**, under the helix and the vim keys: type a shell command and `Enter` hands it the terminal until it ends. It is the flavour's `shell_on_bang` item; with it off, helix's `!` inserts a command's output before the selection again, and vim's does nothing. `A-!` and `:insert-output` are unchanged.
- **The signature float shows its documentation under the signature**: the parameter being filled, whole, then the first paragraph of the function's, with `…` when there is more; the rest is still `Space k`. `[editor] signature_help_docs = false` shows the signature alone, and `--import helix` reads helix's `display-signature-help-docs`.
- **A function with several overloads shows one at a time, with `2/10` on the float's border**: `A-n` and `A-p` walk them in Insert mode, round from the last to the first, under both keymaps. `C-s` asks for the signature where it is not up, as Neovim's, and walks the overloads where it is; with the flavour's Windows keys on, `C-s` saves as before. The overload walked to stays while the arguments are typed, unless the language server picks another.
- **A two-column comparison marks its differences on the scrollbar**, in every comparison (`:diff`, `:git-diff`, `:diff-marked`, and a version opened from `:history-diff` or `:history-changes`): green for lines only the new text has, red for lines only the old text has, blue for lines both have but wrote differently, each where its rows fall, filler rows included, so the bar reads the same in either column. They come with `:view-scrollbar-marks changes on`, without `:view-diff`, and the pointer resting on one says how many of each its cell holds.
- **A Typst list carries on at `Enter`**, as a Markdown one does: `- ` and `+ ` come down as they are (Typst numbers `+` items itself), a spelled-out `1. ` comes down as `2. `, and a term list's `/ ` comes down without the term, each with its indent. `Enter` on an empty item ends the list; a marker in a raw block, a code body or an equation is left alone.
- **`ye ch01.md:12:5` opens the file at line 12, character 5**, the way `ye --grep`, grep and compilers print a place, and `ye ch01.md:12` at line 12; vim's `ye +12 ch01.md` (or `ye ch01.md +12`, and `+` for the last line) does too. The place wins over the line the file was left on. A file whose whole name ends in `:12` still opens as itself, and a Windows drive letter is not read as a line.
- **`/`, `n` and `N` light the other matches on the screen**, in the faint ground the `Space /` panel gives its own, under the helix and the vim keys. They come and go with the `[3/17]` count: on while the cursor stands in a match, out when it leaves or the text changes. A vertical page shows the count alone.
- **The `:` line takes Chinese once you switch it**: it still opens in English, and a Shift tap, `[editor] language_key` or vim's `C-^` turns the whole line Chinese, for that line only, so `:theme 墨香`, `:s/的/地/g` and `:open 第三章.md` can be typed. Nothing switches by itself, and closing the line hands Insert mode back its own language. Punctuation stays ASCII on this line (`de/` gives `的/`), and the shortcut symbols still give a full-width mark (`;` then `,` gives `，`). Enter on a half-typed code puts the code down without running the line, Esc or `C-c` clears the code before a second Esc closes the line, and a line you empty goes back to English. The `[ABC]` or `[中 靈明]` marker stands at the line's right end. The system input method stays out of the way for the whole line, Chinese or not, wherever the cursor goes. On every prompt line the code is drawn at the cursor, not after the line's end, and `C-r` waiting for a register name, or vim's `C-v` for a code, no longer turns the next letter into a code.
- **`:format` formats a Mojo file without any setup**: yumete comes with `mojo format` as Mojo's formatter, run on the text itself, so nothing needs saving first and `u` takes the formatting back. The `mojo` in the project is found, whether pixi put it in `.pixi/envs/…` or uv or pip put it in `.venv/bin`, behind the same trust question as a language server; the first `:format` in a folder nobody has answered for puts the question, and `:format` again runs it. `[language.mojo] format = { run = "" }` turns it off, and a `format` of your own replaces it. Every other language's `:format` and `:run` find their program the same way.
- **`:git-changed` alone lists this branch's commits to count from**, so no hash needs remembering: each row its time and short hash, with the branch and tag names on it (`[main, v0.27.0]`), and a branch that went its own way named on the commit where it split off. `Enter` lists the files changed since a row (since the split on a split point), `A-t` counts from that branch's tip, the preview shows those files under the commit's short hash, author and whole message, and a query no row matches is taken as a revision (`HEAD~3`, `main...`); in the files list `C-o` goes back to the commits. `Space g` still lists what is uncommitted.
- **`Space B` reopens the files changed since the commit compared last**, on the file opened from it last, or the list of commits when none was compared yet. It is the flavour's `changed_since` item.
- **The settings panel's search finds the rows of its pages too**: `/windows` finds the flavour items row by the Windows keys item on its page, and lands on it, and opening it lists only the items the search holds, under their headings; the annotation modes page is searched the same way, by a field's name, its mode or its TOML key. A row found by its own name still opens its whole page, and `Esc` on the list lets the search go from the pages too.
- **`[lsp."*"]` starts a server in every language**, beside each language's own: a spelling or grammar checker such as `harper-ls` or `typos-lsp` written once reads the comments of every language and plain-text files (`text`) too. `except = ["toml"]` keeps it out of a language whose own server is still wanted, since a language's `command = ""` turns off only its own. Nothing is filled in, and one process serves every language. `ye --health` lists it on its own row.

### Changed

- **The flavour page reads one level at a time**: the basic items, then the other keymap's basic items, then the full items and the other keymap's full ones, each heading of the other keymap naming its level (`only under vim · basic`).
- **The Windows keys in Insert mode are a `full` item of the flavour**: `[keys] flavor = "full"` turns them on, and at `basic` or `off` a `windows_keys = true` line under `[keys.flavor_items]` still does. The settings panel's flavour page lists them among the `full` items, and its "by name only" heading is gone.
- **A commit's row in `:history` shows its short hash where it said `commit`**, right after its time, so the hash is never cut off at the row's end; typing the first letters of a hash finds the commit. In the preview, a rule joined to both walls now separates the commit's hash, author and message from its text.
- **A list of files changed since a commit names that commit and its time in its title**, and says whether it counts from a branch's split point or its tip.
- **A language server a project folder carries itself is used only once you trust the folder**: every language's server is now looked for in `.venv/bin`, `node_modules/.bin`, `.pixi/envs/…` and the like before `PATH`, not only Python's and Mojo's, so a TypeScript server or ESLint installed with the project is found; the first time one would start, yumete asks: `y` trusts the folder, `n` uses the one on `PATH` this time (or none) and asks again next session, `x` never uses the folder's programs and never asks. A copy `PATH` already finds, as in an activated environment, is used without asking. The question names the program's place and says when git shows it came with the repository; it comes only when a server is about to start, or `:format` or `:run` would run a program of the folder's, so a commit message or a manuscript never asks. The answers are kept in yumete's data folder, by the folder's path; `:workspace-trust`, `:workspace-exclude` and `:workspace-untrust` say the same for the current file's project.
- **How to page a float or the sidebar's info is said on the command line, not on its border**: `␣K shows it in the sidebar · C-d/C-u PgDn/PgUp to page`, the paging half only while those keys really move it, so it never names keys that would turn the page instead. The border keeps its count (`16/41`, `2/10`). The sidebar's documentation, diagnostics or change say the same while the keys page them from the text; the character info and the record, which those keys do not page from the text, no longer claim they do.
- **`[ime] start` is described as what it does: it starts yumete with the input method on, in Chinese**. It always did, since a session holds the keys once its table is loaded; the settings panel called it loading the code table.
- **The signature in Insert mode is coloured by this file's grammar, in every language**, the parameter being filled on the selection's ground in bold rather than in gold, so its colours still show. A signature is read as code, never as Markdown: `*mut T` keeps its asterisk. The parameter is marked on a signature written over several lines too, and a signature longer than the float shows the rows from the parameter being filled down.
- **The code in a language server's documentation is coloured as on the page**, in the `Space k` float, the `Space K` sidebar and the panel beside the word the pointer rests on: the signature and any example, by the grammar of the language its code block names, or of this file's language when the block names none. A block in a language yumete has no grammar for keeps the one colour of inline code. A signature that is not quite code, such as Mojo's and pyright's `(function) def …`, is coloured too.
- **A mark on the scrollbar's thumb is drawn softer**, half in the thumb's tint, so the thumb stays one band you can find even with a search hit on most lines; off the thumb a mark keeps its full colour.
- **A kept filter on a picker's list is said under a rule, not lit up**: with `[editor] picker_browse = true`, the count row has a rule above it, filter or not, and a kept filter reads `filter: this · 3/12 · x clears` with only its own words in the text's ink. The reverse-video mark is gone, and the list ends at the same row whether a filter is kept or not.
- **Tabs of files with the same name show the folders that tell them apart**: `ch01/index.md` and `ch02/index.md`, or `a/x/index.md` and `b/x/index.md` when both folders are called `x`, as VS Code and Sublime Text name them. The same names are used in `Space b` and the buffers sidebar; a file whose name is its own keeps the bare name, and so does the status line.
- **A project's `.yumete/config.toml` can no longer set `[lsp.*]` or `[language.*]`**: both name programs, a server started as soon as a file of its language opens and a command run by a key, and a project folder can come from anyone. They are read from the global config only, like the key tables and `[editor] screenshot`; a project file that sets them keeps the rest of its settings, and the startup line names each section it ignored. Move any you wrote in a project into the global config.

### Fixed

- **A keycap emoji such as #️⃣ or 1️⃣ is two cells wide**, as the terminal draws it; the editor counted one, so the cursor and everything after it on the row sat one cell off. Other emoji sequences (a ZWJ family, a flag, a skin tone, a VS16 heart) were already two cells.
- **A file you cannot write opens read-only**, `[read-only]` on the status line, so you find out before typing rather than at `:w`. That was already so for a file nobody may write (`chmod 444`); now it is also so for one you may not, such as another user's `0644` file, and for a file in a folder you cannot write, where a save has nowhere to go. A file that does not exist yet still opens unlocked, and `:readonly off` still unlocks.
- **The empty `::` panel covers the status line**, as it does once it has matches, so it no longer moves a row when the first match appears.
- **An error that ends the editor early gives the terminal back**: raw mode, the alternate screen and the mouse are put back on that way out too.
- **A wiki entry in the sidebar turns its pages with `C-d`, `C-u`, `PgDn` and `PgUp`**, from the text and with the sidebar focused; the keys moved nothing there, and only `j` `k` scrolled it.
- **A config that still has `[editor] ruby_dialects` is told the setting is gone**: the notice was written but a global and a project config merged without it, so it never showed.
- **`[editor] ambiguous_width = "double"` (or `full`, `single`, `half`, `ask`, `terminal`) is no longer reported as a mistake**: the editor already took these words, and the check now takes the same ones.
- **Problems in `[language.*]` commands are listed in the same order every time**, by language and then by command name.
- **Typing in a file with a line of millions of characters no longer reads that line for word completion on every key**: a line past the `:view-long-line` limit gives no words to complete, as it is already not coloured or cut into words. On a 20-million-character Markdown line a key took 0.46 s, and now takes 0.35 s.

## 0.31.0 · 2026-12-04

### Added

- **`[editor] key_menu_delay` sets how long a half-pressed sequence waits before its key menu is drawn**, in milliseconds: the table after `Space`, `g`, `z`, the other groups and a count, and the small box after `f`, `"` or `'`. `0` draws it at once and `-1` never draws it. Once the menu is up, the next level of the same sequence is drawn at once. While the menu waits, the command line names the group (unless the name is only what was typed, such as a count), and its right end shows what has been typed. The keys never wait. The `/` note and the `:` menu do not follow the setting.
- **`[editor] picker_browse = true` walks a picker with keys.** Off, as before, a picker is typed into and every letter narrows its list. On, every picker opens with the keys on its list: `j` `k` move, `g` `G` go to the first and last entry, `Enter` opens, `J` `K` page the preview, and `Esc` or `q` closes the picker in one press. `/` puts `Filter:` on the command line, where `:` and `/` are typed, and typing there narrows the list as before; nothing is drawn over the list, and the caret leaving the picker says the letters go into the filter. `Enter` keeps the filter and `Esc` puts back the one in force before with the entry that was highlighted; both return to the list. A filter in force is a reverse-video mark on the count row (`filter: this · 3/12 · x clears`, naming the key that clears it as bound); `x` clears it, `c` opens the line empty for a new one, and `/` opens it on the filter to go on with it. In `Space e`, `l` goes into a folder and `h` to the folder above, with the highlight on the folder left; `l` does nothing on a file, which only `Enter` opens, or on `../`. `v` and `V` list the highlighted file's history, as `Space v` and `Space V` list this file's. The input method does not compose on the list. A letter that is not bound does nothing. The `::` command list is typed into as before.
- **`[keys.picker_list]` binds the keys of a picker's list** while it has the keys: a command of the list or of the picker by name, a command line, or keys. The reader's lines in `[keys.picker_list]`, then `[keys.picker]`, then the one-key Normal-mode lines that follow onto the list come before the list's defaults; a followed line never takes `Enter`, `Esc`, `C-c`, `q` or `/` there.
- **A key of a picker's list bound to a history command lists the highlighted file's history.** In `[keys.picker_list]`, `:history`, `:history-diff` and `:history-changes` given no path work on the file under the highlight: `H = ":history"`. With `picker_browse` off a picker's keys run as before.
- **`:history`, `:history-diff` and `:history-changes` take a path**: `:history-changes notes/ch03.md` opens that file and lists its history. A file with no history, and a path that is not a file, are said and nothing is opened; `v` and `V` on the list do the same and leave the picker open.
- **`d`, `a` and `r` on a picker's list trash, make and rename files** (with `picker_browse` on, in `Space f`, `Space e`, the recent files and `Space g`). `d` asks in a panel naming the file, or the folder and how many entries it holds; only `y` goes on, and every other key, `Enter` among them, keeps the file. It goes to the system's trash, never away for good. `a` makes a file beside the highlighted one, or a folder for a name ending in `/`; `r` renames it, the caret before the extension; a name that is taken, by a file or a folder, is refused and nothing is replaced, and a change of case renames. A link is trashed or renamed as the link, never what it points to. The working directory and the folders above it are neither trashed nor renamed. The list is changed where it stands: in `Space f` and `Space e` the entry made or renamed is highlighted, in the recent files and `Space g` a renamed row is renamed in place and highlighted and a trashed row goes, and a walk still filling does not bring a trashed or renamed row back.
- **`:file-trash [path]` moves a file or folder to the trash, and `:file-new <path>` makes an empty file or a folder.** `:file-trash` refuses a file open with unsaved changes, closes one open with none, and never deletes for good: on a system with no trash, such as Termux, it refuses. A path is read once, `..` and all, and that path is what is checked and what is moved: `:file-trash a/b/..` trashes `a`.
- **雙行夾注, a note in two small lines.** Write `[馬曰子者男子之通稱]{.jiazhu}` in Markdown, or `<small class="jiazhu">…</small>` in any file. The editor hides the markup and shows the note's words in a quieter ink. The Markdown preview, the PDF made from it and `:export html` set it as a printed book does: the note fills what is left of its line in two small lines and goes on from the head of the next, across the page and down it. EPUB and Typst set each note as one box of two lines, and Word uses its own two lines in one, which importing the file reads back.

- **The mouse resting on a word can show what `Space k` shows**: its wiki entry in prose, the language server's documentation in code, in a panel beside the word. The cursor and the sidebar do not move. Off by default: `[editor] mouse_hover_text = true`, or `:set mouse_hover_text true`.

- **The Windows keys in Insert mode** (`[keys.flavor_items] windows_keys = true`, on at no level): `C-s` saves, `C-z` and `C-y` undo and redo a sentence at a time and stay in Insert mode, `C-v` pastes the system clipboard, Shift with an arrow, `Home` or `End` selects (a drag of the mouse too), `C-a` selects everything, and over that selection typing or pasting replaces it, `C-c` copies and `C-x` cuts. Normal mode is not touched: `u` still takes back the whole Insert.

- **`:history` lists the git commits that changed the file**, as a third block under the unsaved changes and the saved copies, a rule between the blocks: each commit's time, the word `commit`, the first line of its message and its short hash. A file in a repository has them even with `--private` or `history = false`, and before it was ever saved from yumete. Typing `commit` leaves the commits on the list; a row from another year says its year. Renames are not followed, whatever git is configured to do. A commit in which the file does not exist, or which holds something that is not text, stays on the list and says so; nothing of it is opened or put back.

- **`:history-diff` (`Space V`) and `:history-changes` (`Space v`) read the same list two more ways.** `:history-diff` previews how a version differs from what you have now, and `Enter` opens it beside the buffer in the two-column view, where `:diff-get` takes a paragraph back. `:history-changes` previews what a version itself changed, against the save before it or the commit's parent, and `Enter` opens the two side by side, both read-only. In the picker `A-p` goes from one reading to the next and keeps the query and the row, and the list's name says which reading it is in (`history of a.md: each change`); the preview is headed by the two times it compares, and a commit's by its author and message as well. `A-r` puts a commit's text back as it does a saved copy's, with the file's own line endings. The list opens on the version you opened last. The two Space keys are the flavour item `history_keys`.

- **A picker's preview pages.** `C-f` and `C-b` move it a page down and up, and stop at the last rows and at the head; another entry starts at its own head. The text is read whole the first time it is paged and parsed once, so a string that opened pages above is still coloured as a string. A preview that opens at a line (a symbol, a reference) pages on from the rows it shows, through the file. The hint row names the keys only where the preview has more rows than its pane. With the mouse on, the wheel over the preview scrolls it, and the wheel over the list moves the highlight and stops at the first and the last entry. The two keys are `page_preview_down` and `page_preview_up` in `[keys.picker]`.

### Changed

- **The key menu waits half a second before it is drawn.** A sequence typed without a pause, such as `Space z`, no longer flashes the table; a pause brings it up. `key_menu_delay = 0` draws it at once, as before.
- **A file over 1 MB is previewed as plain text.** A picker's preview no longer parses or colours it, reads it only as far as the rows shown, head or page, and shows a line too long for any pane as several rows.

- **A shell line (`:!`, `:pipe`, `:sh`) guesses from all your earlier shell commands**: the grey text after the cursor is the newest one that begins with what you have typed, not the last one only. `→`, `End` or `C-e` at the end of the line takes it and `A-f` takes one word; `Tab` is completion only and no longer takes it, so the list of programs and files and the guess can be on the line together. The panel above the line names these keys, a line apiece. `→` takes the grey guess on the `:` and `/` lines too.

- **Text piped into `ye` or `ye -` comes in without man's bold and underline pairs**: a letter, a backspace and the letter again is the letter, so `man git | ye` reads `NAME` and can be searched. `ye --pager` still draws them as bold and underline.

- **`C-n` and `C-p` no longer turn two thirds of a page in Normal mode under helix's keys**: they are unbound there, as in helix, and keep meaning the next and the previous entry in the completion list, the pickers and the `:` and `/` history. An open float and a table's grid no longer take them either. `C-f`/`C-b` and `C-d`/`C-u` turn the page; to keep the old step, bind `two_thirds_page_down` and `two_thirds_page_up` in `[keys.normal]`. Under vim's keys `C-n` and `C-p` are still `j` and `k`.

- **`COMMAND | ye` opens what is piped in**, as `COMMAND | ye -` does and as helix and Neovim do with no flag. Before, a bare `ye` with a pipe on its input showed a blank screen and took no keys.

- **The settings page's search also finds a setting by words that are not drawn**, as `::` finds a command: `resume`, `continue` or `reopen` finds `session`, whose description now says it does for a bare `ye` what `ye -r` (`--resume`) does.

- **The picker's preview colours a Markdown file as its page does**: bold, emphasis, code spans, links and quotations in their own inks, and a fenced block as code in its language. Before, only lines starting with `#` or `>` were coloured, so a `#` comment inside a fence looked like a heading. A plain text file is previewed plain.

- **In `:history` the preview shows the version's text** and `Enter` opens that version alone, read-only, on a commit as on a saved copy. The word-by-word difference from the buffer that the preview showed before is `:history-diff`, one `A-p` away.

- **A text a two-column view made for itself stays in the view.** The column that shows a saved file, a commit or an earlier version has no tab and is shown nowhere else. With the keys in it, `:history` and its two siblings list the history of the file it is a version of; `:vsplit`, `:hsplit`, `:diff <path>`, `:git-diff <commit>` and `:git-show` close the view and act on that file; `:buffer-close` closes the view, and `:buffer-close-others` keeps the file and closes the others. Closing the file closes the view of it.

- **`:changed-files` is now `:git-changed`**, beside `:git-diff` and `:git-show`, so typing `:git` finds it; `:changed-files` still works as its alias. `Space g` is unchanged.

### Fixed

- **A `:history` list brought back in another file no longer puts the first file's text into the second.** `Space '` reopens the last picker as it was; in another file, `A-r` on one of its saved copies replaced that file's whole text, and `Enter` opened the copy under the wrong name. A list is of one file: its rows now say so and do nothing anywhere else.
- **A picker's preview of a place in a file that is not open reads the file once**, as far as the rows around the place and no further, and keeps them while the highlight stays. It read the whole file again for every row of every frame, which made a list of references into a large file slow to walk.
- **The documentation panel (`Space k`) no longer shows Markdown's marks**: a heading's `####`, the backticks around code and the asterisks of emphasis are left out, and a backslash ending a line is the line break it stands for. A run of code or bold too long for one row keeps its colour on every row it takes. The same holds for the documentation rows and the wiki entry in the sidebar.
- **A picker's preview colours a string that closes below it as a string**: a docstring or a fenced block that opens in the preview and ends past its last row had its words coloured as keywords and numbers. The preview now reads 300 lines past what it shows before colouring.

## 0.30.0 · 2026-12-02

### Added

- **The settings page sets the theme's 24 colours**: custom colours, under colours, opens a page of them, each named by what it paints, such as "headings, labels (dark)" for `gold`, with its `config.toml` key on the description line, a swatch and its value; one you have not set shows the theme's own and says it comes from the theme. Under a borrowed theme such as Dracula, the page says code keeps that theme's own colours. A `#RRGGBB` typed in its cell is written at once, an empty one goes back to the theme's colour, and anything else is refused as the config file would refuse it (#1031).
- **`ye -` opens what is piped in** (#253), as `vim -` does: all of standard input, read before the editor starts, as one buffer with no name that counts as changed, so `:q` asks and `:w NAME` writes it. A file named `-` opens as `./-`.
- **`ye -R` is `ye --readonly`**, as `vim -R` is: every file this run opens is locked, and `ye -R -` opens standard input read-only and unchanged, so `:q` leaves without asking.
- **`ye --pager` is a read-only viewer** (#253) for what a program pipes in, so `GIT_PAGER='ye --pager'` and `MANPAGER='ye --pager'` work, or for the files named: `q` leaves at once, and moving, searching and scrolling are the editor's. The input's colours are drawn as it sets them (the sixteen basic ones in your terminal's own palette, 256 colours and truecolour exactly), and so are man's bold and underline; input with no colours is drawn in yumete's own. A long or slow input opens at once and goes on arriving while you scroll and search (`G` goes to the end so far, `q` leaves at once); past its first 32 MB the rest is not read, so `yes | ye --pager` opens and quits like anything else, and unlocking, writing or closing it stops the reading there. When its output is not a terminal, the input goes through unchanged, as with `less`.

### Changed

- **`ye --shot --html` keeps the terminal's grid** (#1074): every character sits at its own column, two wide where the editor drew it two wide, box lines are drawn rather than taken from a font so they join, and the picture scales to the width it is given; the stylesheet that draws it comes with it, the rows are in the picture's text for a screen reader, and the build line under the picture is gone. The docs site's pictures of the editor are drawn this way by `ye --docgen`.

### Fixed

- **`--shot` reads the readings when a command asks for them**, so `:check-typo`, `:ruby-auto` and the meter work in a picture instead of saying the tables are not installed; a picture that asks for none of them is drawn as fast as before (#1073).

## 0.29.0 · 2026-12-01

### Added

- **`ye --health` says what this machine has of what the editor reaches for** (#300), as `hx --health` does: the config file and whether it reads, where the data and the log are, how the clipboard is read, git, typst and pandoc, each input-method scheme's table, and each language's servers and whether they are found. `ye --health rust` asks about one language; `clipboard` and `languages` ask about one part.
- **`:log-open` opens yumete's log** (#300), read-only at its newest entry: crashes, hangs, a language server that died with the last lines it wrote, and a command the system refused, such as a save that could not be written.
- **`:lsp-restart` and `:lsp-stop` restart or stop the current file's language servers** (#300); a stopped server stays stopped until `:lsp-restart`, which also tries again one that would not start.
- **`:lsp-info` lists this session's language servers** (#300): what each is, the program that runs, how many files it has been told about, and each language without one and why.
- **`:heading-level-up`, `:heading-level-down` and `:heading-level N` change a heading's level** (#1044), in Markdown and Typst: the cursor's heading moves with all its subheadings, so the outline keeps its shape, and with a selection up and down move each heading in it by one. Nothing changes when a heading would leave levels 1 to 6; an underlined title swaps `===` and `---`, or becomes a `###` title below level 2. One `u` undoes it.
- **`ye --import-word` keeps Word's comments and says how many tracked changes it accepted** (#1071): each comment comes right after the text it covers, `他==走了很久==%%批註（王編輯，2026-11-28）：這句太長%%`, the text marked within each paragraph it reaches. The changes are accepted as before, and the file's count is said; `--original` also writes `NAME.original.md`, the draft with every change rejected, to `:diff` against.
- **`:check-typo` lists likely homophone slips** (#1070): two to four characters no word list knows that one character of the same sound turns into a common word, such as 再接再勵 for 再接再厲, with the word or words it may have meant, so `gf` and `]q`/`[q` go to each; `:check-typo book` checks every file of the book. 的/地/得 and 在/再 are left alone, as are look-alike characters and two spellings that are both words, and a spelling used three times or more is taken as meant. It needs 宇浩's word frequencies and readings, and runs only when asked.
- **`ye --import` carries which-key's group names** (#1023): a group such as `{ "<leader>f", group = "file" }` becomes the `label` of that Space table, so the menu names it as Neovim did, when one of your maps landed in it.
- **The settings page shows the current row's long value whole** (#1029): a font list or a long path wraps over as many lines as it needs inside its cell, by display width, and the row grows to hold it; the other rows keep one line ending in `…`.

### Fixed

- **`Space e` standing on a folder previews its entries with icons too** (#1072), in the same column and quiet ink as the list, following `[editor] icons`.

## 0.28.0 · 2026-11-29

### Added

- **`:sort-sections` puts sibling sections in order by their headings** (#1068), in Markdown and Typst: each section moves with its text and its own sections. By toned pinyin read word by word (the default), by code point (`-k unicode`) or by the number in the title (`-k number`, 第十二章 included); `-l 2-3` sorts only some levels, `-r` reverses, `--under` sorts only the sections under the cursor's. One `u` undoes it.
- **`:heading-numbering` numbers a Markdown file's headings by the patterns the file names** (#1069), in its front matter or a comment: `heading-numbering: ["-", "第一章 ", "1. ", "1.1. "]`. Running it again brings the numbers up to date, `:heading-numbering-off` takes them off, and a heading marked `<!-- omit from toc -->` is skipped.
- **A vertical page has a scrollbar along its foot** (#1046), running right to left from the start of the file: the same marks and hovers as the horizontal bar, and dragging the thumb turns the page. With a language server, a row above the paragraph numbers holds each paragraph's problem sign, and resting the mouse on it shows that paragraph's problems.
- **`:view-blame` shows who last committed the cursor's line** (inline blame): author, how long ago and the commit's summary, dim after the end of the line, with the whole commit on hover. Git is asked when it is turned on and when the file is opened, reloaded or saved, never while typing; lines written since show nothing. Off by default.
- **`:changed-files <commit>` lists every file changed since a commit**, tag or branch: committed, not yet committed or untracked, with renames and deletions. Choosing one opens it beside its version at that commit, as `:git-diff <commit>` does. `:changed-files main...` counts from where this branch left main.
- **`[editor] icons` marks each file's type before its name** (#1040) in the file pickers, the buffer list, the sidebar's tree and the tab bar: `"ascii"` writes two letters (`MD`, `TY`, `RS`), `"nerd"` draws a Nerd Fonts glyph (Material Design only, which Yuniversus's 字根 leave alone; a folder gets one too). Off by default (`"none"`).

### Changed

- **`ye --import` opens the imported config instead of writing it** (#1021): it comes up as the file it would be written to, changed and unsaved, with the config check marking it line by line and the import's report beside it; `:w` writes it.
- Opening a table no longer looks for an old `.yumete/tables/*.toml` that names it, and `:w` no longer makes a missing `.yumete/tables/` folder without `!`.

## 0.27.0 · 2026-11-26

### Added

- **A long cell of a table on a vertical page wraps inside its band** (#1005), so the table no longer runs past the foot of the page: short bands keep their depth, the long ones share what is left, and a row whose cell wraps takes several 縱 side by side. `h`/`l` step through them one 縱 at a time.
- **Resting the mouse on the status line's input-method cell names the scheme**, with its series and author when the scheme file gives them.
- **Resting the mouse on a change bar shows what those lines said before the change**, in the gutter of a horizontal page and beside the text of a vertical one.
- **`[editor] table_cell = "fill"` marks the cell under the cursor with a gold ground**, in a table and on the settings page alike, its text and rules in an ink that reads on it; the default `"wash"` keeps the faint ground with two gold rules.
- **`[editor] table_row_lines = N` caps how tall a row of a table's window view (`Space t t`) is drawn** (#1028): a cell of more lines keeps N, the last ending in `…`, and the row under the cursor opens to its whole height. The default `0` sets no cap.
- **A long value on the settings page is typed in its cell on as many lines as it needs, up to eight** (#1029): past the cell's width it takes further lines, broken where a table's cell would break, instead of sliding sideways past the caret; a longer one moves by whole lines to keep the caret's line in sight.

### Changed

- On a vertical page a table is measured whole, so its bands no longer change depth as the cursor moves or the page scrolls, and markup in a cell stays hidden under the cursor.
- On a vertical page a cell typed without spaces (`|甲|乙|`) gets no blank row at either end.

### Fixed

- **A wrapped table column the right edge cuts wraps at the edge**, so the last characters of each of its lines are no longer off the page while the cursor is in another column.
- **With `ambiguous_width = "wide"` every frame stays a rectangle**: each stroke gets the second cell a CJK terminal draws it in, and what a frame holds stays inside its walls. This covers the input method's candidate box, the key menus, the command menu, floats, the question in the middle, the pickers and their preview, the HUD panel, the typing trainer's boxes and the sidebars.
- On a vertical page a table's rules line up with `:view-hanging on` and under `:render full`.
- Moving through a long table on a vertical page no longer slows down with its length.
- **Under vim, `o` on a last line with no line break, then `C-o k`, goes to the line above the new one**, as vim does; it went one line higher.

## 0.26.0 · 2026-11-25

### Added

- **`Space ,` flips the settings of the page while you write** (after `Cmd-,`, which opens the settings in VS Code and Zed): `v` vertical, `f` focus, `t` typewriter, `w` wrap, `z` zen, `1`–`4` pages; `l` line numbers, `r` rendering and `m` light or dark open their values (`l a`/`r`/`n`, `r o`/`b`/`f`, `m s`/`d`/`l`); `Space , ,` opens the settings page. A flavour item (`quick_settings`).
- **The key menus show where each setting stands**: beside a key that changes a setting, its value now (on, off, 相對行號, the number of pages), and in a setting's values the one in force is ticked. `Space z` shows the input method's too: 上屏方式, 候選欄, 預編輯, 輸入預測, the scheme, 每頁幾條, 字集, 單字派, 排序 and 整句字集軌.
- **`:view-zen` leaves the page alone**, as zen modes in VS Code, Sublime and JetBrains do: no status line, tab bar, sidebars or line numbers, the page centred at the wrap width (80 columns when none is set). A mode other than Normal still shows at the right end of the command row; a sidebar shows while the keys are in it. Focus and typewriter stay separate switches. `Space , z` or `:view-zen off` leaves it.
- **`:diff` and `:git-diff` show the two drafts side by side**: the file as saved (or another file, or what git has at `HEAD` or a commit) on the left, with no tab of its own, the buffer on the right, in two columns of one window, line beside line. A line only one side has stands beside faint filler rows, so the lines below stay level as you scroll; changed lines are washed and the changed words marked a step louder. A paragraph split in two or two joined into one is marked with `␊` in both columns: at the end of the line that has the break, and where the cut falls in the paragraph that has none. A line moved elsewhere unchanged is washed in a quieter tint of its own, and the status line says where it was moved from or to. Each column has its title over it and the status line counts the changes (`2/5`). Two texts that differ only in their line endings say so. The same command again closes the view; on a vertical page the page is horizontal while it is open.
- **`:diff-fold` folds the side-by-side view's unchanged stretches** (off at first; `[editor] diff_fold`): each run of three or more unchanged lines is a closed fold, one row in both columns saying how many lines it hides, with three lines kept either side of a change. The folds work as vim's: the caret stands on one and `j`/`k` take it as one line, `zo` `zc` `za` open and close it, `zR` `zM` all of them, a click opens one, a search or a mark that lands inside opens it, and `gg`, `G` and `:N` leave it closed. **`:diff-swap`** puts the old text in the right column; a read-only copy stays read-only there.
- **`:diff-align` pins a line beside a line of the other column**, as vim's `'diffanchors'` and Meld's synchronization points do, when the comparison pairs them wrongly: run it on a line in one column, then on its partner in the other, and the two stand level while the text above and below is compared on its own. A selection pins both its ends at once (its first line and the line after its last), so a function or a hard-wrapped paragraph is one step. The same command on a pinned line takes that point away, `:diff-align off` clears them all. Pinned line numbers are drawn in the marker's ink, a waiting one underlined; points follow their lines as you edit, and the page stays where it is.
- **In the side-by-side view**, `]c` `[c` (`]g` `[g`) go to the next or previous change and stop at the last one; `C-w h` `C-w l` `C-w w`, or a click, move the keys between the columns; vim's `do` and `dp`, or `:diff-get` and `:diff-put`, take a change from the other column or give it, one undo step each. The column of a saved file or a revision is read-only; it can be read, searched and copied from.
- **`:diff-mark` and `:diff-marked`** compare two files: mark one, go to the other, and the marked one goes on the left, both editable (VS Code's names, `:select-for-compare` and `:compare-with-selected`, work too); in the file tree, `m` marks the file under the highlight and `M` compares it with the marked one. The view keeps up as you type.
- **`:preview-lock` keeps a document's preview on it**: the preview stops following you, its tab reads "Preview main.typ (locked)", and the next document you go to gets the following preview. `:preview-lock off` makes it the following preview again, and the old one closes. A session keeps which previews are locked.
- **A file's indent unit is guessed from its own lines when it is opened**, as helix does: two spaces in a Markdown list indented by two, a TAB in a TAB-indented file. `>`, `<`, Tab, Insert `C-t` / `C-d` and the indent Enter carries down use it, under both keymaps; a modeline, `:indent-width` and `:indent-tab` win over it, and a file that shows no clear unit keeps `[editor] indent_width` and `tab_spaces`. `:info` shows the unit and whether the file said so.
- **vim's `:put` and `:delete`**: `:put [x]` (`:pu`) puts a register on lines of its own below the cursor's line or a range's last, `:put!` above, `:0put` above the first, and `"_` an empty line; `:delete [x] [count]` (`:d`) takes the cursor's line, a range's lines (`:3,5d a`) or a count of them (`:d 3`) into a register as `dd` does. `:de` is `:delete` now, as in vim; `:decimo`'s short name is `:dm`, as decimo's own.
- **vim's `.` mark**: `` `. `` goes to where the last change was made and `'.` to that line, as jumps, so ``` `` ``` comes back; `` d`. `` and the like reach it as any mark.
- **vim's `@:`** runs the last `:` line again, with a count that many times, and `@@` after it runs it again.
- **vim's `C-r C-w`, `C-r C-a` and `C-r C-l` on the `:` and `/` lines** put the word, the WORD or the line under the cursor there.
- **vim's `:&`, `:&&`, `&` and `g&`**: `:&` (and under vim `:s` alone) runs the last `:s` again without its flags and `:&&` with them, over a range too (`:%&&`); `&` is nvim's `:&&` on this line, a count taking that many lines; `g&` runs it over every line with the last search's pattern. **`:s//X/` takes the last pattern searched for**, and under vim a `:s` pattern is what `n` looks for next.
- **vim's `g0`, `g^`, `gm` and `g$` go by the screen row** of a wrapped line: its start, its first non-blank, half the text's width into it, and its end (`3g$` two rows down first); after an operator `g$` is inclusive and the rest exclusive.
- **vim's search offsets**: `/pat/e`, `/pat/e+1`, `/pat/s-1`, `/pat/b+2`, `/pat/+2` and `?pat?e` land where vim lands, a line's break not counted; `n` and `N` keep the offset, an empty `/` line keeps it, and `//`, a pattern alone or `*` drop it. After an operator `e` takes the character it lands on and a line offset whole lines (`d/pat/e`, `d/pat/+1`). A `/` in a vim pattern is written `\/`.
- **vim's forced motions `v` and `V`** between an operator and its motion: `dvj` takes characters to the same column below, `dvw` is inclusive and `dve` exclusive, `dVw` takes whole lines, for every operator (`cvw`, `yvj`). `d<C-v>` is not there yet.
- **vim's `=` re-indents code by the syntax tree**, the levels Enter opens, in the file's indent unit: `==`, `=ip`, `=G`, a count and Visual `=`, one undo step. It is not vim's indent scripts, so a line can come out otherwise than in vim; in prose, Python, Mojo and languages with no indent rules it changes nothing and says so.
- **Links in a Markdown preview's PDF work**: in `:export-as-preview pdf` a web or mail address opens, a reference link and a bare URL too; `#heading` goes to that heading, every heading named as the HTML export names it so `book.pdf#heading` finds it from elsewhere; a link to a file opens that path, relative as written. A link that wraps can be clicked on each of its lines, across the page and down a vertical page.

### Changed

- **The word-by-word listing is `:diff-report` and `:git-diff-report`**, since `:diff` and `:git-diff` open the side-by-side view; the save check's `d` opens the view too.
- **`:set` takes `on` and `off` for an on/off setting**, as yumete's own switches do, as well as the config file's `true` and `false`: `:set mouse off`.
- **Each document has one preview, and the preview follows you**: one Markdown and one Typst preview move with the keys to the document they are in, a Markdown file or a Typst book, and keep the last one while you are in a file of the other kind, in a file with nothing to preview, or in a document whose preview is locked, so no document is shown twice. `:preview on` opens it or brings it up, `:preview off` closes it, and bare `:preview` turns it on when the document has none and off when it has one. When a document's last file closes, the following preview moves to another open document of its kind, or closes.
- **A file renamed with `:file-rename` or saved with `:write-as` takes its preview along**, locked or following, its name in the tab line with it.
- **A Typst chapter's preview finds its book on the disk**: the Typst files in the chapter's folder and the folders above it, up to the project root (the folder holding `.git` or `typst.toml`, never above home), are followed by their `#include` and `#import` up to the file nobody names, whether the book is open or not.
- **`:preview-browser` shows the same preview in the browser**: it follows you and `:preview-lock` holds it; the page already open follows to the next document by itself, and from another document `:preview-browser` moves the browser there instead of showing the old page again. **A Markdown file's browser preview is live**: the page is written again a moment after you stop typing and reloads itself.
- **Under vim, `cc`, `S` and a linewise `c` keep the line's leading blanks in prose too**, as nvim's autoindent does in a text file, and add none; with nothing typed they go again on `Esc`.
- **`,` in a range is a span, as in vim**: `:1,40s` and `:1,40sort` take the forty lines from 1 to 40, as `1-40` still does. The list form is gone: of more than two ends the last two count (`:1,5,9s` is `:5,9s`), as in vim.
- **A range reads as vim reads it**: marks at either end (`:'a,'bs`, `:'a,'bsort`), blanks around the `,` (`:1, 2s`), an end left out as the cursor's line (`:2,s`, `:,3s`), and line 0 as the first (`:0,2s`).
- **A range written backwards asks before it runs**, as `:s` did: `:4,2sort`, `:normal`, `:read`; `y` swaps the ends, `n` runs nothing. Under vim a bare range of two ends goes to its last line as written (`:3,7` to 7, `:7,3` to 3) without asking, and one before a `|` (`:7,3|…`) is refused and nothing after it runs, as in vim.
- **Insert `C-o` then `:`, `/` or `?` comes back to Insert when that line ends**, by Enter or `Esc`, as vim does, a `:normal` line too; a command that opens a picker leaves you there.
- **The indent Enter, `o` or `O` carried down goes again when you leave the line without typing**: under vim on Enter, `Esc`, `C-o` or an arrow to another line, as vim does, and `j` or `k` after `Esc` or `C-o` keeps the column it stood in; under helix on `Esc` when that line break was all the Insert wrote, and Enter with only blanks before the cursor breaks the line at its start, in prose too, as helix does. Blanks you typed yourself stay.
- **Keeping the previews where they belong costs nothing while you type**: with many files open, where each document's preview goes is worked out only when a file is opened, closed, saved or renamed, or the keys move to another; after a Typst save the open chapters' books are found with one search of the disk.

### Fixed

- **Under vim, `iw` and `aw` grow a Visual selection of more than one character** from the cursor's end, as vim does (`vjiw`, `viwiw`, `vawaw`); after `V` they take a word charwise, and `C-v iw` takes a word, keeping a block of several lines a block, instead of starting Insert.
- **Under vim, `3v` selects three characters, `3V` three lines, and `V2>` shifts the lines twice**, as vim does; `O` in a block whose cursor's line is too short for the other column leaves both corners where they are.
- **Under helix, `c` over whole lines leaves a line to write on**, as helix does: `xc` retypes the line and no longer joins the next one to it. **`&` lines the selections up column by column**, the second on each line with the second, and refuses a selection over two lines; **`_` over nothing but blanks leaves the cursor** instead of refusing.
- **Under vim, a count before a register's name counts**: `3"ap` puts three times, as `"a3p` does, and counts on both sides multiply (`2"a3p` puts six), as in vim.
- **The block cursor on a line break is one cell wide**, after a Chinese character as after a letter: it took the width of the character before it.
- **Under vim, `o` on a last line with no line break, then an arrow up, keeps the new line**, as vim does; it used to be taken back.
- **The exports read reference links as the preview does**: `[text][label]` is a link to the label's address and the `[label]: address` line is no longer printed; on a web page (`:export html`, `:export-as-preview html`) a bare URL is a link too, and `<name@host>` a mail link.
- **`whitespace = "selection"` marks a space selected alone**: `v` on one blank shows its glyph, as a longer selection does.
- **`:view-wrap-width` and `:view-wrap-height` say when a number was held to their bounds**: `:view-wrap-width 99999` reads "text width: 400 columns (it can only be 8–400)" rather than as if the number had been taken.
- **`::` finds eleven more commands by a word they are not named or described with**: the six `:sidebar-…` commands, `:markdown-footnote-inline`, `:keymap-actions`, `:reload-config`, `:view-wrap-height` and `:which-wrap` had no search keywords (文件树, 侧栏, backlinks, 每列, 跨行…).
- **Text that does not fit ends with `…` instead of stopping at the edge** in more places: rows and notes of the `:` and `::` menus, the sidebar's title, the table detail panel's title and field names, the settings and word-list pages' empty and no-match lines, the replace progress panel (a file name is cut from the left), and the typing-practice page's boxes. Under `ambiguous_width = "wide"` the cut no longer runs one cell past the room.

## 0.25.0 · 2026-11-23

### Added

- **`[editor] mouse = false` leaves the mouse to the terminal**: yumete takes no clicks, wheel or drags, so dragging makes the terminal's own selection. helix's `editor.mouse` and vim's emptied `mouse` come over on import; `:set mouse false` turns it off for this run.
- **`[editor] undo_steps = "sentence"` makes each typed sentence its own undo step**, as if `C-g u` followed it: after `。！？` and any closing quote or bracket after them, and after `.!?` when a space or a line break follows, so code like `a.b` never cuts one. The default, `"insert"`, keeps one step per Insert, as vim and helix do.
- **`[editor] hud = "off" | "basic" | "full"`** keeps the cursor hint's level in the config; `:view-hud` still changes it for this run.
- **vim's `:normal`** (`:norm`, `:normal!`) runs keys as typed in Normal mode, once or on each line of a range or of the selection, with vim's aborts and one undo step for the run. In its range and in `:s`'s, `'<,'>`, `'<` and `'>` name the lines of the last Visual selection when typed outside Visual mode, as in vim; under helix they name the current selection.
- **vim's `gp` / `gP`** put like `p` / `P` and leave the cursor just past what was put.
- **Insert `C-t`** puts one indent width on the line under the vim keymap, and `C-d` now takes one off, both rounded to the width, as vim does.
- **Insert `C-v` reads vim's codes**: `C-v065`, `C-vx41`, `C-vo101`, `C-vu4e2d`, `C-vU…`; `C-v Enter` writes a carriage return, and `C-v` before `Esc` or a Ctrl key writes that control character.
- **A picker's `A-Enter` opens the entry and keeps the picker open**, and every prompt (`:`, `/`, a picker's query) takes helix's `A-b` / `A-f`, `C-k` and `C-r` with a register name.
- **`scripts/build.sh --profile=release-termux` builds with less memory**, with thin LTO, for Termux on Android and other small machines where the full release build runs out of memory (#3, by kimitrois).
- **Resting the mouse on the file name or the language-server cell of the status line, a cut-off message, a cut-off sidebar row, a problem sign or a scrollbar mark shows what the cell cannot fit**: the file's whole path, the language server's details, the whole message, what the marks stand for. Any key, click, wheel or move to another cell puts it away. `[editor] mouse_hover` (on by default) and `mouse_hover_delay` (500 ms) set it.
- **vim's operators take search motions**: `d/word`, `c?word`, `y/word` (Enter ends the line, and the IME types into it as after `/`), `dn`, `dN`, and `dgn`, `cgn`, `ygn` on the match itself. **`gn` and `gN` select the match in Visual mode**, or grow a Visual selection to it, and `.` after `cgn` changes the next match, as in vim.
- **vim's `g*` and `g#`** look for the word under the cursor as `*` and `#` do, inside other words too, and **vim's operators take `*`, `#`, `g*` and `g#`**: `d2*` deletes up to the second match of the word, and the word becomes the last search. In Visual mode `g*` and `g#` grow the selection to the match.
- **`[editor] selection_highlight = true` lights every other copy of the selected text on the screen**, on the faint ground the search panel gives its other hits, inside longer words too, so selecting 中国 also lights the 中国 of 中国人. A selection of blanks only, over a line break or longer than 200 characters lights nothing. `selection_highlight_case` (`respect`, `ignore`, or `by_place`: case told apart in code and fenced blocks, not in prose and comments) and `selection_highlight_glyphs` (書 lights 书) set how copies match.
- **`[editor] whitespace` marks spaces and tabs with a faint glyph**, as VS Code's `renderWhitespace` does: `boundary` (leading and trailing blanks, every tab, and runs of spaces, not the one space between two words), `selection`, `trailing` or `all`; `off` by default. A space shows `⋅` and a tab `⇥` in its first cell, in the indent guides' ink, on both the horizontal and the vertical page; `whitespace_space_character` and `whitespace_tab_character` change them. No-break and ideographic spaces stay with the Unicode alarm.
- **`ye --ansi --shot=WxH FILE` prints the page alone in terminal colours**, without the status line and the other bars, for a preview pane such as fzf's `--preview`.

### Changed

- **Recovery copies are kept in yumete's data directory**, named for the file's whole path, as Neovim keeps its swap files, so nothing is written into the folder you work in. Copies older versions left beside a file are still found and offered.
- **The view at the end of a file stops where helix's and vim's do**: under helix the empty line after the last newline counts, so `gb`, `C-f` and `C-d` land as in helix; under vim `C-e` scrolls on until the last line is at the top, and `M` on the last page lands as in vim.
- **Under helix, `.` after a completion writes the word chosen**, as helix replays the completion it applied, not whatever the list offers first at the new place.
- **A vim macro stops when `J`, `gJ` or Visual `J` has nothing below to join**, so `999@q` ends there; `2gJ` joins two lines, as in vim.
- **A vim block's corner may stand past a short line's end**, so `C-v j l` from `abc` onto `d` is two columns wide, as in vim.
- **Of several pixi environments, a language server is taken from the active one** (`pixi shell`), then `default`, then the rest by name.
- **A bare `:set` on an on/off setting flips it**, as vim's `:set wrap!` and helix's `:toggle` do, and vim's spellings work on yumete's settings: `:set mouse!` flips, `:set nomouse` turns off, and `:set scrolloff?` says the value; any other setting still opens its row in the settings page.
- **Under vim, `df`, `dt`, `cF` and `yT` open the IME as `f` does**, so `dt京` deletes up to 京. **A punctuation mark found by `f` or `t` matches both widths**: `)` stops on `)` or `）`, so `dt)` reaches the bracket in `call(x, y)` with the IME in Chinese mode.
- **`--shot --keys` draws the frame between keys that the editor draws**, so page and scroll keys move the view as they do in the editor.
- **In a `:s` replacement `\r` breaks the line and `\n` puts a NUL**, as in vim: `:%s/。/。\r/g` puts a line break after every 。.
- **`\n` in a `:s` pattern matches a line break**, as in vim: `:%s/,\n/, /` joins each line ending in a comma to the next, and `:%s/\n\n\n/\r\r/` squeezes runs of blank lines. A match starts on a line of the range and may run on past it, a CRLF break counts as one, the marks on the lines it joins go with them, as in vim, unless the pattern is `\n` alone with nothing for it, which joins as `J` does and moves them onto the line above, and `c` asks about the matches it would replace.
- **`[editor] ruler` is now `[editor] tint_past`, and draws no line**: it still tints everything past its column, blank cells too, with wrap on or off. **`[editor] rulers = [80, 100]` puts a faint stripe down each column it lists**, and **`:rules` is now `:rulers`**, which sets them for this session over the config: bare it is 80 and 100, `off` clears them. A config that still writes `ruler` stops at it as at any key yumete does not know.
- **`ye --import vim` and `ye --import nvim` bring every `colorcolumn` column over as `rulers`**, `+N` counted from `textwidth`, and **`ye --import helix` brings helix's whole `editor.rulers` list**; both took only the first column before.

### Fixed

- **Moving the mouse no longer drops a half-typed code** of the built-in IME, and no longer redraws the screen once for every cell the pointer crosses.
- **A vim macro keeps what the IME committed in Normal mode**, so replaying it writes the text again.
- **The wheel no longer scrolls the window where an IME code is half-typed**; other windows still scroll.
- **Under vim, `.` stops at a motion that fails**, as vim's does: repeating `cgn` with no match left changes nothing, instead of typing the rest of the change as Normal-mode keys.
- **Insert `C-r` reads the registers that answer**, `%` (the file's name), `/` (the last search), `.` and `#`, as `"%p` and the others do.
- **Phrase completion offers a repeated phrase when both copies go on with the same character**: after `长江三角洲的…长江三角洲的…`, `长江三角` offers `长江三角洲` again.
- **Wrapping no longer leaves a list marker or a short word alone on its row** when a Latin word glued to 漢字 overflows: `- 甲乙丙…English` breaks before `English`.
- **`>>`, `<<`, Visual `>`/`<` and Insert `C-t`/`C-d` keep a TAB-indented line's TABs** when Tab types spaces, a TAB a level, as `o` already did; a Go file's `\t\treturn` no longer becomes twenty spaces. helix's `>` puts the TAB before the line and leaves the rest of its indent as it was, as helix does.
- **Under helix, a page with an even number of rows keeps one more row below the cursor than above**, as helix does: on ten rows with scrolloff 5, `50gg` shows line 46 at the top.
- **vim's `p`, `P`, `gp` and `gP` on a block replace the block**, as in vim: a block taken goes in as a block, a word on every line of the block, lines below it; `vp` and `Vp` with a block taken put it as a block and as lines, and Visual `gP` puts what it replaced in the register, as `p` does.
- **vim's `gv` selects the last block again**; it said nothing had been selected.
- **vim's `gv` after Visual `r` selects what `r` wrote over**, as in vim; with the character typed through the IME, as it is in the terminal, it reselected an earlier selection or none.
- **vim's `` `< ``, `` `> ``, `'<` and `'>` go to where the last selection began and ended**, and work after an operator (`` d`> ``).
- **A `.` recorded in a vim macro repeats once when the macro plays**; `qadw.q` then `@a` deleted three words, because the keys the `.` played went into the recording too.
- **vim's `C`, `cw`, `ciw` and `s` on an empty line open Insert there**, as in vim; they did nothing, or `cw` changed the next line's first word. `cw` takes the empty line into the register, as `cc` does.
- **A vim `d/word` that takes whole lines leaves the cursor where the next line's writing begins**, as vim does, not in its old column; so do `dn` and `` d`a ``.
- **vim's Visual `gn` that wraps past the file's end puts the cursor on the match's start**, and **`V` then `gn` selects charwise from where `V` was pressed** to the match's end, as in vim.
- **vim's `gn` takes a match of no width**: `dgn`, `cgn` and Visual `gn` on `/^$` act on the empty line, and `/^$` no longer finds the empty line after the file's last line break.
- **A vim block yank or delete fills every register it names as a block**: `"cy` holds the whole block, not its first line, and `"0`, `"1` and `"-` get the block as vim gives it, each put back as a block.
- **A vim block taken over a line that ends before it keeps its columns**: that line comes as the block's width in spaces, as in vim, so the block put back stays rectangular.
- **vim's `$` then `C-v j` makes a block that runs to every line's end**, as in vim, so `d`, `y` and `A` act to each line's end; `h` there steps onto the last character, and `0` is a motion again.
- **A vim mark jump in Visual mode keeps the selection**: `` `a ``, `'a`, `` `< `` and the others move the cursor under `v`, `V` and `C-v`, as in vim, instead of dropping what was selected.
- **vim's `gv` and the `<` `>` marks move with the lines added or taken above them**, for `v`, `V` and `C-v`, as vim's marks do; the operator that ends a selection moves it too, `u` brings back the one the change began with, and each buffer keeps its own.
- **After vim's `p` over a block, `gv`, `` `[ ``, `` `] ``, `` `< `` and `` `> `` name the text put**, as in vim, instead of the block that went; a block's plain `p` leaves `` `] `` on its last character, not past it.
- **vim's `aw` on an empty line reaches the next line's first word**, as in vim: `daw`, `caw` and `yaw` there take the line and that word, and a count such as `d2iw` or `d3aw` counts an empty line as one unit and goes on over it.
- **`\zs` and `\ze` in a search pattern set where the match starts and ends**, as in vim, for `/`, `?`, `n`, `N`, `gn`, `d/` and `:s`: `/a\zsb` lands on the `b`, the next match is looked for from where the last one ended, and `:s` replaces only that part, `$1` still naming the pattern's first group.
- **`:s` over a long line with many matches no longer slows down with every match**: the line is written out once, and a pattern with `\zs` walks it once, not once a match.
- **vim's `/$` on a line's last character goes to the next line's end**, as in vim: a match at a line's end counts as on its last character, so `n` and `N` no longer stand still on it, and `d/$` keeps the last character it reaches.
- **vim's `cc`, `S` and linewise `c` on a line of blanks keep its blanks in code**, as autoindent does in vim, and take them back out when nothing is typed after them.
- **After vim's `p` or `P` over a `v` or `V` selection, `gv` and the `<` `>` marks name the text put**, selected as the selection was, as in vim; lines put into a line start `` `[ `` on the first of them, not at the split.
- **vim's `` `] `` after a put or a yank stands where vim's does**: past a last line of one character after `gp`, at the start of the line after text ending in a line break, and on an empty last line rather than the line above it.
- **vim's `Vd`, `V>` and `V<` leave the cursor in the column it wanted**, as `dd` and `>>` do and as in vim, instead of the first column, a motion inside `V` such as `0` or `w` moving that column; `$` before `V` lands at the line's end, and `>>` counts the column on the screen, as in vim.
- **Insert `C-r` puts a block register whole**, as in vim: the unnamed one as lines, one named by a letter or number as a block from the cursor's column; vim's `C-r C-r` puts as `C-r` does, and `C-r C-o` and `C-r C-p` put as `P` does, lines above the line and a block as a block, with the cursor and `` `] `` just past them.
- **vim's ``` `` ``` and `''` before any jump go to the first line's start**, as in vim, instead of nowhere; pressed again they come back, and `d''`, ``` y`` ``` and the other operators take them as motions.
- **Marks move with the lines added or taken above them**, as vim's do: `ma`, a line opened above, then `'a` lands on the marked line, not the one above it; under vim a lowercase mark on a deleted line is gone until `u` brings it back, and an uppercase one moves to the line after. `gv` and marks stay on a line split before them, by Enter or by a charwise `p` or Insert `C-r` of text ending in a line break, and count a joined line's columns as vim does, and `:s`, `~`, `U`, `u` and Visual `r` over several lines leave them on their lines and columns, moving only those below the line breaks `:s` puts.
- **vim's `"0p` and `"1p` put a charwise yank or delete that ends in a line break into the line**, as `p` does and as in vim: the lone break `ygn` takes on `/^$`, `v$y`, `v$d`, not a line below the cursor's.
- **vim's `2dd`, `2yy`, `2cc` and the other doubled operators with a count do nothing on the last line**, as in vim, instead of taking that line; a count reaching past the end from higher up still takes the lines there are.
- **vim's `d{`, `db`, `dB` and `d(` from a line's first column take whole lines when they land in an indent**, as vim's exclusive motions do and as `d}` and `d/` already did: `d{` from the start of a paragraph's line takes the lines up to the blank line, `db` onto a line's only word takes that line, and `y{` yanks lines.
- **vim's `d2w`, `y2w` and other counted word motions after an operator count an empty line as a word**, as `w` alone does and as in vim: `d2w` from a line's last word over an empty line takes that word and its line break, not the next line's first word too; a count that runs out at an empty last line ends there and takes no line break.
- **A count before vim's `gU`, `gu`, `g~`, `gq`, `gw`, `gc` and `zf` counts**, as in vim: `2gUU` uppercases two lines and `3gUw` three words, instead of one.
- **vim's `2p` over a `v` or `V` selection puts the register twice**, as in vim, instead of once.
- **vim's `ggVGgp` leaves the cursor at the end of the last line**, as in vim, instead of the first line's start: `gp` and `gP` over the whole file have no line after the put to go to.
- **After vim's `o` and `O`, `` `[ `` and `` `] `` name what was typed on the new line**, as in vim: `Go…Esc` then `` `[ `` goes to the new line's start, not the end of the line above, and after `O` `` `] `` ends on the last character typed.
- **vim's `"a` typed in a `C-v` block leaves the block as it was**, as in vim: with its corner past a short line's end, `"ay` yanks the same columns `y` does instead of reaching one column further left.
- **vim's Esc after `V` and `j` or `k` leaves the cursor in the screen column they kept**, as in vim, over wide characters and tabs, instead of the character column `V` was pressed in; and `j` under `V` on the last line stays there instead of reaching the empty line after the file's last line break.
- **After vim's `dd`, `Vd` or `dj` the cursor wants the column it landed in**, as in vim: landing on a tab, `.` or `j` next goes under the tab's end, not to the first column; landing on a short line, under its last character.
- **vim's `p` of a lone line break after the last line of a file with no final line break opens an empty line**, as in vim, instead of only adding the break the file lacked.
- **A register named before vim's `v`, `V` or `C-v` is let go**, as in vim: `"av` then `y` yanks into the unnamed register only; a register named inside Visual mode still names where the yank goes.
- **vim's `""p` puts the unnamed register**, as in vim, instead of nothing; `""y` and `""d` yank and delete into `"0` as well, which the unnamed register then holds.
- **vim macros may play themselves**, as in vim: `qaq`, then a recording ending in `@a`, then `@a` runs until a motion in it fails, instead of stopping after one level; a macro that does nothing but play itself stops at the writing ceiling. A macro played by `:normal` or a key binding inside a macro runs where it is played.
- **A count before vim's `/` or `?` goes to that match**, as in vim: `3/bar` then Enter lands on the third `bar` from the cursor instead of the first.
- **vim's `^`, `_` and `'a` on a line of nothing but blanks go to its last blank**, as in vim, instead of its first column; `d^` there takes the blanks before it.
- **vim's Visual `p` from an empty register still deletes the selection**, as in vim, and says the register is empty: `p` puts what it took in the unnamed register as `d` would, `P` keeps no copy, and a `C-v` block goes the same way.
- **vim's `J` onto a line of nothing but blanks keeps the marks on it**, as in vim: they go onto the joined line at the seam instead of being dropped, or, for an uppercase mark, sent to its first column.
- **vim's `ge` and `gE` from below an empty line stop on it**, as in vim, as `b` does: `dge` there deletes to the empty line.
- **A digit after vim's `g` drops the `g`**, as in vim, and the keys after it start afresh: `g2UU` changes nothing instead of uppercasing the line, and `g2~~` switches two characters.
- **vim's Enter in a code file drops the blanks after the cursor**, as vim's autoindent does: Enter at the start of an indented line moves the line down without its indent, and `cw` then Enter leaves no blank in front of the text carried down. Prose is as before. In Replace mode Enter replaces nothing, and Backspace joins the line back, its blanks with it.
- **vim's `''` after `C-o` goes back to where `C-o` first jumped from**, as in vim, instead of the first line.
- **vim's `o` or `A` Enter on a last line with no final line break, then Esc, keeps the empty line it opened**, as in vim, instead of losing it.
- **vim's `}` and `{` on an empty line next to another go past the paragraph after them**, as in vim, instead of stopping at the next empty line, so `d}` there takes that paragraph.
- **A count before vim's `*` and `#` counts**, as in vim: `3*` goes to the third match of the word, instead of the first.
- **vim's `p`, Visual `p` and Insert `C-r` write the file's own line breaks**, as in vim: lines yanked in a LF file go into a CRLF file as CRLF, and back, instead of leaving it with two kinds of line; a file that has both kinds already keeps the register's as they are.
- **vim's `:40` is no longer a jump**, as in vim: `''` and `C-o` after it go back to where the jump before it came from.
- **`:s …c` no longer asks forever at a pattern that matches nothing**, such as `z*`: it asks once about each place `:s` without `c` changes, then ends.
- **A `|` after a `:s` command's flags runs the command after it**, as in vim: `:s/a/b/ | s/c/d/` makes both changes, one `u` taking them back, instead of refusing the line. After a `c` flag the command waits until the last question is answered. Under vim a `:s` that finds nothing ends the line there.
- **vim's `*` and `#` are jumps, and `:$`, `:+3` and `:-3` go to their line**, as in vim: `C-o` comes back to where `*` was pressed, `:40` and the others keep the cursor's column, one before the first line failing and moving nothing, and `dw`, `D` or `cc` that empties a last line with no final line break leaves that line, empty.
- **Under helix, `:s` and `:'<,'>s` with several selections change the lines of every selection**, as the commands that act on each selection do, instead of only the primary's.
- **vim's `3o` and `3O` open three lines even with nothing typed**, as in vim, instead of one; `3O` writes its copies one below the other and ends on the last, so a copy of several lines stays whole. Insert `C-o` drops the count, as vim's does, so `3o` then `C-o` opens one line.
- **A count of vim's `}` or `{` that runs past the end of the file moves nothing**, as in vim, instead of going to the end; `d2}` whose last hop only reaches the end still takes everything up to it.
- **vim's `C-o` before any jump goes back to the first line of the file opened**, as in vim, whose jump list starts there, instead of doing nothing.
- **vim's `` `[ `` after Insert `C-r C-o` of lines stays at the line and column the Insert began at**, as in vim, instead of the start of the lines put.
- **vim's `@` of a register never set, `@@` with nothing played, `Q` with nothing recorded and `@` of a name no register has fail**, as in vim: they end the macro playing them and the rest of a `:normal` line, instead of letting the keys after them run. A register set to nothing, as `qaq` leaves it, plays nothing and the keys go on.
- **A macro played by a key binding under the vim keys reads its keys as vim's**, as in vim: `"C-q" = "@@bj"` with `x` recorded in `b` deletes a character, in a macro or out of one, instead of selecting the line.
- **vim's cursor keeps its own column under `V`**, as in vim, instead of jumping to the line's end: `l`, `f`, `e` and the rest move it from where it stood, Esc, `o`, `gv`, `<`, `>` and `d` leave it in the column it reached, `$` stands past the last character so `$h` comes back onto it, and `ip` ends at its last line's start; the selection still covers whole lines.
- **vim's `X`, `D`, `Y`, `C` and `R` in Visual mode take the selection's whole lines**, as in vim: under `v` as under `V`, instead of deleting a character, cutting to the line's end or doing nothing; in a block `X` and `Y` take the block, as `d` and `y` do.
- **A motion that fails in a key binding under the vim keys ends the binding**, as in vim: with `"C-q" = "@kJ"` on the first line the `k` fails and the `J` after it does not join, and a macro or `:normal` that pressed the binding stops there too, instead of going on.
- **A key binding that presses itself through a macro stops 100 levels deep and says so**, as vim's `E223` does: `"C-k" = "@@aj"` with `C-k` recorded in `a` ran until the stack ran out, and yumete quit with the unsaved buffers.
- **The keys of a key binding of yours under the vim keys are vim's, as typed**, as in vim: `"C-l" = "@wrQ"` moves by vim's `w`, onto the next line and failing at the file's last character so `rQ` does not run, and `"@$l"` goes to the line's end, instead of being read as the keymap's own keys; your other bindings do not reach them, and a macro they play is read with them. vim's `w` from the file's last character fails, ending a macro or `:normal` there.
- **vim's `` `[ `` after Insert `C-u` or `C-w` is where the cursor stood as the key was pressed**, as in vim, whose Insert starts over there, instead of where the Insert first began. `.` repeating such an Insert, and the Insert after `C-o`, leave it where that Insert began, as in vim.
- **vim's `v`, `V` and `C-v` inside Visual mode switch to their kind of Visual**, as in vim: `Vjv` selects characters from where `V` was pressed, `Vj` `C-v` a block between the two ends, and `v` or `V` in a block characters or lines over its corners, instead of leaving Visual mode or starting again at the cursor; `V` under `V` leaves Visual mode. A block's corner past a short line's end stays there under `v`, so `d` takes that line's break too.
- **vim's `/` in Visual mode puts the cursor on the first character of the match**, as in vim and as in Normal mode, instead of its last, so `v/ow` then `d` keeps the `w`.
- **vim's `*` and `#` go to a word or a Visual selection found only once**, as in vim: the cursor goes to its start and Visual mode ends, instead of staying where it was, still selecting.
- **vim's `*` and `#` on a `C-v` block look for the block's text**, as in vim: its lines, joined by line breaks, become the last search, the block ends and the cursor goes to the next match, or with `#` the one before, instead of the block growing to the word under the cursor.
- **vim's `Vp` from an empty register leaves the cursor at the start of the line**, as in vim, instead of in the column it stood in.
- **vim's `ip` and `ap` in Visual mode grow the selection as vim's do**: `vip` turns to whole lines with the cursor at the start of the last, and `V` on a lone blank line, or a selection over several lines, takes the next paragraph or blank lines from the cursor's end, instead of selecting the same lines again.
- **vim's `:s` with a pattern that matches nothing at the end of a line leaves the line's end alone**, as in vim: `:s/z*/X/g` on `abc` gives `XaXbXc`, instead of `XaXbXcX`; `:s/$/!/` still writes there, and `c` answered `y` each time gives the same.
- **vim's cursor after a `:s …c` walk stands where vim leaves it**: at the start of the line of the last match changed by `y` or `l`, on that line's first non-blank after `a`, and on the first character of the match answered `n` last or left with `q`, instead of after the last match.
- **vim's `~` sets the column the cursor wants**, as in vim: `~j~` switches the character below the one `~` stepped to, or stayed on at a line's end, instead of below where it was pressed.
- **vim's Visual `N` looks back from the cursor**, as in vim, instead of from where the selection began: `/cat` then `vnN` comes back to the first match instead of wrapping round to the last.
- **vim's Insert `C-o` pressed past a line's end comes back past it**, as in vim, when the command leaves the cursor on that line's last character, unless it was `0`, `^` or Home, or wanting a column further right as after `$`: `ox`, `C-o h`, `y` writes `xy`, not `yx`.
- **vim's Visual `*` and `#` look for what is selected when it is one character or blanks too**, as nvim's do, instead of the word under the cursor or nothing.
- **vim's `&` and `\0` in a `:s` replacement are the whole match, `\1` to `\9` the groups, `\&` a plain `&`, and `~` the previous replacement**, as in vim, instead of written as they stand; `$0` and `$1` still work.
- **vim's `R` in a block changes the block's whole lines**, as `V` then `c` would, as in vim, instead of leaving the block and writing over the text from the cursor.
- **vim's bare range before a `|` goes to its line**, as in vim: `:3|s/a/b/` substitutes on line 3 and `:2,5|…` goes to line 5; a range past the last line is an error and the rest of the line does not run.
- **vim's `u` after a change of several whole lines puts the cursor on the second of them**, as in vim, in the column the change began in, counted in bytes as vim counts it, or in the first column when the change began on a closed fold: after `cj`, `3cc` or `Vjc`, instead of on the first.
- **vim's Insert `C-o` pressed past a line's end keeps the column past it**, as in vim: `j`, `k`, `gg` or `dd` onto a longer line types in that column, so `A`, `C-o j`, `X` on `abc` over `abcdef` writes `abcXdef`, not `abXcdef`.
- **vim's `-`, `+` and Enter under an operator begin at the first non-blank**, as in vim: `y-` leaves the cursor on the first non-blank of the line above, and `u` after `d-` comes back there; `gUU`, `guu`, `g~~` and `zf_` on an indented line leave the cursor on its first non-blank, instead of at the line's start or in the column it stood in.
- **vim's `n` after `#` and `g#` searches backward and `N` forward**, as in vim, in Normal and Visual mode, instead of the other way round; `*` and `g*` turn it forward again.
- **vim's `n` and `N` after `*` and `#` search from the cursor**, as in vim: after `*` then `gg`, `n` goes to the first match below the top instead of the one after the match `*` found, and each is a jump `''` comes back from.
- **vim's Visual `n` and `N` after `*` and `#` grow the selection to the match**, as after `/`, instead of selecting the match alone.
- **vim's `gU`, `gu` and `g~` over characters leave the cursor where the text they changed begins**, as in vim, instead of on its last character: `gUiw` then `x` takes the word's first letter, and Insert `C-o gUw` goes on typing in front of the word.
- **vim's `%` and marks in a range before a `|` go to their line**, as in vim: `:%|s/a/b/` substitutes on the last line and `:'a,3|…` goes to line 3; a mark not set is an error and the rest of the line does not run.
- **vim's Insert `C-o` comes back to Insert after `f`, `t`, `F`, `T` and `r`**, as in vim, also when the character comes from the input method or the find fails, and after a register named first, as in `C-o "ayy`, instead of staying in Normal mode or typing the command's keys.
- **vim's `ap` on blank lines at the end of the file takes nothing**, as in vim: with no paragraph after them, `cap`, `dap` and `yap` change nothing, instead of taking the blank lines and the paragraph above.
- **vim's `ap` and `ip` after an operator take their count**, as in vim: `2dap` deletes two paragraphs and the blank lines after them, `d3ip` three runs of lines counting the blank ones, and a count that runs past the file's end changes nothing; the count was ignored.
- **vim's text objects in Visual mode take their count**, as in vim: `v2iw` selects two words, `v2i(` the second pair of brackets out, `v2ap` two paragraphs; the count was ignored.
- **After a vim operator `j` and `k` keep the column the cursor stands in**, as in vim: `$` then `yj` and `j` stays under where `y` left the cursor, instead of going on to the line's end.
- **A vim operator on a closed fold leaves the cursor in the fold's first column**, as in vim: after `yy`, `yj`, `yw` or `gUU` on a fold, and after `zf` made one, `j` and `k` go on from column 1; `d`, `>` and `<` still land in the column wanted.
- **vim's `zF` leaves the cursor on the first non-blank**, as `zfzf` does in vim, instead of in column 1.
- **vim's `u` after a change that changed nothing comes back to where it was typed**, as in vim: `guj` on lines already lowercase, then `u`, no longer puts the cursor on the file's last line.

## 0.24.0 · 2026-11-17

### Added

- **Pickers take helix's keys**: `C-s` / `C-v` open the entry in a split below / beside and `C-t` hides or shows the preview; under the helix keymap `Home` / `End` go to the first / last entry and `C-d` / `C-u` page (under vim the query keeps `Home`, `End` and `C-u` for the caret).
- **`:set key value` (and `:set-option`) sets a setting for this run** without opening the settings page or writing the config, by yumete's key or helix's (`:set scrolloff 3`, `:set auto-pairs false`, `:set end-of-line-diagnostics warning`); a bad value or an unknown key is refused with the reason. `:set key` alone still opens the page on that row.
- **Drag a sidebar's inner border, marked `⣿`, to resize it**: the width jumps between its steps as you drag, to the one that would come out nearest, and stops at the narrowest.
- **Click inside a sidebar to give it the keys**: its frame lights gold, and a click on a row of a list moves the highlight there without opening it; `Enter` opens it as before.
- **Sidebars have a 1/10 step**, so `w` walks 1/10 to 5/10; an open sidebar always keeps at least three columns.
- **Drag the scrollbar**: drag the thumb with the mouse to scroll; it stays under the pointer where you took it. A click elsewhere in the bar jumps the thumb there, centred on the click, and the drag can carry on from it. The cursor stays where it is while it is still on screen and is pushed in from the edge otherwise, as with `C-e`, and a drag that starts on the bar never selects text. Two pages scroll as one spread; clicking another window's bar gives it the keys. A click after scrolling no longer pulls the page back to where the cursor was.
- **`:manual` opens the manual site** (yumete.shurufa.app) in the browser, and the welcome screen lists it; its `Space ?` line now reads `::` search commands.
- **`auto_pairs = "minimal"`** pairs only the three brackets `()` `[]` `{}`, and no quotes. The levels are `off`, `minimal`, `basic` (default) and `full`, in `:auto-pairs`, on the settings panel and through `--import helix`, which also carries a helix `[editor.auto-pairs]` table when it is exactly one of these levels.
- **The scrollbar marks what you are looking for**: after `/`, `n` or `N`, each line with a hit gets a thin azure `▐` in the scrollbar while the hits are counted. The rows of the last listing (`:check-…`, `:diagnostics-all`, `:grep`) mark the lines of the file they point at until the listing is closed. Marks sit on the thumb without hiding it, and when several share a cell the most important wins. `:view-scrollbar-marks changes on` / `problems on` (or `[editor] scrollbar_marks`) add changes since `HEAD` and language-server errors and warnings; they are off by default so the bar stays readable.
- **A scrollbar at the right of every window**: each text window keeps one column where a tinted run shows where the page is in the file and how much of it is on screen, counted in rows (estimated from each line's width at the wrap width), so the thumb keeps one length while you scroll, sits at the top after `gg` and at the bottom after `G`. Its grey is a shade quieter than rules, so it is not mistaken for a closed sidebar's block at the end of the tab line. While everything fits it is only its quiet track, a shade off the paper, so the text never re-wraps as the file grows. A row that fills the window shows its `␊` there, and the cursor after it stands there, instead of on a row of its own. With a centred measure the bar sits in the right margin; two pages share one bar; each window of a split has its own. Markdown and Typst previews show it on their frame. The completion menu's scrollbar is now the same single-width tinted cell, so it no longer doubles in width in terminals that draw ambiguous characters wide. `:view-scrollbar` (or `[editor] scrollbar = false`) turns it off. Vertical pages are unchanged.
- **A page written to a width stands in the middle of the window**: with `:view-wrap-width 50` (or `[editor] measure`), the text and its line numbers are centred with equal margins either side, as in iA Writer or a zen mode. Two pages side by side are centred as one spread, and each window of a split within its own width. Clicks, the caret and the candidate panel follow it. `:view-centre` (or `[editor] centre_measure = false`) keeps the page at the left edge. No width set, or a window narrower than it, changes nothing.
- **`:check-spelling` lists the English words the built-in American English dictionary does not know**, one row per word with its first place and count, so `gf` and `]q`/`[q` go to each; `:check-spelling book` checks every file of the book. Chinese text, code, maths, front matter, link targets, addresses, acronyms and names like `config.toml` are left out, and every word in `.yumete/words.txt` is accepted. It runs only when asked; there are no underlines while typing and no suggestions.
- **`:history` lists this session's unsaved changes above the saved versions**: one row a minute since the last save, with time, characters ±, whether it is the current state, the text on disk or unsaved, and the first line it changed, all with the same word-diff preview. `Enter` on one walks undo/redo to it, so redo still reaches the rest; `A-r` puts it back as one undoable edit.
- **Display maths, typeset where it stands**: under `:render full`, in Ghostty and kitty, a `$$` … `$$` block (Typst `$` … `$`) on lines of its own is drawn as typeset maths in the rows its source takes, and shows its source again when the cursor or a selection enters it. `[editor] maths_in_place = false` turns it off; other terminals, the preview and exports are unchanged.
- **`]q` / `[q` go to the next / previous result of the last listing from any file**, Neovim's keys, under both keymaps: the rows of `:check-names`, `:check-punct`, `:diagnostics-all`, `:git-diff` and the other listings, one press per fix, with a count to skip several; `]Q` / `[Q` go to the last and the first. At the end they stop and say "no more results" instead of wrapping, and `C-o` comes back.
- **Windows "Unicode" files (UTF-16 with a byte-order mark), EUC-JP and EUC-KR open and save back in their own encoding**: they were refused, UTF-16 as a binary. `:encoding` and `:open ++enc=` take `utf-16le`, `utf-16be`, `euc-jp` and `euc-kr`. Every Big5-HKSCS code and EUC-JP's rarer JIS X 0212 characters are written back as they came.
- **Tables recognise `|` as a delimiter**, tried after tab, comma and semicolon, so `sqlite3` output and other `|`-separated text opens as a table; a Markdown table is never read that way. **`Space t t` takes the mark under the cursor as the delimiter**, whatever it is (`^`, `:`, `、`, `|`…), when the lines around it agree about it.
- **`:table-delimiter` in a Markdown or Typst document reads only the lines under the cursor** and remembers nothing, instead of turning the whole chapter into a grid; **`:table-delimiter auto` forgets the delimiter chosen for a file.**
- **`A-j`/`A-k` on a heading move its whole section** past the next or previous section at the same level, as org-mode's `M-down`/`M-up`: the heading, its text and its sub-sections, with a count to pass several, never out from under its parent, folds carried along, one `u` to undo. In the outline sidebar the same keys move the highlighted heading's section. With a selection they still move lines.
- **Pictures chosen in `:files-yazi` go into the text instead of opening**: `![](img/pic.png)` in Markdown (`![](<my pic.png>)` when the path has a space), `#image("img/pic.png")` in Typst, the bare path elsewhere, relative to the current file's folder with `/` on every system. Several pictures go in one per line as one undo step; text files chosen with them open as before.
- **`:file-rename` (`:mv`) renames or moves the file you are editing** and keeps it open: a relative name is read from the file's own folder, missing folders are made, an existing file is replaced only with `:mv!`; unsaved changes stay unsaved, and the recovery copy, local history and recent-files list follow the new name. Links to it elsewhere are not rewritten.
- **`:lg` opens lazygit**, a short spelling of `:git-lazygit`.
- **Local history**: every save keeps a version of the file in the book's `.yumete/history/` (or the data directory for files outside a book), thinned to all of today, one an hour for a week and one a day for sixty days; saves less than ten minutes apart count as one. `:history` lists them with a word-diff preview; `Enter` opens one read-only beside the text, `A-r` puts it back as one undoable edit. `:history-label <name>` names a version and keeps it for good. Off with `[editor] history = false`; `--private` and `remember = false` keep none.
- **`:redraw` clears the terminal and draws it all again** (vim's and helix's name; `:redr` works too): every window, and every preview's picture at its window's size now, for when another program's output is left on the screen. `:preview-redraw` is a second spelling of it.
- **helix's long command names work as aliases**: `:change-current-directory`, `:show-directory`, `:set-language`, `:set-option`, `:run-shell-command`, `:clipboard-paste-after`, `:clipboard-yank-join`; `:x!`/`:xit!` and `:wa!` write over files changed outside, like `:wq!` and `:w!`.
- **A lone Shift tap switches 中/ABC on Windows** (Windows Terminal and the classic console), as it does under the Kitty keyboard protocol elsewhere, with the same rules; the start-up line about the terminal not reporting a lone Shift is no longer shown there. `C-\` still works.
- **vim's `:sort` takes `n` and `u`, and a range in front**: `:sort n` orders lines by their first number (lines without one first), `:sort u` keeps one of each run of equal lines, and `:%sort` or `:2-5sort` sorts the lines it names.
- **`:read !cmd` reads a command's output in** below the cursor line, the cursor on its last line, as vim's `:r !cmd`; `:0read` and `:$read` put a file or output above the first line or after the last, `:5read` below line 5.
- **helix's `".` register** under the helix keymap is the selections' text, so `".p` puts a copy of each selection after it; **`:bnext`, `:bprev` and `:rl`**, helix's spellings, are `:buffer-next`, `:buffer-previous` and `:reload`.
- **`:export docx` (and `ye --export docx`) writes a Word document**: headings in Word's own Heading styles, lists, quotations, tables, code, links, real Word footnotes, readings as Word's phonetic guide, pictures, and the front matter as the file's title, author and dates. Vertical layout and hanging punctuation are not set in it yet, and the export says so.
- **`ye --import-word` turns Word files into Markdown**: a `.docx`, a `.doc`, or every one in a folder, each `.md` beside it or under `--out` in the same tree. Headings only from Word's Heading styles, every paragraph kept as it is, the file's properties as front matter. Needs pandoc; a `.doc` needs LibreOffice or macOS's `textutil`. Never writes over an existing `.md` without `--overwrite`.
- **Chinese word completion offers what your open files repeat**, not only the dictionary's words: `长江` then `C-n` offers `长江三角洲` and `中华` offers `中华人民共和国` when each is written at least twice, as long as it ends on a word, most written first, in the same list as the words. The characters completed are the last ones that go on somewhere, so `位于长江` + `C-n` still finds `长江三角洲`; while typing the list still waits for ⌈N/2⌉ characters (`[editor] word_completion`), and one character alone never brings up a phrase.
- **`:check-names` checks the names in `.yumete/words.txt` as well as the wiki's, and finds a name written in another script or form**: 瀋鶴年 for 沈鹤年 (繁简), 説 for 說 (异体), a compatibility ideograph or Kangxi radical for the ordinary character (兼容字), in any number of characters, beside one homophone as before (同音); each row says which. Look-alike characters are not reported. `:check-names book` checks every file of the book (the Markdown files the links panel reads, the wiki's own pages left out), each row with its file so `gf` goes there. Without the reading table it still runs and says the homophones were skipped; a spelling you mean to keep is let through by listing it in `words.txt`.
- **`--shot` reads the language layer**, so a picture shows Chinese completion and word motions as the editor does once it has loaded.
- **Typing `#` after the page in a wiki link (`[[雨夜#`) lists that file's headings**, found the way `gd` finds the page; `[[#` lists this file's.
- **The character info (`Space n`, `Space N`) gives the Unicode name and the UTF-8 bytes** (`CJK UNIFIED IDEOGRAPH-963B`, `e9 98 bb`) for every character, a name to each code point of a cluster such as an emoji with VS16. **`:character-info` (`:char`, helix's names) opens the same popup**, and **`y` copies the whole answer** as text, in the popup and in the sidebar.

### Changed

- **The mouse wheel moves the page, not the cursor**, as in helix and vim: three notches from the top show line 10 at the top with the cursor pushed to line 15 by scrolloff, a notch back leaves the cursor where it is, and the window under the pointer scrolls its own page in place. A vertical page turns the same way.
- **`C-c` closes the `:` line, `/`, `::` and a picker, as `Esc` does**, under both keymaps, as in helix and vim's command line; the keys after it no longer go into the line.
- **A picker no wider than 72 columns drops its preview**, as helix does, so in an 80-column terminal the list gets the whole box.
- **`:view-diagnostics` takes helix's words** (`disable`, `error`, `warning`, `info`, `hint`) as the config does.
- **The mouse leaves what is behind an open picker or the `:`/`::` menu alone**, a drag selects text only when the press was in the text, the wheel over a sidebar does nothing, and the wheel over a preview window that has the keys scrolls that preview.
- **`C-n` and `C-p` in Insert open the completion list with an entry already written in**, the first or the last, as in vim, under both keymaps; `C-x` still only opens it.
- **Search marks on the scrollbar are azure**, so they show on the thumb as well as on the track.
- **The `` ` `` menu lists case, then width, then 繁/簡**, each conversion named by its standard (simplified → traditional (OpenCC), (mainland standard), (classical standard), (Taiwan), (Hong Kong); traditional → Japanese shinjitai); the stray line about vi's marks at its foot is gone.
- **The sidebar buttons at the ends of the tab line are one cell each, with an ASCII arrow** saying what a click does (`>` / `<`), over the window's first column and its scrollbar column; the cell beside each still takes a click.
- **While a picker is open, every window's status line dims along with the page under it**, and keeps its own mode word instead of switching to `PIC.INS`; only the command row, which shows the picker's keys, stays as it is.
- **The picker is bigger**: nine tenths of the window's width and height (it was four fifths and three quarters), up to 200 columns, so more names and more of the preview show; it still leaves a margin, so it reads as a panel over the page.
- **End-of-line diagnostics are off by default and take `off`, `basic` (errors and warnings) or `full` (every level)**, in `[editor] end_of_line_diagnostics`, the settings page and `:view-diagnostics`, as helix 25.07 and Zed ship them off: a grammar checker tags nearly every line of prose. The gutter marks and `:diagnostics-all` are unchanged; helix's words (`disable`, `error`, `warning`, `info`, `hint`) are still read, so old configs and `--import helix` keep working.
- **`:convert` needs nothing installed**: OpenCC and its dictionaries are built into yumete, so simplified/traditional conversion works the same on every system, Windows included, with no `opencc` on `PATH`, and converts in place at once. `:convert-opencc`, `:convert-opencc-install` and `:convert-opencc-update` are gone. `:convert!` converts vocabulary for Taiwan only; between simplified and Hong Kong it converts characters.
- **Table columns use a wide window, folded or wrapped**: when the whole table fits with room to spare, the columns cut at 32 share the rest of the window's width, never past their widest cell, so a wrapped cell wraps onto fewer lines; a narrower window draws exactly as before.
- **The Unicode alarm marks the same bidi controls as VS Code** (the embeddings, overrides and isolates "Trojan Source" uses, and the left-to-right, right-to-left and Arabic letter marks), and the status line names every marked character from the Unicode data.
- **The whole screen is drawn again whenever the windows move**: a split, a closed, moved or swapped window, a sidebar or a preview opened or closed, or the terminal resized clears the screen once and sends the previews' pictures again, so no window or picture is left at its old place or size. The clear goes out with the new frame, so no blank frame shows in between; typing and scrolling never clear.
- **Word and reference completion are one list under the cursor, with helix's keys**: `Tab`/`C-n`/`Down` write the next entry into the text and `S-Tab`/`C-p`/`Up` the previous one, typing on keeps it, `Enter` keeps it and starts a new line (helix's `Enter` accepts instead), `C-y` keeps it without one, `Esc` keeps it and leaves Insert, and `C-c` (or `C-e`) puts back what you typed. `[[`, `[^`, `](#`, `[@` and Typst `@` open it under the cursor rather than at the foot of the window.
- **The completion list has no border and stands on the status bar's ground**, with a quiet right-hand column (a language server item's kind, file/folder/link for a path, a page's folder, a heading's level and the heading it is under, a footnote's first words), folders in blue with a `/`, deprecated items crossed out, and a scrollbar when it holds more than it shows. The bottom row says `Tab complete · 3/12`.
- **The "dictionary" panel is called character info** (字符信息), since it answers for every character; `:instant-info character` names it (it was `dictionary`). A character other than a 漢字 no longer gets the "not in the decomposition table" line.
- **`:genda-top-chars N` (`:gtc`) types Yume's N most common characters, and `:genda-top-chars M-N` ranks M to N**, in place of `:genda-article`'s three bands; ranks past the end of the list are refused with its length. `:genda-article` is gone: `:genda` does what `:genda-article buffer` did.

### Fixed

- **The completion list no longer crashes the editor in a window narrower than eight cells**, and a custom paper colour of very high saturation no longer crashes the theme.
- **Completing a word typed in front of another word no longer doubles the rest**: `quix` before `end` offers `quixotical`, not `quixend`, and gives `quixoticalend` instead of `quixendend`.
- **The wheel over another window scrolls it in place**: a window opened to show a match keeps its mark and `Esc`, and the outline's place and a pending completion in the live file are left alone; it also works while a sidebar has the keys. Clicking into a sidebar from Insert or an open `:` line leaves it first, so what you type goes to the sidebar.
- **`:history` lists the states you redo after saving as unsaved.**
- **One file in two windows of different widths no longer recounts its scrollbar on every frame.**
- **A macro that recorded `r` with several characters from the input method replays them as one replacement**, and vim's Visual `r` with such a commit leaves Visual mode.
- **`--encoding`'s help and error and `:encoding`'s description list all eight encodings.**
- **Vim keymap: Visual `p`/`P` keeps each side's kind**: over whole lines a charwise register becomes its own line, over characters a linewise register splits the line, `v` on an empty line keeps it, and the cursor lands where vim puts it.
- **Vim keymap: a macro stops at the first motion that fails** (`j` on the last line, `f` or `n` with no match, `w` at the end of the file), so `10@a` no longer writes ten times on the last line.
- **Vim keymap: `.` repeats text pasted during an insert, and a macro replays pasted text as pasted**, without auto-pairs adding closers; Insert `C-v` writes the next character as it is.
- **Vim keymap: `.` after a completed word writes the word**, not the letters typed before it, also after `C-y`.
- **Vim keymap: `p` of an empty line after a last line with no final newline keeps the empty line**, and a block put pads short rows with spaces where text follows.
- **Vim keymap: `u` and `C-r` put the cursor where vim does**: at the start of what the command changed (the line's end after `A`, the first non-blank after `gUU` or `cc`, the column after `>>` or `dd`, the start of a Visual selection), and on the line a redone `o`, `p` or `J` began on.
- **A counted insert with a bracket repeats the bracket after itself**: `3A(x` gives `(x)(x)(x)` as `.` does, not `(x(x(x)))`.
- **On a narrow window the `Space n` lookup keeps one column** and says how many rows are left, instead of two columns whose values were all cut to `…`.
- **Triple quotes and code fences come out as typed**: `"""` no longer gives four quotes and ```` ``` ```` no longer four backticks, and Enter after a fence opener no longer leaves a stray backtick on the line below. A quote typed right after the same quote does not pair, at every level and in every file type.
- **`j` and `k` in a wrapped table cell land at the start of each drawn line**: they cut the cell every 32 characters while the grid wraps between words, so in English notes `j` put the cursor in the middle of a word on the line below.
- **Soft wrap no longer starts a row with a space**: a word that ends exactly at the wrap width moves down with its space, as vim's linebreak does, at a set `:view-wrap-width`, at the window's edge and in two-page view alike.
- **A lone `-` on the command line is refused instead of opening a file named `-`**: `echo hello | ye -` showed an empty buffer that `:w` would have saved as a file called `-`. The refusal points at `ye --readonly <(cmd)`; a file really named `-` opens as `./-`.
- **A macro keeps the Chinese you type through the built-in input method**: `qa` `A` 你好 `Esc` `q` recorded `A<esc>` and typed nothing when played; it now holds `A你好<esc>` and types the characters back, no input method needed. Under the vim keymap a paste from the terminal in Insert mode or at a prompt is recorded too, as vim records it; helix records keys alone, and so does the helix keymap.
- **vim's `p` on an empty line puts the text into that line**, as vim does, instead of at the start of the next one; `P`, counts and the empty last line too.
- **"Your groups now take …" is said once for each project**, not again at every switch between two projects whose `preset` or flavor makes the same key tables take different keys.
- **`--shot` reads no recovery copies**: a draft left beside the file by a session that crashed no longer puts the "unsaved draft found" question on the frame, so the same keys draw the same frame on any machine. The copy stays where it is, and `--private` still offers it.
- **A Typst comment opened inside strong text, after a closing bracket or after two backticks runs on as Typst reads it**: `*so/* …`, `#figure[…]/*` and ``` ``/* ``` used to leave the lines further down a long book coloured as writing while Typst read them as comment.
- **vim's registers and marks, closer to vim**: a delete made with `%` `(` `)` `` ` `` `{` `}` goes into `"1` (and `"-`) however short, and a delete of lines into a named register goes into `"1` too; `d'a` keeps the cursor's column as `dj` does; `>` and `<` set `` `[ `` and `` `] ``; a delete or yank into a read-only register (`"%` `":` `"/` `".`, and helix's `"%` `"#` `".`) is refused whole instead of deleting and keeping nothing.
- **A language's `:format`, a preview server and Typst exports say `typst was not found` when the program is not installed**, as `:!` does, instead of the system's "No such file or directory".
- **`:keymap-actions` leaves out of each keymap's column the keys your config turned into a group**, including the keymap not in force.
- **The language-server cell shows its `?` from the first frame after opening a file**, not after the language data has loaded.
- **`ye --preview` counts in agreeing words** ("1 line", "2 lines") and in your language.
- **`[+]` and `:q` ask whether saving would change the file**: typing a character and erasing it, or undoing back to the last save after any amount of undo and redo, leaves no `[+]` and `:q` quits; changing only the encoding counts as a change; a change someone else makes to the file on disk is never taken as yours.
- **`:` reaches the command line in the middle of a `:genda` segment**, where it was typed into the pad as errors; the clock stops while the line is open. Where the next character to type is a colon, the key still types it.
- **A wiki name inside a link no longer turns gold**: the page or alias of `[[page|alias]]`, a `#heading`, or either half of `[text](url)`.

## 0.23.0 · 2026-11-15

### Added

- **The cell right of the mode word says how the file's language server is doing**: the spinner while it works, then the gutter's marks for the loudest diagnostic (a red cell for errors, `!` warnings, `i` information), blank when all is well or in prose, and a dim `?` when a server is configured for the file (Typst included) but not installed or not running. `:info` names the server, says whether it is running, starting, not found (and what it looked for) or exited, and counts the errors, warnings and information.
- **When Typst downloads a package** for a Typst formula or `:export-as-preview pdf`, the status line names it while it downloads.
- **yumete reads the Yume app's word lists, pinned words and frequency adjustments** (never writing them), re-reads them when the app saves, and `:yume-where` lists them. **New `[ime] learn`, off by default**: turned on, what yumete learns is kept in files of its own, beside the app's, and both are combined while you type (frequency counts are added together). **`:yume-words` (`Space z u`) shows both layers**, the app's read only, and deletes yumete's copy of an entry, with `u` to put it back; its `/` search is typed with the built-in Yume in the language you were in, and `s` shows another scheme's entries without switching the one you type with.
- **`:quit-error` (`:cquit`, `:cq`) quits with exit status 1 or the one given**, so `git commit` aborts when yumete is git's editor. As in vim, **it discards every unsaved change without asking**. **`:reload-all` (`:rla`) reloads every open file**, leaving files with unsaved changes alone unless you add `!`.
- **Single-character mode like the Yume app, in two copies**: character by character (default `both`, characters with words) and whole sentence (default `strict`): `[ime] single_char`, `sentence_single_char`, `word_show`, two settings rows, `:yume-single-char` and `Space z d`.
- **`:genda` is a typing trainer**: segments of the selection, the file, Yume's common characters, or the most frequent Chinese characters of the file, the open buffers, the working directory or the project (`:genda-top`, `-buffers`, `-working`, `-project`), or the whole article (`C-o`, `:genda-whole`), with live marks and the community's score line (errors cost five characters each). Under the built-in Yume it counts keys, key-pair equivalence and hand alternation, and draws characters typed as words in gold; the score line has the peak speed and the longest stay. It can show the next character's code (`:genda-hint`, `C-t`), wait after a segment (`:genda-auto off`) or hold it until a goal is met (`:genda-goal-speed`, `-kps`, `-accuracy`, `-clean`), and drill the missed and the slow characters (`:genda-retry-wrong` `C-e`, `:genda-retry-slow` `C-s`).
- **`:genda` keeps a history**: a results table under the pad (this session's segments newest first, the latest in gold, earlier records dimmed, columns dropped to fit), today's and all-time totals with the streak of days, and `Tab` for the whole history, where `d` deletes the picked record and `u` brings deletions back. After a segment, `Esc` pauses and `y` copies the full score line; the history copies as a line or as TSV with every detail field. `:` over the page shows the command menu, and `q` (or `:q`) closes.
- **`[editor] show_line_breaks` (or `:view-line-breaks`) shows where a line really ends**: a faint `␊`, the mark table cells use, after every line that ends in a line break, so with soft wrap on a real break can be told from a wrapped row. Off by default; it never moves or covers the text, so a line exactly as wide as the window goes without.
- **A preview window has a key table of its own, `[keys.preview]`**: its scroll keys are named commands you can rebind. A one-key `[keys.normal]` line naming a command a preview has follows you in, as in a sidebar: `C-h` to `jump_view_left` leaves the preview and `Tab` to `goto_next_buffer` changes tab. A two-key line such as `Space j` finishes there, and `Esc` lets go of a line left half-typed. Binding `gh` or `j` in the text does not cost the page its `gg` or its scrolling, and vim's `x` still does nothing there.
- **`:export-as-preview pdf` writes a Markdown file exactly as its preview draws it**, into long PDF pages whose text you can select and search: the preview's fonts, colours, line breaks and direction, as wide as the preview's window. A document taller than 200 inches is split between paragraphs, since many readers will not open a taller page; `ye --export pdf` still typesets with Typst.
- **The Markdown preview follows the cursor to the exact line it is drawn on**, however much bold, link addresses or other hidden markup comes before it in a long paragraph, on vertical pages too.
- **New commands from helix**: `:sort` (sorts several selections among themselves, or the selected lines, or the whole buffer; `-r`/`!` reverse, `-i`/`i` ignore case), `:buffer-close-others` (`:bco`, `:bcloseother`), `:buffer-close-all` (`:bca`, `:bcloseall`) and `:write-buffer-close` (`:wbc`; with a path it writes the file there and closes it); helix configs that use them now import.
- **vim's `` `[ `` and `` `] ``** go to where the last change or yank began and ended, `'[` and `']` to the first non-blank of their lines, and an operator takes them as it takes a letter's mark (`` d`] ``).
- **`:git-lazygit` and `:files-yazi` hand the terminal to lazygit and yazi** (the LazyVim preset's `Space g g` runs `:git-lazygit`) and come back when you leave them: lazygit in the current file's repository, asking you to save first (`:git-lazygit!` does not ask), and yazi on the current file, where `Enter` opens the chosen files here. Files changed on disk meanwhile are read again.
- **`:run-in-terminal <command>`** gives any program the whole terminal and comes back the moment it ends, with no key to press.
- **`:decimo` and `:decimo-replace` put an arbitrary-precision value into the text**, with [decimo](https://github.com/forfudan/decimo) installed: `:decimo pi -P 50` at the cursor, on the same line; `:decimo-replace -P 50` evaluates the selected text and puts the value in its place, and `:decimo-append -P 50` keeps it and writes ` = ` and the value after it.
- **An import says where yumete's taken keys went.** When your vim, Neovim, LazyVim or helix maps take one of yumete's `Space` keys, the imported file, the terminal and a read-only report the editor opens the next time it starts list each one and where its command is now (`Space b  open the buffer picker: now Space ,`).
- **On/off commands say what they are now** in the `:` panel, under what they do: `Now: on` in gold, `Now: off` dimmed, for `:vertical`, `:view-focus`, `:sidebar-outline`, `:theme-fill` and the other switches.
- **`:insert-output` and `:append-output`**, helix's names, are `:pipe-before` and `:pipe-after`.

### Changed

- **The stand-in for a Shift tap is `C-\` by default** (`[editor] language_key`), the key Emacs switches its input method with, instead of `C-^`: under the vim keys `C-^` is vim's previous file in Normal mode, so a terminal without the Kitty protocol had no key to switch 中/英 there. While typing, vim's `C-^` still switches.
- **The 中/ABC sign is the last thing a narrow status line gives up**: the scheme's name goes first (`[中]`), and whatever fits again comes back, so a narrow line never shows a blank stretch while something is missing.
- **A long message shortens the paths in it in the middle**, keeping the file name and the sentence after it; what still does not fit ends in `…`.
- **The candidate panel's colours**: the highlighted candidate is a gold bar across the whole panel (down the whole column in vertical layout, the whole cell in the one-row strips), the keys still owed after a candidate are gold, and the numbers and annotations are grey.
- **`[editor] word_completion` defaults to 7**, as helix's `trigger-length`; Chinese characters still take half as many, so 4.
- **The `Space n` character lookup names its rows in the interface language**, and config complaints come in simplified Chinese when the interface is `zhs`.
- **Command arguments are shown in the interface language everywhere**: the `:` menu, `:help commands`, the refusals and the site's command tables say `<line number>` in English, not `<行號>`; the site's generated tables have their headers in each page's language. Config complaints about syntax, table_rules, indent_hint and similar keys, the pipe-in-a-cell refusal, and the mark for a missing table cell are translated too.
- **A refused argument says what the command takes**: the words it accepts, the range (`:indent-width 40` → a whole number from 1 to 16), or the form (`:sort -x`, `:table 3 4 5`); a missing one says what goes after the command, and `:export pdf` points to `:export-as-preview pdf`. **`:settings` + `Tab` completes a setting by the name the panel shows**, in the interface's language. **`page=` and `font=` on a Typst PDF are said to be left out** (a Typst file sets its own page and fonts) instead of being dropped silently, and `:export-as-preview` no longer writes to a file named `page=A5`.
- **An EPUB puts each chapter on a page of its own**, so long books open quickly in a reader: chapters are the top headings (the `##` ones under a single `#` title). The table of contents nests each chapter's headings, links between chapters still lead there, and a footnote stays in the chapter that first cites it.
- **A table is how its window shows the file**: a `.csv`/`.tsv` grid or a `Space t t` table stays a grid, with its own columns, header, scroll and cell, when the keys go to another window, and comes back on the same cell and layer. Two windows on one csv keep their own place, and `ye -r` brings csv windows back as grids. Moving from one csv window to another no longer leaves the first drawn as source with the other table's column ruler and padding.
- **`:outline` opens and closes the outline sidebar**, as `:sidebar-outline` does; `:out` and `:ou` work too. How many heading levels it lists moves to `:sidebar-outline-level N` (`0` closes it, bare reports), and `:sidebar-outline` is among the everyday commands at the top of the `:` menu.
- **Windows without the keys are no longer faded by default** (`[theme] inactive` = 100): every window's status line already says which one has them.
- **Each window has its own status line**, at its foot. The window with the keys shows the full readout; the others show their file name, `[+]` and lock in faded ink, or a thin rule with `[editor] inactive_status = "rule"`. Stacked windows share no rule row, previews lose their frame for a status line, and sidebars reach the command line. The readout is the code point alone. `2/5` (selections), `[CRLF]` and `[3/17]` (search match) appear when they apply. Pending keys, `@q` and `[preview]` move to the command line's right end.
- **Surround under the vim keymap follows vim-surround**: `ysiw(` pads with spaces and `ysiw)` does not, `b B r a` (and mini.surround's `q`) name brackets and quotes, `t` asks for a tag and `f` for a function name (`dst`, `cst`, `dsf`), `2ds(` reaches outer pairs, and `.` repeats a surround, also when the character after `ys` comes from the input method. Visual `S` works charwise, linewise on lines of their own and on each line of a block; `yS`/`ySS`/`ySiw` and `ys` over lines put the marks on lines of their own; a count before `ys` is kept for its motion (`2ysw(`); and the menus after `ys`/`ds`/`cs` list `t`, `f`, `b B r a q` and every bracket.
- **Every command has a yumete name; vim's and helix's are spellings of it.** `:vnew` and `:hnew` are `:vsplit-new` and `:hsplit-new` (`:vne` now works too), vim's `:bd`, `:bdelete`, `:bw` and `:bwipeout` and helix's `:bclose` are `:buffer-close`, `:update` is `:write-if-changed`, `:sh` is `:run-shell-in-buffer`, and `:setlocal` is `:settings-buffer`; the old names still type the same command. `:set` and `:se` are `:settings`, which takes vim's `ft=`, `ts=`, `sw=`, `et` and `tw=` beside a setting's name, and refuses any other word on the status line (`:set nu`) instead of opening the panel; `:setf` is `:syntax`, and takes vim's file type names such as `typescriptreact`. `:tabnew`, `:tabe` and `:tabedit` are gone: a buffer with no name is `:new`, and a file by its name, on disk yet or not, is `:open`'s. The `:` menu lists eight rows fewer.
- **The `:` menu lists the everyday commands first.** `:buffer`, `:count`, `:exit`, `:export`, `:goto`, `:help`, `:open`, `:preview`, `:quit`, `:recent-`, `:replace`, `:search`, `:settings`, `:sidebar-outline`, `:theme`, `:vertical` and `:write` come first, then every other command, each group in alphabetical order; a name typed whole comes before both, so `:e` offers `:open` first.
- **The `:`, `::` and picker menus write their count on the bottom border**, where the other floating panels write theirs, instead of on a row of its own: the menu holds one more row in the same height.
- **The settings panel has a preview group and an export group.** The four preview settings were among the marks and the eight export settings among the files; the character info and the word count on the status line are now with the interface, the final newline and vim's modeline with the files.
- **`:settings` is a table with the text's own foot.** Rules between the setting, its value and where the value comes from, gold either side of the value under the cursor; at the foot a status line with `TBL.NOR` where `NOR` stands, the file a change is written into and how far down the list you are, the keys just above it. The list scrolls as the text does, keeping `scrolloff` rows around the cursor instead of riding the bottom edge; a window under 80 columns drops the groups' column, and one under 24 rows gives the keys one row, `?` showing them all. `/` says `search settings:` on the command row and, after `Enter`, on the status line, as the text's `/` says `search:`. A number or text is edited in its own cell with every key of the text, under your keymap (`CEL.NOR`, `CEL.INS`), the input method included: `Enter` goes in, `c` empties it and types, and `Esc` in Normal or `Enter` writes the value and goes back to the row, one `u` for the whole cell; a value the config refuses stays in the cell with the reason under the row, and one left as it was writes nothing. It replaces the one-line editor on the command row. The cell under the cursor is washed from rule to rule as a table's is at its top layer, one look drawn by the same code; redo is `U` as well as `C-r`, the key row naming the one your keymap uses; `P` puts the register as `p` does, and the key row names `"+p` for the system clipboard.
- **The prompts of `s`, `S`, `A-k` and `A-K` end in a colon in Chinese**, `选出: ` as `搜索: ` does; the gold colour already says the line is a regular expression.
- **Enter on an empty `:` line runs the last command of this session again under every keymap**, as helix's does; under vim's keys it used to do nothing. The empty line shows that command in grey first, as `/` shows the last pattern and `:!` the last shell command. A command from an earlier session is not repeated, so the `:wq` that ended it cannot run again by accident; `↑` still finds it.

### Fixed

- **The vim keymap matches vim where the hands expect it**: `dj`, `d<CR>`, `>j` and the like on the last line fail as in vim; `<CR>`, `+` and `-` stay when they cannot move; `ds` and `cs` reach the next pair on the line; the cursor after a surround and its undo, `'[` and `']` (first non-blank), and `` `] `` after case changes, puts, surrounds, `:sort`, `J` and `u` are vim's; `:sort!` reverses ties as vim does; `"1p..` steps through the numbered registers, and `"-`, `".`, `":`, `"/` and `"%` paste what vim pastes; the pending keys read `ds`, `cs`, `ysiw` and `S`, not helix's names.
- **With the built-in input method on, a letter the surround menu lists** (`md` `m`, `ds` `t`, `ys` `b`) picks that entry instead of starting a pinyin code.
- **`:decimo-replace`, `:decimo-append` and `:pipe` from vim's Visual mode act on the whole selection**: they put the value over one character and could duplicate a line. If the text changes while the command runs, the output is not put in. `:decimo` says it inserted, not replaced.
- **English messages count properly**: "1 file", "2 files", not "1 files" or "file(s)"; `:help commands` writes aliases in plain brackets.
- **With the code shown in the text (`inline_preedit = preview`), the candidate box no longer greys out the first candidate as if it were the code, nor highlights the second one.**
- **A lone Shift switches 中/英 in the settings panel's `/` search** and its `:` line, as on every other prompt.
- **Moving into a window that shows a `.csv` from deep in a longer file, or resuming such a session with `ye -r`, no longer crashes.**
- **The outline sidebar follows the text as you write**: a heading renamed, added, deleted, undone or reloaded from disk shows at once, without saving or moving into the sidebar. In a long document it updates as soon as you pause typing. The buffer list's `+` follows edits and saves the same way.
- **A `.csv` in one window no longer draws the other window's prose as a table.**
- **On Windows, a `:!` line with quotes in it reaches the program as typed**: cmd.exe was handed the line quoted a second time, so `decimo "1+1"` arrived with the quote marks inside its argument. A program that is not installed now says so there too.
- **The command palette and `:keymap-actions` no longer show a key your config turned into a group**: with `[keys.normal.space.f]`, the file picker is not shown on `Space f` any more.
- **A program run with `:!` gets every key typed to it**: the editor used to go on reading the terminal and take some of them. It also gets the terminal as it was, without the editor's keyboard protocol or pictures, files it changed are read again when it ends, and the key pressed to come back reaches the editor, not the system's input method. A program that is not installed says so on the status line.
- **A shell command's complaint on the status line is plain text**: the colours many commands write even into a pipe used to show as escape codes.
- **On Linux, the Markdown preview finds the fonts it is given when a `fonts.conf` puts a face of its own before every match** (`prepend_first`, bound `strong`): fontconfig lists the family's files, and the preview reads them. Chinese characters used to come out as empty boxes, or not at all, and `[editor] preview_font_family` seemed to do nothing.
- **`--shot` reads nothing of where you have been**, as `--private` does, so the same keys draw the same frame on any machine; an empty `:` line no longer showed a command from your own history there.

## 0.22.0 · 2026-11-11

### Added

- **`:keymap-actions` lists the rules**, the editing model each keymap brings (the caret off the line break, `f` on its line, vim's registers, vim's page, vim's jump list…), with what each does under helix and under vim; the actions page on the site lists them too. Page scrolling, the jump list, registers, the indent keys and where a search leaves the cursor are rules now, asked by name, rather than the actions asking which keymap is in use.
- **The `:` lines, shell commands among them, and the searches are kept from one session to the next**: `Up` and `Down` reach what was typed last time, the last thousand of each. A private session keeps none.
- **A Typst preview marks the cursor's line**: gold `▶` `◀` on the frame's two sides, on the line tinymist says the cursor's text is on; out of view, `▲` on the frame's top or `▼` on its bottom points the way.
- **`:setl` (`:setlocal`)**, vim's, sets the same options as `:set` for this file, and on its own says their values.
- **With helix's keys, Enter on an empty `:` line runs the last command again**, as helix does; with vim's it still does nothing.
- **The settings panel's `/` search reads either Chinese script and full pinyin**: 「預覽」 and `yulan` both find 预览字体.
- **A click gives the window under it the keys**: a text window takes the caret where it was clicked, a preview takes the keys as it is (its frame turns gold), and a click in the text takes the keys back from a sidebar.
- **`:preview-redraw` draws the previews again at their windows' size now**, for when a picture is left at its old size after a window moves.
- **`␣wn` opens a new window on a chosen side** (yumete flavour, basic, helix keys): `h` `j` `k` `l` a blank window on the left, below, above or on the right, and `H` `J` `K` `L` one with the buffer picker open in it.

### Changed

- **The jumplist and `:read` are the same under every keymap**: the jumplist keeps a line once, keeps the places ahead when you jump after going back, and opens a closed file again; `:read` puts the file below the cursor's line. Whether `C-o` and undo bring back every selection or the cursor still follows the keymap. The site's new page [What follows your keymap](https://yumete.shurufa.app/reference/keymaps-and-yumete) says which behaviours follow helix or vim and which are yumete's.
- **Some actions and commands no longer change with the keymap**: `gg`, `zf` and Visual-mode `:` are now twin actions, `vim_goto_file_start`, `vim_create_fold` and `vim_command_mode` beside their helix ones, so `:keymap-actions` says what each does; and `C-w w` with a count goes to that window, `:s` leaves the cursor on the last line it changed, and `r`, `gJ`, `zx` and the moves onto a closed fold behave as under vim, whichever keymap is in use. The flavour's `delete_keeps_register` now swaps which keys run `delete_selection` and `delete_selection_noyank` (and `D` and `A-D` with `d_to_line_end`), so each action always does what its name says. Folds by heading and block comments on lines of their own are `[editor]` settings, `heading_folds` and `block_comment_lines`, on by default and no longer turned off by the flavour's level; written under `[keys.flavor_items]` they are still read.
- **`ye --import` no longer carries a theme over** from helix, vim or Neovim: their themes are not yumete's, so a match was a guess. The import says so; pick one with `:theme`.
- **The word count on the status line, and the outline behind heading folds, are worked out again when you return to Normal mode**, not on every key typed, so typing in a long book stays quick (with a fold closed, the outline still follows each key).
- **`:vertical` is one switch**: `:vertical on` sets the page vertically, `:vertical off` across, and `:vertical` alone turns it round. `:horizontal` is gone and says where it went.
- **The word list for completion is read once each time you enter Insert mode**, not on every key, so typing in a long book no longer reads the whole book per keystroke; a word typed now is offered from the next time you enter Insert mode.
- **A preview is drawn in a frame**: thick and gold while the keys are in it, thin and quiet otherwise, so with two previews side by side the one with the keys is plain to see; the status line says `PRV` there too. In a Markdown preview, the page keeps the cursor's part of a long paragraph in view as you move or type through it, and a bar in the theme's gold stands beside the whole line the cursor is in (a paragraph, one list item or one line of code) (in the left margin, or along the top of a vertical page), and when it is out of view one arrow on the frame points the way to it (`▲` or `▼`, or `◀` or `▶` on a vertical page). The window's title line stays where it is.
- **纵中横 (`[editor] tatechuyoko`) is off by default**, so every run of half-width characters on a vertical page is set the same way; set it to 2–8 to stand short numbers across in one cell.
- **A preview opened from a vertical page goes below the text**, where the columns leave room, and beside it on a horizontal page.
- **New windows open below or to the right under every keymap and on any page**: `␣wv`, `␣wnv`, `:split`, `:vsplit`, `:hnew`, `:vnew`, and vim's `C-w s`, `C-w v`, `C-w n`, `C-w f` and `C-w ^`, where vim's keys and a vertical page used to open them on the left or above. Splitting is not a habit of the hands, so it is one behaviour; the other sides are actions of their own (`vsplit_left`, `hsplit_above`, `goto_file_hsplit_above`) for whoever binds them.
- **Keys are spelled in English in every interface language**: `Space f`, as `Esc`, `Tab` and `C-o` already were.

### Fixed

- **Esc in a preview window sets the system's input method aside again**, as Esc in Normal mode does in the text; it used to do nothing there.
- **`o` and Enter in Python and Mojo keep the block's indent**: one level more after a `def …:` or `if …:` line, the same inside the block, at its last line too; a line inside a block used to open eight spaces, and a header none.
- **`C-z` no longer leaves formula pictures or a preview page on the shell's screen**: they are freed before yumete steps aside, and drawn again on `fg`.
- **A new draft carries a `- ` list on to the next line** before it is known to be Markdown; a file set to plain text still keeps `- ` as a dash.
- **`␣wt` turns two windows over the diagonal every time**: the left one goes on top and the top one to the left. A side-by-side pair laid out from the right, as a session saved from a vertical page could hold, used to send its left window to the bottom.
- **With vim's keys, a count on `$` reaches that many lines down** (`2$`, `v2$d`, `d2$`, `2D`), and `c0` or `c^` at the line's start goes into Insert mode in front of it, as in vim.
- **With vim's keys, a mark is an operator's motion**: `d'a` takes the lines from the cursor to mark `a`, `` d`a `` the characters up to it, and `` `a `` goes to the mark's very column (`goto_mark_exact`), where `'a` goes to its line.
- **With vim's keys, Visual `p` puts what it replaced in the unnamed register, Visual `P` replaces too and leaves the registers alone, and `gv` after `V` selects the same lines again**, an indent between them or not.
- **With vim's keys, `.` repeats a Visual-mode change** on as much text from the cursor, as vim does: `vld.` takes two characters twice, `Vjd.` two lines twice, `v$d.` each line to its end.
- **The Markdown preview's picture is made again as soon as its window changes size**, when the terminal is resized or the window moves to another side; it used to stay cut to the old size until a key was pressed.
- **vim's `*` and `#` look for the word under the cursor whole and land on its first letter**, as in vim: `the` no longer stops inside `then`, and `#` from inside a word goes to the one before it. A selection is still looked for exactly as selected.

## 0.21.0 · 2026-11-09

### Added

- **`:export-as-preview` writes a file the way its preview draws it**: what you see is what you get. A Markdown file becomes an HTML page in the preview's fonts, type sizes and theme colours, light or dark as shown now, vertical exactly when the preview is (the text window vertical and `[editor] preview_vertical` on), with `[export] vertical_latin`, `hanging` and `ruby_*` as the preview reads them, code in its colours, quotes, GitHub alerts, `:::` containers and task lists styled as the preview draws them, emphasised Chinese in a Kai face, and formulas drawn in the colour of the text around them, a quotation's or a footnote's included; the page is one file, with pictures referenced as `:export html` references them. A Typst file becomes the PDF of the document its preview typesets, a chapter's book where an open file includes it, compiled by `typst` in the background while you go on writing: the status line says it is typesetting, then where the PDF went or the compiler's first complaint (without `typst` nothing is written); the PDF is made from the files on disk, and the status line says how many open files have unsaved changes; quitting while it typesets stops the compiler and leaves no half-written file, and a file left half-written by a crash is removed by the next export to the same PDF. `:export-as-preview html` and `:export-as-preview pdf` name the format; a path after it names the file, and `:export-as-preview!` writes over one that is there.
- **`:export epub` writes an EPUB book**: the HTML export's text and look packed as EPUB 3, set vertically and turning pages from right to left exactly when the page is vertical, whatever its language. Formulas go in as pictures, and pictures, alone in a paragraph or in a line, go inside the book, one copy of each however often it is shown, a path written as a URL would write it (`my%20pic.png`) read as the preview reads it; the headings make the table of contents. A link to a file beside the manuscript (`[第二章](ch2.html)`), which the book does not hold, keeps its words with the target as their tooltip, as does a link in any scheme but `http`, `https` and `mailto` (`file:///…`), so the book passes epubcheck; links to the web and to mail stay links, and a link to a heading (`[第二章](#第二章)`) leads to it. HTML typed into the text goes in as XML: a tag left open, with nothing to close, or a block such as `<div>` typed in a line of text, where HTML allows none, goes in as the words it was typed as, and a picture written as `<img src="a.png">` goes inside the book, or leaves its `alt` when it cannot be read. Control characters an XML page cannot hold are left out, so a strict reader opens the book. A heading that is only a picture is named in the table of contents by the picture's words, a footnote cited twice gets a second anchor, `<p align="center">` goes in as the style it means, and a tag kept as words with `]]>` in it, or a `&#1;` in an attribute, still leaves a page a reader opens. The language a page is read as comes from its prose, not its code or its links. `ye --export epub` does the same from the command line.
- **Readings in braces, as Denden Markdown, VFM and markdown-it-ruby write them**: `{漢字|かんじ}` puts one reading over the word, and `{漢字|かん|じ}` one over each character when the bars give exactly as many readings as there are characters (with any other count it is one reading over the word, as Denden reads it). A backslash escapes a brace or a bar, and nothing in a code span or a formula is read. In a pipe table a reading's bar belongs to its cell, in the editor, the exports and the preview alike, so `| {雨|yǔ} |` is one cell. It is on in Markdown files and off elsewhere; `:ruby-markdown on` or `off` turns it on or off in any file until the next `:render` or `:ruby-render`, and bare `:ruby-markdown` lays its readings out, or stops reading them once they are laid out. `:ruby-render`, `:ruby` (which edits a reading in the spelling it was written in), `:ruby-format markdown` and `:ruby-auto` know it; `:ruby-auto` writes it when a Markdown file reads no other spelling. The HTML and EPUB exports write it as `<ruby>` and the Typst export as `#ruby(…)`, under `[export] ruby_markdown` (the words `ruby-markdown` and `no-ruby-markdown`), and the Markdown preview draws it, reading the export's `ruby_*` settings.
- **The typeset page beside the text**, as VS Code, Zed and Emacs show a preview: `:preview on` opens it to the right in Ghostty or kitty, drawn by tinymist from the unsaved text and following the cursor to its place on the page, from a blank line to the nearest text. A preview is a tab of its own, "Preview main.typ", listed with the open files and reached with `:b`, the buffer picker, `gn`, `gp` and `ga`; open another file in its window and the preview stays open as a tab. It belongs to one document, following the cursor in that file and in the Typst files under its folder and keeping its place elsewhere, and each document can have its own, several at once; opened from a chapter, it typesets the open file that includes the chapter. Its keys are a PDF reader's under vim, as in Zathura: `j`, `k`, `C-d`, `C-u`, `C-f`, `C-b`, `gg` and `G` scroll the page, `J` and `K` turn to the next and previous page, `5G` or `5gg` turns to page 5. `:q` closes its window and keeps the tab; a preview is a window like any other, so `:q` and `␣wq` beside it close only the window they are in; `:bc` on the preview or `:preview off` closes it. Sessions keep preview tabs. The page is as wide as the window; `:preview-fit page` or `[editor] preview_fit = "page"` shows the whole page. It needs tinymist 0.13.30 or later; with an older tinymist, or in another terminal, `:preview on` opens tinymist's preview in the browser instead, which `:preview-browser` always opens, and `:preview-window` says why the page cannot be drawn.
- **A Markdown file rendered beside the text**, as VS Code's Markdown preview shows it: `:preview on` on a Markdown file opens "Preview notes.md" to the right in Ghostty or kitty, set by yumete itself in proportional type in the export's fonts (your system's by default), with real heading sizes, tables with lines, code in its colours, formulas, images, footnotes, task lists, quotes, `:::` containers and GitHub alerts, a table's caption (Pandoc's `Table: …` or `: …`) over the table, a picture alone in its paragraph as a figure with its caption under it, in the colours of your theme, light or dark. It follows the cursor, keeping the line you are on a third of the way down, and lays the page out again when you pause typing; unsaved text is shown. A picture is drawn again when its file changes, reference-style links resolve, and a table too wide for the page breaks its longest words. Saving from a preview writes nothing and says so, and its status line and picker row name the file it shows. A Traditional Chinese document is set in a Traditional face and a Japanese one in a Japanese face, and adjacent full-width punctuation is squeezed as Chinese typesetting does. It is a preview tab like a Typst file's: `j`, `k`, `C-d`, `C-u`, `C-f`, `C-b`, `gg` and `G` scroll it, `:q` closes its window, `:bc` or `:preview off` closes it, sessions keep it, and several can be open, one a file. Where pictures cannot be drawn, `:preview on` writes the HTML export to a temporary file, opens it in the browser and says why; that page shows the text as it was then. However deep quotes and lists nest, the preview stays up (past 32 levels, what is inside is shown as plain paragraphs), and a paragraph thousands of lines long, as single line breaks make a manuscript, is laid out in one pass on every edit.
- **The Markdown preview is vertical when your text is**: with the text window set vertically (`:vertical`), the preview runs in columns from the right and goes on to the left, set as the vertical export sets a page: Chinese characters upright with punctuation in its vertical forms, curly quotes as corner brackets exactly when the export turns them, on a page in Chinese (quotes round Western words keep their own marks, as clreq has them, and turn on their side as a browser turns them), a half-width mark on its own standing or turned as the export's page sets it (`×` and `±` upright), no stop or closing bracket at the head of a column (a stop hangs below the column under `[export] hanging`), every column of a paragraph but its last filled to the foot, Latin letters and digits as `[export] vertical_latin` says (`turn` or `jlreq`), formulas turned on their side (a display formula on a column of its own, two characters from its head), tables read as columns from the right with the header on the right and the caption beside them (a table with more columns than the page holds goes on in a second band to the left, a long cell wraps, and a long word or address in a cell is broken to fit it and a turned formula in a cell scaled down to fit it, so no cell is past the foot), a picture alone in its paragraph upright with its caption beside it (measured from its file's header, so a large picture is not drawn at full size first), and readings to the right of their characters. Code is turned on its side whole, Chinese in it too, as the export turns it: inline code as one turned word under `turn` and `jlreq` alike, and a code block in its colours and on its ground, each line running down the page and the next to its left, a line longer than the column going on two characters in after a small hook. It follows the cursor to the left; `j`, `k`, `C-d`, `C-u`, `C-f` and `C-b` move along the page, and `h` and `l` move a column to the left or right. `:preview-vertical off`, or `[editor] preview_vertical = false` in the settings panel, keeps the preview horizontal; it is on by default. Front matter is framed as wide as its lines.
- **The typeset Typst page in the theme's colours**: `:preview-theme on`, or `[editor] preview_theme = true`, draws the paper of a Typst preview in the theme's background colour and black in its text colour, in light and dark themes, with coloured parts keeping their hue. Off by default: the page as printed. The Markdown preview is always drawn in the theme's colours.
- **The Simplified Chinese lesson**: `:tutor` in a Simplified interface opens the lesson in Simplified; the Traditional one is made from it.
- **What you yank lights up for a moment**, as nvim's `vim.hl.on_yank` does: `[editor] yank_flash = true`. Under helix's keys, where the copy stays selected, it is drawn reversed over the selection. It helps most under the vim keys, where `yap` or `yis` copies text you never saw selected. Off by default; `ye --import lazyvim` turns it on, as LazyVim does, unless your config turns LazyVim's off.
- **`TODO:`, `FIXME:` and `NOTE` stand out in comments**, in the diagnostics' colours and with helix's lists of words (blue for `TODO` and `NOTE`, amber for `HACK` and `WARN`, red for `FIXME` and `BUG`). In code comments, and in Markdown and Typst comments; never in body text.
- **`gS` splits a pair of brackets into one item per line, and joins them back**, as mini.splitjoin does: `[a, b, c]` becomes three lines one indent in, and `gS` again puts it back on one line. Commas inside nested brackets and strings are left alone. A flavour key in both keymaps; `:split-join` does the same.
- **`ye --import vim` and `ye --import nvim` bring over your vim or Neovim config**, and `ye --import lazyvim` now brings your own maps and options on top of LazyVim's Space menu; `ye --import nvim` on a LazyVim config does the LazyVim import. yumete starts your editor headless on a copy of its config in a temporary directory, so your config, plugins and lock files are never written to, and reads what it set: only what you changed from the editor's defaults, and only what translates for certain. Settings such as line numbers, tab width, indent, wrapping, the ruler, scrolloff and smart case come over, with the colour scheme where yumete has its family; maps go under `[keys.vim.normal]`, `[keys.vim.select]` and `[keys.vim.insert]`, Space-leader maps as groups of the Space menu with their descriptions as labels, and the Space keys they take over listed under a heading of their own with what yumete had there. Vim's `vnoremap > >gv` and `< <gv` become `indent` and `unindent`, which keep the selection, and a map of the Space key itself leaves the Space menu alone. A map to a Lua function of your own, an expression, a plugin's own key or an Ex command that uses `%`, `#` or a shell (`:w !sudo tee %`) is listed at the end of the file instead, one line a map, as is anything else that did not come over. A config that stops at an error part way says so at the top of the file, since what it sets after the error was never read. It needs Neovim 0.9 or Vim 9.0, and gives up after 10 seconds; without Neovim, `--import lazyvim` writes the Space menu alone and says why. Whatever your editor starts goes with it, a detached job too, and so does the copy, also when you press Ctrl-C, kill the import or close the terminal (on Windows only the editor itself is stopped); git run by your config stays inside the copy. A link that leads back up the config is copied as a link, a link to a folder outside the config is left out and named, and a config too big to copy in 10 seconds, or of more than 200,000 files or 40 levels, is reported as such. A `NVIM_APPNAME` that Neovim itself refuses (an absolute path, `..`, a leading `~`) is refused before anything is copied, and the copy writes only inside its own directory, which only you can read.
- **`ye --import lazyvim` carries the mini.surround extra**: when `lazyvim.json` lists it, `gsa`, `gsd` and `gsr` become vim-surround's `ys`, `ds` and `cs`, and Visual `gsa` wraps the selection.
- **Indent guides in code**, as helix draws them: `[editor] indent_guides = true` puts a rule at each level of a line's leading blanks, and the rule of the block the cursor is in is darker. The character, how many outer levels go without a rule and the darker rule are settings of their own (`indent_guides_character`, `indent_guides_skip_levels`, `indent_guides_scope`). Off by default; `--import helix` carries helix's `[editor.indent-guides]`, and `ye --import lazyvim` turns them on, as LazyVim draws them, unless your config turns LazyVim's off.
- **A language server can be given settings**: `config = { … }` on an `[lsp.<language>]` entry, as helix's `[language-server]` `config`, sent as its initialization options and used to answer what it asks for. The CSS, HTML and JSON servers now start with formatting on, as in helix, and `--import helix` carries each server's `config` from `languages.toml`.
- **`:align` lines up the selected lines on a sign**, `=` when none is given, as mini.align does: the parts before it padded to one width (a Chinese character counts two), and a run such as `+=` or `=>` taken as one sign. A full-width sign such as `：` takes no spaces round it, and the padding before it is in full-width spaces. It is the way under the vim keys; under helix's, `s=` then `&` does it too.

### Changed

- **The preview has commands of its own**: `:view-preview` is now `:preview`, with `:preview-window`, `:preview-browser`, `:preview-fit`, `:preview-theme` and `:preview-vertical` beside it; `:view-preview` says where it went.
- **The settings panel writes each change at once, and `u` takes it back.** A switch flipped, a choice picked or a value confirmed is written into the config file straight away and takes effect, a number set to 0 (no indent, the window's width) or reset with `r` too; `u` writes the file back exactly as it was, comments and all, and `C-r` writes the change again, on what `u` wrote; a file changed outside since keeps that change, and a file `u` takes away is said to be removed, not written. There is no `:w`, no "unsaved" and no question on leaving: `q` closes the panel, from a choice's list too; `Esc` puts away a list, a page or a search but never closes the panel. `:` opens a line that takes everything typed up to `Enter`: `:q`, `:wq` and `:x` close the panel as well, `:settings <name>` or `:set <name>` goes to that setting, and anything else is answered that the panel takes no commands; the input method stays out of this line, as out of the editor's own `:` line. The keys mean the same on every row: `j` `k` `gg` `G` move through one list in which the group names are headings, `h` and `l` go to the group before or after, as the column on the left lists them (a row that opens a page opens on `Enter` or Space), `/` searches every setting by name, description or TOML key as you type, landing on the setting the search names (`/theme` is the theme, not the first row that mentions it), `Enter` changes the row (a switch flips, a choice opens a list with what each value means, and a theme is tried as you move through it and put back when the list is left by `Esc` or a click elsewhere; a number or text opens the `:` line's own editor, with its keys, a paste at the caret and `C-^` for the input method, its candidates shown over the panel and its `[中 …]` or `[ABC]` tag kept clear of the value and the caret), Space flips a switch or steps a choice (on a number or text it is `Enter`), `r` resets the row to the layer below (it replaces `d` and its three names; `Enter` also replaces `i` and `c`, and the two panes are one list), `p` and ⌘V put a register or the clipboard in place of the value, `y` copies the value, `Tab` switches between the global and project files, both always shown as tabs, and `e` opens the file at the setting's line. Each row says where its value comes from and whether the other file sets it too, a `*` marks the rows the file you are editing sets, the line under the list says what the setting takes and its default, and the key row changes with what you are doing; the message row under it is on the panel's ground, not a darker band. A config file changed or deleted outside while the panel is open is read again, and the panel says so once. `:settings <name>` opens the panel on a setting, by its TOML path, completed on the `:` line, or by its name as the panel shows it, spaces and all, in any of the interface's languages.
- **The HTML and EPUB exports read Markdown as the preview does**: GitHub alerts (`> [!NOTE]`) and `:::` containers come out as callouts in their colours, front matter in a frame (in the Typst export too), code blocks in syntax colours (fenced with backticks or tildes, three or more, closed as CommonMark and the preview close them), links as links (a target in angle brackets may hold spaces), pictures in a line as pictures sized to the line (one written with no words, `![](a.png)`, too), a table's caption (Pandoc's `Table: …` or `: …`) over the table, a picture alone in its paragraph as a figure with its words as the caption (the Typst export writes a captioned table as a `#figure`), code blocks indented four spaces or a tab as code, and task lists (`- [ ]`, `- [x]`) with their boxes. An HTML block, a line opening with a block's tag such as `<details>` or `<div>` up to a blank line, goes in as it was written, and an entity such as `&nbsp;` or `&hellip;` is the character it names, in the Typst export too, except in code. Each heading takes the anchor GitHub gives it, its words in small letters with `-` for a space (`## Hello, World!` is `#hello-world`, `# 第二章` is `#第二章`, the same words again `-1`), so a link to it leads there. The Typst export writes a task's box as ☐ or ☑, and closes a code block left open, one in a quotation before the quotation ends. A footnote cited twice gets a second anchor (`fnref-1-2`), a footnote named with `&`, `<` or `>` is found, and a table is as wide as its header row, as in GFM: extra cells are dropped, a short row is filled out, and a bare `|` over a rule is no table.
- **An export is set by its own settings, never by the editing window**: `[export] vertical`, `hanging`, `ruby_html`, `ruby_typst`, `ruby_markdown`, `vertical_latin`, `page` and `font_family`, all in the settings panel, decide how an HTML or EPUB export is set; `:vertical`, `:view-hanging`, the column length, `:ruby-html`, `:ruby-typst`, `:ruby-markdown`, `tatechuyoko` and `:render` only change how the draft looks on screen (`:export-as-preview` alone follows the preview, so it is vertical when the preview is). The Typst export, and so `ye --export pdf`, is set on the paper `page` names, in the fonts `font_family` names and with the `ruby_*` settings, where it used to be A4 in Source Han Serif; `vertical`, `hanging` and `jlreq`, which Typst cannot set, are reported on a Typst or PDF export rather than ignored. Each setting is also a word for one export, on `:export` and on `ye --export` alike, in any order before the path: `:export epub vertical jlreq page=A5 book.epub`, `font=Songti`, or `font='"Songti SC", serif'` quoted whole for a list with a space or a comma in it; a word ending in a comma is reported, not read on into the next word. A misspelt word is reported rather than taken for a file name; a file with no extension is written as a path, `./notes`. The page has no fixed measure any more: lines fill the window across, columns fill it down, and print is set in 10.5 point on the paper `page` names, where it used to be worked out from the column length.
- **The vertical HTML and EPUB exports look like a printed vertical page**, and how they set Latin text is a setting of its own, `[export] vertical_latin`, in the settings panel; the terminal's `tatechuyoko` and `:render` no longer reach the export. `turn` (the default) turns every run of half-width letters and digits on its side, with the marks joined to it (`5%`, `don’t`) turned as one; `jlreq` sets them as JLREQ and clreq do: words turned, capitals and single letters upright one to a square (a letter with a mark joined to it, `x.` or `(x)`, stands as the letter does, a letter with an accent written apart from it stands whole, and `x, y` is two letters), one digit upright, two digits across in one square, longer numbers turned, and a number with its unit set one way as a whole. On a Chinese page curly quotes round Chinese become corner brackets, `“”` as `『』` and `‘’` as `「」`, and quotes round Western words keep their own marks, as clreq has them; a pair holding only marks, digits or code (`“……”`, `“1949”`) follows the text round it. A table is a vertical table, its rows read as columns from the right with the header on the right and its caption (Pandoc's `Table: …`) beside it, a long word or address in a cell broken to fit and a formula in it held to the cell; a picture alone in its paragraph is a figure, upright, with its text as a caption beside it (two pictures on a line are two pictures in the line), and an EPUB carries the picture inside it. Code is turned on its side whole, Chinese in it too, inline code under `turn` and `jlreq` alike; in a code block each line runs down the page and the next is to its left, and a line longer than the column wraps at its foot and goes on two characters in, after a small hook, and what you copy is the code as written. The page opens at its right edge and scrolls left.
- **The HTML, EPUB and Typst exports ask for the fonts you name**: `[export] font_family`, a font list written as VS Code's `markdown.preview.fontFamily` is, so that line can be pasted in; the default is VS Code's, the system's own fonts. The Typst export leaves out CSS's words for the system's fonts, such as `serif` or `system-ui`, so with the default list Typst sets its own type and falls back to the fonts you have. The Markdown preview beside the text and `:export-as-preview` are set in the same fonts, the CJK face of the document's writing system after the ones you name, unless `[editor] preview_font_family` names others for the preview alone (empty, the default, follows `[export] font_family`; `:export` never reads it). The HTML and EPUB exports used to ask for Source Han Serif or Noto Serif CJK, and Georgia for English, and the Typst export for Source Han Serif.
- **TeX formulas in an HTML or EPUB export are drawn**: Markdown's `$…$` and `$$…$$` come out as pictures drawn by RaTeX and sized to the text, instead of as raw TeX. A `$$` block on lines of its own is one formula. On a vertical page a formula is turned on its side, the picture turned in the bitmap so every browser and reader shows it alike, and a formula on a line of its own stands two characters in from the head of its line; under `jlreq` a single letter or digit and a numeric fraction such as `$\frac12$` stand upright. A formula that cannot be drawn stays as written.
- **Markdown formulas in the float under the cursor no longer need the `typst` command**: TeX such as `$\frac{a}{b}$` is now drawn inside yumete by RaTeX, with KaTeX's fonts built in, in well under a millisecond, and Chinese inside `\text{}` is set in the same CJK font Typst formulas use. Typst formulas still go through `typst`. On Linux without a Noto CJK or WenQuanYi font in the usual places (or `RATEX_UNICODE_FONT` naming one), Chinese in a TeX formula shows as empty boxes.
- **The `Space e` explorer shows hidden and ignored files at first**, as helix's file explorer does; `Space f` still skips them. `A-h` cycles through what is skipped.
- **The interface wording, reviewed**: shorter, plainer messages in English and Chinese, mainland vocabulary in the Chinese, and common terms such as 选择器 for a picker. The Traditional interface now follows the mainland standard glyphs (説 内 吴 rather than 說 內 吳) and drops Taiwan wording such as 檔案 and 選單.
- **Typst is coloured by its grammar**: a Typst file's tokens now come from tree-sitter-typst, as code files' do, reparsed as you type (a long book in pieces, and what changed read again from the edit on, so a keystroke in a book of a megabyte costs a few milliseconds), so a method, a show rule's element, a shorthand such as `---` or `...`, a reference's supplement and the parts of a formula each take their own colour, as Typst's own highlighter gives them (a field such as `it.body` keeps its object's colour, `#` takes the colour of what follows it, `none`, `auto`, `true` and `false` are keywords, and in a formula a number, `+`, `=` and brackets are text, a symbol such as `pi` or `sum` is drawn as a call is, and `^`, `_` and `/` are operators). A comment inside a comment is read as Typst reads it, so a chapter put inside `/* … */` with a note of its own is comment to the last `*/`, and a raw block tagged `typ`, `rust` or any language yumete reads is coloured in that language. Where yumete's own reading of the page went wrong, as after a four-backtick raw block or a ```` ```typst … ``` ```` inside a line, the colours are now right. Which lines are prose and which are code, what is hidden, `:render`, readings and wrapping are read as before, except that raw text is now read by Typst's rules: it opens and closes in the middle of a line too, at a run of as many backticks as opened it, and a single backtick runs on over lines, as it does in Typst; a backtick or a bracket inside an equation, in writing or in code (`#let x = $a ` b$`, over lines too), is the equation's, as Typst reads it. A stray `*/` in writing is text, as Typst reads it, and opens neither strong text nor a comment. Code in a template is coloured as code on every line: inside a code block such as `#let style(body) = { … }`, `set` and `show` rules, calls, strings, numbers and comments take their own colours down to the closing brace, past blank lines, and the writing inside a `[…]` there is drawn as writing, where the body used to be one colour down to its first blank line and plain text after it. A ```` ```typ ```` fence in Markdown is coloured too. Themes without prose colours are unchanged, and `:view-code off` draws Typst code in one colour, as it draws fenced code.
- **Inline code's backticks are drawn in the code's colour**, in Markdown and in Typst, as Typst's own highlighter draws them, wherever they are shown; they used to be grey like the other marks. Fence lines and the borrowed themes' own colours for backticks are as they were.
- **`zht` is the name of the Traditional interface language**, beside `zhs` and `en`; `zh`, `tc` and `sc` still work.
- **A switch typed on its own turns its setting round**, as in Emacs: `:view-focus`, `:readonly`, `:yume` and every other command that takes `on` or `off` flips with no word after it, and says which way it went; `on` and `off` still name the state. `:ruby-html`, `:ruby-typst` and `:ruby-markdown` turn round whether their kind of reading is read, at every `:ruby-render` level. Commands that take a value, such as `:view-margin` or `:sidebar-outline-level`, still say the current value when typed on their own. `toggle` is no longer a word.
- **`:view-wrap` turns wrapping on or off, and the width has its own command**: `:view-wrap-width 50` wraps at column 50, `0` at the window. `:view-wrap-vertical` is now `:view-wrap-height`. With no number, both say the current value.
- **One command for each sidebar panel, and each one is a switch**: `:sidebar-explorer`, `:sidebar-buffers`, `:sidebar-outline`, `:sidebar-search` and `:sidebar-links` open their panel with the keys in it and close it when it is showing (`on` and `off` say which); `:sidebar-info` does the same for the right sidebar and leaves the keys in the text. `:sidebar <panel>` and `:wiki-panel` are gone.
- **`:sidebar-outline-level N` lists the headings down to level N**; `:sidebar-outline-level 0` closes the outline, and `:sidebar-outline-level` on its own says whether it is open, how deep it lists and how many headings that is. It replaces `:toc`, and going to the Nth heading by number is gone: pick it in the outline.

### Fixed

- **`:bc` goes back to the file this window showed before**, as helix does, where it used to show the next tab in the list, which could be a preview open in the window beside it.
- **The settings panel takes the mouse.** A click, a drag or the wheel with the panel open used to move the caret, select or scroll in the document behind it; now a click picks a setting, a group or a value in a list, the wheel moves through the list, and nothing reaches the document. Commands no longer run unseen behind the panel either: `:e` used to open a file nobody could see.
- **The settings panel no longer writes a value yumete would refuse.** Enter on a number or a piece of text checks it against the config's own rules, and a choice is picked from a list of the values there are: a number has to be inside its range (`99` for a setting of 1 to 4 is refused, not quietly turned into 4; `abc` is refused, not quietly dropped), a paper size or a key has to be one the loader reads, a font list or candidate numbers cannot be empty, and the indent guide's character and the paragraph mark are one character each (the guide one cell wide), which the config loader now also says of the file and keeps the default. A refused value is typed again, with the reason and the values it takes on the line under the setting.
- **The settings panel changes only the lines you change.** Keys it does not know are left where they are instead of being commented out and moved, and taking away the last key of a table takes its header too, keeping the comments above it. A config file yumete cannot read — a TOML mistake, or a name it does not take — is named at the top of the panel with its line and the parser's message, its settings are shown as unknown rather than unset, and a change to it writes nothing and says why instead of failing with a cut-off English error. Every file written is named, and a session started with `--lang` keeps its language when the config is read again. A file with Windows line endings or a byte-order mark keeps them, the comment over a key that `r` takes out stays, an inline table such as `flavor_items = { … }` is written where it stands, its comment kept, and a top-level `editor = { … }` is read and written. A config that is a link to a file no longer there is not replaced by a file of its own; the panel says so and writes nothing.
- **The settings panel says only what is true.** A line about a setting goes when you move or the value changes, a list too long for the window says how many settings are above and below, long values end with `…`, the value column stays where it is when a long value is changed to a short one, an English theme shows its name rather than its whole description, and a value being typed stays in sight on a window of a few rows, what the input method is composing included, the page giving way first and then the setting's name. With `[editor] command_line = false`, what the panel says is shown on its own bottom row. The key row folds between keys, never between a key and what it does.
- **`:shot` and `:shot png` on macOS no longer need Accessibility, and no longer leave error text on the screen.** The terminal's window is now found from the window server's own list and taken with `screencapture -l`, so the only permission involved is Screen Recording for your terminal; when it is off, `:shot` says so and where to turn it on (System Settings › Privacy & Security › Screen & System Audio Recording) instead of taking a picture. Before, a terminal without Accessibility got two error lines printed straight over the editor, a capture attempted with an empty rectangle, and the bottom rows of the screen garbled until the next full redraw. Whatever a screenshot command prints now comes back as one line on the status bar, and the screen is drawn whole afterwards. A `[editor] screenshot` line of your own can use `$YUMETE_WINDOW` (the window's id) and `$YUMETE_WINDOW_RECT` (`x,y,w,h`).
- **Text values in the settings panel take a paste.** A paste from the terminal (⌘V) while a value such as `[export] font_family` or `page` is being typed goes in at the caret, line breaks becoming one space; on a number or text not being typed it opens the value with the paste in place of it, for `Enter` to keep or `Esc` to drop, and what the paste said goes when the value is dropped; elsewhere it says nothing there takes text. It used to go into the text behind the panel, over whatever was selected there, and say it had pasted while the value stayed as it was. `p` puts a register in place of the value, `"a` names one and `"+p` takes the system clipboard, as in the text. Typing a value has the bar caret of Insert mode also when the text is vertical, where it used to have the underline of a vertical page. `r` on a setting the file does not set says that it already follows the layer below, where it used to do nothing.
- **Switching the layout no longer moves windows.** With two windows side by side, `:vertical` swapped their sides and `:horizontal` swapped them back. A window now stays on the side where it was opened, and `C-w h` and `C-w l` go to the window drawn there. A preview always opens on the right, on a vertical page too; another split opened from a vertical page still puts the new window on the left, and keeps it there. Sessions keep the side.
- **`A-h` in the `Space e` explorer keeps it the explorer.** It used to turn the explorer into the project's file picker; it now lists the same folder again, and what it skips lasts as you move between folders and in the preview.
- **The browser preview follows the caret again.** tinymist 0.15.2 stopped reading the message yumete sent; it now sends the one tinymist scrolls by.
- **One `Esc` leaves Insert mode while the completion list is up**, as in helix and vim. It used to close the list and stay in Insert, so a second `Esc` was needed. Leaving Insert any other way (`C-c`, a `[keys.insert]` run) takes the list away too.
- **vim's Visual `$` takes the line break**: `v$d` joins the next line on and `v$y` copies the break, as in vim; `p` puts such a copy inside the line, not on a line of its own. The file's last line break is never deleted or copied: on the last line `v$y` copies the line's text, as in nvim.
- **vim's `{count}%`** goes that far down the file: `50%` is the middle line. With an operator it is exclusive, as in vim: from a line's indent it takes the lines short of the far one (on ten lines `d50%` deletes lines 1 to 4) and leaves the cursor on the first non-blank; from further along it takes the characters up to the same column of the far line; `c50%` onto its own line still starts typing.
- **vim's line jumps and scrolling match nvim in three more places**: a counted `G` (and `%`, `H`/`M`/`L`) onto a tab-indented line lands on the tab, `C-f` that brings the last line to the top keeps the cursor's column as nvim does, and `zt`/`zz`/`zb` land where nvim puts them when scrolloff is half the window or more.
- **vim's `:set`, `:setf`, `:tabnew` and `:ene`**: `:set ft=python ts=2 sw=2 et tw=80` takes what a modeline takes, for this file, and `:setf python` is `:set ft=python`; `:set` on its own still opens the settings panel. `:tabnew` (`:tabe`, `:tabedit`) opens a new empty buffer or the file it names, and `:ene` is `:new`. `:set ts?`, or `:set ts` for an option with a value, says its value; `gq` and `gw` fill to the file's `tw`; `:set ft=` with a type yumete does not know says so; `:tabn` and `:tabp` point to `:buffer-next` and `:buffer-previous` instead of opening a buffer.
- **`ye --export` no longer writes one named file over another.** It checks every file it is about to write against every file named on the line before it writes any: `ye --export typst ch1.md ch1.typ` (which is what `ye --export typst *` runs) used to replace the finished `ch1.typ` with the export of `ch1.md`, and `a.md` beside `a.typ` both went to `a.html`, the second over the first. Such files are now refused, with a word on `--out`, and the rest are written. `ye --export pdf --out` no longer writes through a link onto the source.
- **The paging keys page when a float has nothing more to show**: with a diagnostic, docs or a wiki entry floating in the corner, `C-d`, `C-u`, `C-f`, `C-b`, `PageDown` and `PageUp` did nothing if the float already showed all of it. Such a float now leaves them to the text; one with more to show still scrolls. A long diagnostic that is cut now scrolls too.

## 0.20.0 · 2026-11-07

### Added

- **`:config-open` and `:config-open-workspace`**, as helix's: they open your global `config.toml` and the project's `.yumete/config.toml`, empty when the file is not there yet (`:w!` makes a folder that is missing, as in helix). `:config-reload` is `:reload-config` under helix's name.
- **`ye --import helix` and `ye --import lazyvim`** write another editor's config into yours, once. From helix: your keys, the `[editor]` settings yumete has, and the theme. From LazyVim: its `Space` menu, the config on the Coming from LazyVim page. Nothing of the other editor runs. With no `config.toml` yet the import becomes it (the one-line file the first start writes counts as none); with one, it goes beside it as `config.imported.toml`, then `config.imported-2.toml` and so on. The file ends with a list of what did not come over, and why.
- **The first start names the import** when it sees a helix config or LazyVim.
- **Every language yumete colours comes with helix's language servers filled in**: `jdtls` for Java, `clangd` for C and C++, `typescript-language-server` for JavaScript, TypeScript and TSX, and so on for Bash, CSS, HTML, JSON, Lua, YAML, TOML, R, Pascal, Ada and assembly. Installing the server is enough. Without it, opening such a file says once which program is missing, where it said no server was configured.
- **Only Python's and Mojo's language servers are looked for inside the project** (`.venv`, `.pixi`); every other language's comes from `PATH`, so opening a file in a repository you do not trust does not run a program that repository put in `node_modules/.bin`.
- **The formula under the cursor, typeset**: in Ghostty and kitty (and either one inside tmux with `allow-passthrough on`), a float under the cursor shows the `$…$` or `$$…$$` it stands in as maths, Markdown's LaTeX included, and follows it as you type. It needs the `typst` command on your `PATH`; other terminals show what they showed before. `[editor] maths_preview = false` turns it off.

### Changed

- **The first start leaves a `config.toml` that is already there alone**: it no longer switches that session to vim's keys because it sees a `.vimrc`, since the file says which keys you use.
- **Display maths over several lines is drawn as maths**: a `$$` line … `$$` line in Markdown and a `$` … `$` over several lines in Typst, where only the one-line forms were. A blank line before the closing `$$` means it was not maths.
- **A new buffer with no name is plain text, not Markdown**, until what you write in it says otherwise: each time you leave Insert mode it is guessed again, the way a `.txt` is guessed when it opens, so a scratch of Typst is drawn as Typst and its maths set as Typst. `:syntax` or saving it under a name ends the guessing, and a name like `draft.typ` is believed. A project's `[syntax]` default still applies to every new buffer. Code pasted into one stays plain text, and a `- ` list continues on Enter once the buffer is Markdown.
- **Startup says which keys a table took from a command once**, at the first start-up after they change, not at every start-up; `:check-config` says it whenever you ask. A mistake in the tables (one key written twice, a table with no keys) is still said at every start-up until it is fixed.

### Fixed

- **Menus write named keys as the hint row does**: `Tab`, `S-Tab`, `Enter`, `↑`, not `<tab>`.
- **A group opened from a key you bound says that key**: with `";" = "space_mode"`, the key echo reads `;` and `;b`, and the menu is titled `;`.
- **A `[keys.table]` group that takes a key is in that startup note too**, as a `[keys.normal]` one is.
- **vim: `C-f` and `C-b` in a short window overlap as nvim's do**: one line at four rows, none at three or fewer, where it was always two. `C-b` at the top of the file still pulls the cursor in by scrolloff.
- **Typst's language server answers on Typst code**: with the cursor on a `#` expression, maths, a `@reference` or a `<label>`, `Space k` shows tinymist's documentation, `gd` asks it, completion offers its functions (from the moment `#` or `@` is typed) and `(` shows the parameters. It was never asked, because a Typst file counted as writing throughout. On writing, `Space k` still shows the wiki entry and completion offers words. With no server running, `Space k` on Typst code says so, where it used to show the wiki.
- **A closed fold no longer writes to the log on every frame** while the cursor is on it, and a click on a closed fold goes to its first character.
- **Typst: `#[…]` is drawn as code around writing**, and the `.` in `see #w. Next` ends the variable; `#w.len()` still runs on.

## 0.19.0 · 2026-11-05

### Added

- **Groups of your own keys, nested to any depth, behave as which-key's**: a table under a key (`[keys.normal.space.b]`) is a group, its menu titled with its `label`, and its parent's menu shows it as `+buffer` (an unnamed one as `+` and its keys). `Esc` closes every level; `Backspace` goes back one, wherever the group has no `Backspace` of its own (Space's `⌫` still turns the page). No timeout.
- **`label` alone renames a built-in group**, with or without keys of yours under it: `[keys.normal.space.w]` with `label = "windows"` titles the window menu and shows `w +windows` on the Space menu.
- **A command can carry its own menu text**: `g = { run = ":!lazygit", label = "lazygit" }`.
- **`sticky = true`** keeps a group of yours open after each key until `Esc`, as helix's `Z`; **`inherit = false`** in a built-in group's table replaces its keys with yours.
- **`[keys.table]` groups have a menu** in a table's grid, as the others do.

### Changed

- **A group is one group however it is opened**: your keys under `Space w` are `C-w`'s too, and `Space w` still lists `C-w`'s keys; a group moved with `";" = "@ "` or `";" = "space_mode"` keeps your keys; under vim with Space moving right, `\` opens the Space group with your `[keys.normal.space]` keys in it. `[keys.normal.space]` names the Space group wherever it is opened; the Space key itself is `" "` at the top of `[keys.normal]`, and a run written flat, `"<space>x"`, presses it as before: it reaches the Space group where Space opens it, and holds Space where Space does something else. Of two spellings that reach one key of a group (`"C-wz"` and `"<space>wz"`, or vim's `"\\x"` and `"<space>x"`), the one later in the file wins, and startup says which one it replaced.
- **A table takes its key** (Breaking): a table under a key that ran a command makes it a group, and a key the group does not have closes the menu, saying nothing. With LazyVim's `Space f`, `Space f x` no longer opens the file picker. Startup says which keys a table took from a command, on one line. Startup also says when one key is written twice (`"<space>bx"` and `[keys.normal.space.b] x`), when a table of yours has no keys in it (`e = { label = … }` without `run`), and when a `label` is not text. A group left with nothing in it (`inherit = false` and no keys, or only `no_op`) closes as it opens, as an unbound key does, and its parent's menu does not list it. A run written flat (`"<space>bd"`, `"gggg"`) still keeps the keys before it: yumete waits, and a key that does not go on lets them act first, your own binding for them included.
- **Menus keep your config's order**: your keys come after a group's own in the order you wrote them, and a key of yours that replaces one of the group's takes that row's place. They used to be sorted, and a replaced row moved to the end.
- **`run`, `label`, `sticky` and `inherit` are the group's own words inside a group's table** (Breaking): a run of keys spelt as one of them is written flat, `"<space>run" = …`.
- **A group left with no keys leaves its parent's menu**: `no_op` on each of its keys, or on its own key.
- **A count before a group reaches your key in it** (`3 Space q`), and a digit typed inside a group of yours is a count, which `Backspace` takes back before it goes up a level.

### Fixed

- **A menu of one short row is drawn**: a group holding only `j = ":w"` or `j = "@j"` opened with no menu, since the box was a cell too narrow to place.
- **A count typed inside a group shows in the key echo**: `Space a b 3` reads `␣ab3`.
- **Typst: a bare `https://…` in the text is a link**; its `//` drew the rest of the line as a comment.
- **Typst: a `/* … */` comment is drawn as a comment**, on every line it runs over; its `*` used to set the note bold.
- **Typst: `#(1 + 2)` and `#{…}` are drawn as code**, as `#set` and `#let` are.
- **Typst: `_emphasis_` inside `*strong*` takes both styles**, and the other way round.
- **Typst: `#if`, `#for` and `#while` draw their head as code and their `[…]` as writing**, also when the brackets run over several lines.
- **Markdown: `$a + b$` and `$$x^2$$` are drawn as maths** when written on one line, as in Typst; `$3 and $5` stays two prices. They export as written, since Markdown's maths is LaTeX and Typst's is not.
- **Markdown: `<https://…>` and `<mailto:…>` are links**, and open as links.
- **Markdown: inline HTML tags (`<kbd>`, `<br>`) are drawn set back**, with the text between them as prose; `:export html` keeps them as HTML. A tag names an HTML element, so `Vec<String>` and `a<b and c>d` stay prose.

## 0.18.2 · 2026-11-05

### Fixed

- **vim's `C-d` scrolls through every file**: in 0.18.0 and 0.18.1, in a file whose first page holds lines that wrap with an indent (a front matter, for one), it never scrolled, stopped at the same rows or went back to the first line, at a place that changed with the window's size.

## 0.18.1 · 2026-11-05

### Fixed

- **vim's `C-d` and `C-u` page through a Markdown table** again; in 0.18.0 they bounced between two rows with the view standing still, in a `.md` file with a table and on the `:keymap-actions` page.

## 0.18.0 · 2026-11-05

### Added

- **Bindings for one keymap only**: `[keys.helix.normal]`, `[keys.vim.insert]` and the like hold under that keymap, laid over the shared `[keys.normal]`, which still holds under both. A project's `.yumete/config.toml` cannot set them, as it cannot set `[keys.normal]`.
- **A "Coming from LazyVim" page** on the site, with a config that lays yumete's commands out on LazyVim's `Space` groups (`Space f f`, `Space s g`, `Space g g` and the rest), group names included.
- **vim modelines are read**, under either keymap: `vim: set ft=python ts=2 sw=2 et:` in a file's first or last five lines sets that file's type, tab stop, indent width, Tab and hard-wrap width, read as vim reads them. Nothing else in a modeline is taken, and nothing is run. `[editor] modeline = false` turns it off.
- **A language server's message is written after its line**, as helix's end-of-line diagnostics: the loudest one, cut with `…` at the edge, left off the line being typed. In Markdown and other text a line is often a paragraph, wrapped on screen; the message follows its last row, so a spelling checker's word shows without moving the cursor. `:view-diagnostics` (`hint`, `info`, `warning`, `error` or `off`) and `[editor] end_of_line_diagnostics` (helix's words, `disable` for off) set the least severity shown; `hint`, every message, is the default.
- **GB18030, Big5 and Shift-JIS files open and save in their own encoding**. The status line shows `[Big5]` and the like, `:info` lists the encoding, and helix's `:encoding` shows it or changes the one the next save uses. A character the encoding cannot hold stops the save and asks: `u` save as UTF-8, `w` write it anyway as `&#NNNN;`, `n` cancel. A file too short to tell opens a picker of the encodings that read it, previewed, and the choice is remembered for the file; `:open ++enc=big5` says it outright, and `--encoding=big5` answers for files that cannot be told. `:read` and `:diff` read another file as UTF-8 when it is, and in the buffer's encoding otherwise. They used to be refused.
- **Other input methods can be stood aside in Normal mode** (macOS and Linux): `[ime] others = "aside"` switches Squirrel, Sogou, fcitx5 or ibus to English while the keys are commands, and `"aside-and-back"` also switches back where text is typed, which on macOS fails about one time in three. Off by default, never over SSH. On Linux it also stands aside Yume's own fcitx5 add-on.
- **Yume's character sets**: the filter (`Space z 0`, `:yume-charset`, `[ime] charset`), the sort (`Space z s`, `:yume-charset-sort`, `[ime] charset_sort`) and the sentence lanes (`Space z g` puts one of three first, `:yume-lanes` any of Yume's seven, `[ime] lanes`), with Yume's defaults. With the three lanes on, a 宇浩拼音 sentence keeps to one script and the other script comes as a candidate of its own.
- **`Space z b` then `p`, `l` or `x`** switches to the built-in 宇浩拼音, 靈明 or 星陳, whatever is installed; `Space z i` (pick a scheme) still prefers an installed table.
- **Markdown and Typst have language servers by default**, helix's: `marksman`, `markdown-oxide` and `rumdl` for Markdown, `tinymist` for Typst. Whichever is installed starts; with none installed nothing is said.
- **Mojo 1.2**: `match` and `comptime match`, `if case` and `while case`, `__enum` with its cases, `__async` and `__await` are coloured and parsed, and a `case` line is indented under `match`.
- **The full 宇浩拼音, 靈明 and 星陳 tables are in the binary**, with the word frequencies, the word list and the sentence model, so all three type with nothing installed. They come from the current Yume release at build time and are kept zstd-compressed (the binary grows from 31 MB to 58 MB). An installed Yume still wins, file by file. The compact (精華版) tables and the bundled word list are gone; word motions use the carried language model, and cut one 漢字 at a time without it.
- **How much a window you are not in fades is a setting**: `[theme] inactive`, from 50 to 100, keeps 95% of the ink by default. Focus mode's is `[theme] focus`, from 10 to 100, 50 by default. Both kept 74% before. Both are on the settings panel's Colours page.
- **The name yumete at the right end of the command line**, dimmed, while nothing else is on it, as it once was: `[editor] signature`, on by default, on the settings panel's Interface page.
- **Two blocks at the ends of the tab line open and close the sidebars** with a click, as `C-w e` and `C-w i` do: grey when the sidebar is closed, the panel's frame colour when it is open, gold when the keys are in it. `[editor] sidebar_buttons`, on by default. A sidebar opened again, by its block or its key, shows the panel it was closed on.
- **`:reg`** opens the menu of everything that could be pasted, as `Space "` and `:clipboard` do; `:registers` and `:display` point to it.

### Changed

- **Key menus grow taller instead of cutting what the keys do**: the `Space` menu and the others start at half the page as before and take more rows, never over the line with the cursor, until their meanings fit; a column is only as wide as its own rows. On an 80 × 24 terminal the `Space` menu used to cut almost every meaning short; the English meanings that still did not fit are shorter (`file picker (project)`, `copy to clipboard`, `docs (float)`, `line comment`).
- **`:keymap-actions` has a column for helix, one for vim and one for your own bindings**, the keymap in force in bold and the flavour's keys marked `*`; it used to show one column for the keymap in force, your bindings mixed in.
- **宇浩拼音 is the scheme yumete starts with**; it was 靈明. `[ime] scheme` still chooses.
- **`:yume-builtin` uses the built-in table of the scheme you are in**; it always meant 靈明.
- **The `C-w` hints are shorter**: `q` close, `c` close but don't quit, `f` and `F` the file under the cursor below and beside (above, under vim, where a new window opens there).
- **`scrolloff` is 5 by default**, as helix's is and vim's `defaults.vim` sets it; it was 3.
- **Focus mode fades the other windows too**, as far as it fades the paragraphs around the one being written.
- **Under vim, a new window opens above or to the left** of the one you are in, as vim's does; under helix, below or to the right as before. `C-w s`, `C-w v`, `:hsplit`, `:vsplit`, `C-w n`, `C-w ^` and `C-w f` all follow it.
- **The windows of a row or column share its room equally**, as vim's and helix's do; every split used to halve the window it cut, so the third window in a column had a quarter of it. Under vim, `C-w H` and `C-w L` on three windows now give thirds.
- **vim's `C-d` and `C-u` are vim's**: a count sets how far they go from then on, in that window (`3 C-d`, then `C-d` moves three lines again); the view never scrolls past the end of the file, and the cursor moves as far whatever the view did. helix's `C-d` and `C-u` take no count, as helix's do.
- **vim's `C-f` and `C-b` put the cursor on the new top or bottom line**, then in by `scrolloff`, and scroll the whole height when the far end of the file is already in view, so `G` then `C-f` shows the last line alone at the top. Both keep the column `$` asked for.
- **A jump to a line already on screen leaves the page where it is**, under either keymap: `H` `M` `L`, helix's `gt` `gc` `gb`, `n` to a match in view. A jump off the page lands in the middle under vim; under helix only a search, `C-o` and `C-i` do, and `gd` and a picker's choice are always centred (see Fixed). Under vim, a jump near the end of the file, or `j` on its last lines, fills the page down to the last line instead of scrolling past it, as vim does.
- **`H` `M` `L` and helix's `gt` `gc` `gb` keep `scrolloff` rows from the edges**, as both editors do; under vim, none above the first line of the file or below its last, and none for an operator (`dL`).
- **vim's `zH` and `zL` scroll half the window, the line numbers counted**, as vim's do, and a cursor half a page or more off the side of the page is put in the middle (`300|`).
- **The ink theme colours bold and italic**, a deep rose and a pale one, gives each heading level its own colour, puts list and task markers in gold, and colours Typst's `#` code by token (keywords, calls, strings, numbers, comments); bold and italic used to be weight and slant alone, and every heading one gold.
- **Under vim, `"A` adds to register `a`**, and text added to lines, or lines to text, makes lines; `"Ap` reads `a`. A yank or delete into a named register also fills the unnamed one, so `"ayy` then `p` pastes that line.

### Fixed

- **Under vim, a `:` command typed from Visual mode ends Visual mode**, as vim's does: the command still takes the selected lines, and Esc on the `:` line ends it too, the cursor at the start of the selection. A key after it used to act on the whole selection.
- **vim's `cc`, `S` and `cj` keep the first line's indent in code**, as `o` does, and an indent nothing was typed after goes again on Esc or Enter, after `o` and `O` too. Text files still have no autoindent. `cc` on an empty line no longer joins the next one, and `V` on an empty line selects that line alone.
- **`j` and `k` onto a closed fold keep the column** under vim; the cursor used to go to the end of the fold's first line, so `x` took its last character.
- **Under vim, `:s` leaves the cursor on the last line it changed**, on the first non-blank, as vim's does; it used to stay where it was.
- **Under vim, `>>`, `<<`, and Tab and Backspace in the indent go by indent levels, as nvim's do**: `>>` and `<<` write the indent afresh, with tabs where Tab types tabs (`ts=4 sw=6 noet` gives a tab and two spaces; `>>` used to add spaces whatever the setting); Tab in the indent goes to the next level and Backspace back to the last. Where Tab types tabs, Tab after text types one tab.
- **`:keymap-actions` and the site's key tables list only keys that reach the action.** Under vim, `gn` was listed for next buffer (it selects the next match), `ge` for the last line and `[p` for the previous paragraph. The table's headings follow the interface language, a missing key is a blank cell, and a chord reads `C-w w`.
- **Diagnostics move with their lines** when lines are added or removed, instead of staying on the old line numbers until the server reports again.
- **A cursor a closed fold hides keeps its line under vim.** After `G`, `:`*line* or `zc`, the cursor is drawn on the fold and the status line says the line it is really on, as vim's does (`:3` in a fold of lines 2 to 4 reads Ln 3); the fold keys act there, so `zM` then `zO` opens both of two nested folds, where it opened only the outer one.
- **The moves along a closed fold's line open it** under vim (`l`, `$`, `0`, `f` …), as vim's do, so `l` then `x` takes one character rather than the whole fold; `w` and `b` step past the fold instead of into its hidden lines.
- **`zfj` on a closed fold reaches the line after it**, as vim's does, and `j` and `k` after any operator count a closed fold as one line.
- **`>>` and `<<` on a closed fold open it**, as vim's do.
- **`J` on the line above a closed fold** leaves the fold on the lines after the joined one, as vim does; the fold used to grow up onto the joined line.
- **Typing a heading with the same text as a closed one** above it no longer closes the new one and opens the old: a closed heading is kept by its place, which moves with the text and through `u`.
- **Typing with a second cursor inside a closed fold opens that fold** too; the text it hid was typed into unseen.
- **A session gives each window its own folds** when a window above it is dropped on the way back because its file is gone; they went to the window below.
- **A move a little way above the page centres the cursor once that distance and scrolloff add up to half the window** under vim, as vim's does: `G`, `C-f`, `k` on ten rows fills the page down to the last line. A page `C-f` left at the end also stays put while you type a count.
- **A move that lands far below the page centres the cursor as vim's does**, one row lower on an even window (`20G` from the top of ten rows lands on the sixth), and one that lands just below scrolls only as far as scrolloff asks instead of centring.
- **`H` `M` `L`, `G` `gg` `{count}G` and linewise operators keep the cursor's column** under vim, as Neovim's do, `$`'s end of line too: after `dd`, `dj`, `dG` the cursor is on the line that took the deleted lines' place, after `yk`, `gUj`, `>k`, `zfk` on the first line. They went to the line's start or its first non-blank. helix's `gg` and `ge` are unchanged, and in a table the cell is still the place.
- **`:wq!`** saves and leaves with other files unsaved, as helix's `write-quit!` does; `:wq` stops for them.
- **`>` leaves a line with nothing on it alone**: an empty line under vim, as vim's `>>` does, and a line of spaces too under helix, as helix's does; it used to get the indent.
- **`d5G`, `5dG` and `d5gg` take the lines to line 5** under vim; they took everything to the end or the start of the file.
- **With scrolloff at half a window or more, the cursor stays on the upper middle row** under vim for `j`, `k`, `zb`, `C-b`, `C-y`, `L` and jumps, as vim's does, where it sat one row lower.
- **`~`, `J`, `gJ`, `r`, `a` and `A` on a cursor a closed fold hides act on the line it is on** under vim, as vim's do, and the first four leave the fold closed; they acted on the fold's first line. The status line's column and character on a closed fold are the hidden line's, as vim's ruler, and `zR` and `zr` leave the cursor on that line, as `zo` does.
- **A scheme switch, `:yume-builtin`, `:yume-installed` and the first table loaded keep ABC and prediction**; each put both back.
- **Under helix, a move off the page scrolls only as far as `scrolloff` asks**, as helix's does: `ge`, `gg`, `50G`, `:100` and `30j` leave the cursor `scrolloff` lines from the edge it came in by, where they put it in the middle. A search, `n`, `N`, `C-o` and `C-i` still centre a place off the page, and `gd`, `gD`, `gy`, `gi` and a place chosen in a picker (symbols, references, diagnostics) centre it even when it is on the page, as helix's do.

## 0.17.0 · 2026-11-03

### Added

- **helix's window keys that were missing**: `C-w t` turns the split this window is in (beside becomes below and back), `C-w H` `J` `K` `L` swap this window with the one in that direction, and `C-w f` `C-w F` open the file under the cursor, as `gf` does, in a new window below or beside. Under the vim keymap `C-w f` is the same; vim's `C-w t`, `F` and `H` `J` `K` `L` are its own (below).
- **`Space j`** lists the jump list, the newest first, and **`Space '`** opens the picker closed last as it was left, as in helix.
- **`Space Y` copies the main selection** to the system clipboard.
- **`]G` and `[G`** go to the last change in the file and the first, beside `]g` and `[g`.
- **`Space h` selects every place the symbol under the cursor stands in the file**, as the language server finds them (helix's `select_references_to_symbol_under_cursor`).
- **`$` keeps the selections a shell command succeeds on** (helix's `shell_keep_pipe`, `:keep-pipe`): each selection is given to the command on its own, and those it exits 0 on stay. Under the vim keymap `$` is still the line's end.
- **`C-z` suspends yumete** to the shell, under either keymap; `fg` brings it back as it was. Not on Windows.
- **helix's syntax-tree keys**, in a code file and in a fenced block: `A-o` grows the selection to the node around it and `A-i` takes it back (or shrinks to the first child), `A-n` `A-p` select the next and previous node, `A-a` every node beside this one, `A-I` every node inside it, and `A-e` `A-b` go to the end and the start of the node around the cursor (extending, in select mode). Under the vim keymap they are on with the flavour's `helix_keys_under_vim`.
- **The same keys in prose walk the writing units**: clause, sentence, list item, block (a paragraph, a list, a quote), section, file. From a bare cursor `A-o` takes the block or list item, as one `A-o` on a word takes the paragraph in helix's Markdown; from a clause or a sentence (`mi u`, `mi s`) it takes the unit above. A clause carries the comma that ends it, and a quotation is a step of its own between the clauses inside it and the sentence around it. Down, a paragraph's children are its sentences and a sentence's its clauses, so `x A-I` selects each sentence of the paragraph and `A-n` `A-p` step a sentence at a time.
- **`]a` `]e` `]T` `]x` and their `[` twins** select the next and previous parameter, entry, test and XML element in code, as helix's do. Under the vim keymap `]e` and `]x` come with the flavour's `helix_keys_under_vim`; `]a` and `]T` are helix's alone, since Neovim has them for the argument list and tags.
- **The comment keys are helix's three.** `Space c` and `C-c` comment the lines, and take off a block comment already round them or round the selection; in Markdown each line gets its own `<!-- -->`. `Space A-c` (new) uses line comments only. `Space C` wraps exactly what is selected, half a sentence included: `That winter <!-- snow fell on the hills -->.` A fenced block is commented in its own language. In Markdown, Typst and HTML, `Space C` over several whole lines still puts `<!--` and `-->` on lines of their own (the flavour's `block_comment_lines`, basic).
- **Under the vim keymap, `gc{motion}`, `gcc` and Visual `gc`** comment lines as vim 9.1's comment package and Neovim do (the flavour's `vim_comment_keys`, basic).
- **`=` formats the selection through the language server** (helix's `format_selections`), one selection at a time. Under the vim keymap `=` does nothing yet: vim's re-indents over a motion.
- **Folds.** A fold is a run of lines shown as one. Under the vim keymap vim's `z` keys make, open, close and walk them, measured in nvim: `zf{motion}` `zF` `zo` `zO` `zc` `zC` `za` `zA` `zv` `zR` `zM` `zm` `zr` `zx` `zX` `zd` `zD` `zE` `zj` `zk` `[z` `]z` `zn` `zN` `zi`. A closed fold is one line: `j` `k` step over it, an operator takes it whole, and what lands inside opens it, except vim's jumps (`G`, `gg`, `:N`, `C-o`). Its line says what it holds, as vim's does in code (`+--  3 lines: …`) and in a text file as the heading or first words and how much it holds, counted as the status line counts. With the flavour's `heading_folds` (basic) every Markdown and Typst heading folds its section, all open at first, so `zM` then `zr` is the chapters with their sections closed. Folds belong to the window, move with the text, come back with `u`, and are kept by the session. `:view-fold` folds the selected lines under either keymap; under helix the flavour's `helix_fold_keys` (basic) adds vim's `za` `zR` `zM`, and `zf` on the selection.
- **The outline marks a section folded on the page** with dots to its count, as the fold's line has, and greys the headings inside it. Its own `h` and `l` still fold only the list; `Enter` on a closed section goes to it and leaves it closed.
- **Named macros**: a macro is recorded into a register and played from one, as text. Under helix `"aQ` … `Q` records into `a` and `"aq` plays it; under vim `qa` … `q`, `qA` adds to it, `@a` plays it, `@@` the last played and `Q` the last recorded. The keys are written as helix writes them (`ihello<esc>`), so `"ap` puts a macro in the text and a line yanked into a register plays as keys.
- **vim's window keys**: `C-w W` `t` `b` `p` and a count go to a window, `C-w x` trades places, `C-w r` `R` rotate, `C-w H` `J` `K` `L` move a window to that edge, `C-w c` closes but never the last window, and `C-w S` `F` `^` `:` as vim has them. `:quit-window` (`:close`) and `:quit-others` (`:only`) are their command-line twins, under either keymap.
- **vim's `]p` `[p` `]P` `[P`** put with the cursor line's indent, measured in nvim.
- **The other `z` keys**: under vim, `z<CR>` `z.` `z-` place the line as `zt` `zz` `zb` with the cursor past the indent, `z+` and `z^` turn a page, `zp` `zP` `zy` are `p` `P` `y`; with wrapping off, `zh` `zl` `zH` `zL` `zs` `ze` move the view sideways. Under helix, `zm` centres the cursor's column, and a count can be typed inside the view modes (`z3j`).
- **The tab bar shows which file another window has open**: the window you are in lights its tab, a tab another window shows is underlined, the rest are plain.

### Changed

- **`:q` in the last window quits the editor**, as in helix and vim; with other files open it used to close this file and stay. Tabs are the open files and windows are views of them: `:q`, `:q!`, `:wq`, `:x`, `ZZ`, `ZQ` and `C-w q` close the window you are in and quit in the last one (a sidebar does not count), refusing while any file is unsaved and showing it; `!` quits anyway. `:bc` closes a file.
- **`Space q` is gone**, with the flavour's `space_quit` item: it is in neither helix nor vim. `:q` closes the window and `:bc` the file; a `space_quit` line under `[keys.flavor_items]` is reported as no such item.
- **`C-f` and `C-b` scroll the view** and push the cursor in only as far as `scrolloff`, as helix and vim do; they used to move the cursor a page. Under helix a page is the view's height and takes no count; under vim it is the height less two lines, `count` times. helix's `zj` `zk`, and `C-e` `C-y`, keep `scrolloff` too, and pressed faster than the screen redraws they no longer drop steps.
- **`:bc` leaves the windows**: a window that was showing the file goes back to the file it showed before, as helix's views do, and closes only when it showed no other; the windows used to close.
- **In a sidebar, `:x` and `ZZ` close it and write nothing, and `:wq` refuses**, as vim does in its file-tree and help windows; they used to save the file behind the sidebar.
- **`Space y` copies every selection**, one to a line, as helix's does; it copied the main one alone, which `Space Y` (new) now does.
- **The `z` menu is titled view and lists what helix's does**, scrolling and search included, the keys of one command on one line; `zz` is "center".
- **`gd` `gD` `gy` `gi` with several answers open a picker** of them, as helix's do; only the first was kept.
- **The Chinese tutor practises `g/`**, as the English one does.
- **`]f` `]t` `]c` select the function, class or comment they go to**, as helix's do, and take a count; they used to put the cursor on its first character.
- **Fourteen commands take helix's names**: `goto_file` (was `open_here`), `goto_next_buffer` and `goto_previous_buffer` (`next_buffer`, `prev_buffer`), `page_cursor_half_up` and `page_cursor_half_down` (`half_page_up`, `half_page_down`), `rotate_view` (`next_region`), `toggle_comments` and `toggle_block_comments` (`comment_line`, `comment_block`), `lsp_or_syntax_symbol_picker` and `lsp_or_syntax_workspace_symbol_picker` (`symbol_picker`, `workspace_symbol_picker`), `yank_to_clipboard` (`copy_to_clipboard`), `paste_clipboard_after` (`paste_from_clipboard`), `global_search` (`search_panel`) and `command_palette` (`command_menu`). A config line with an old name is reported and skipped.
- **`gf` opens a path written in the text, as helix's does**: `~/notes/a.md`, `/etc/hosts`, or `ch02.md:12` for its twelfth line, wherever the cursor stands on it and the file is there. A Markdown link to `~/…` or to an absolute path is followed too, by `gf`, `gd` and `gL`, where it used to be refused; inside the project or not, a file only ever opens in yumete.
- **The keymap is three pages on the site.** helix's keys and vim's keys each have a page, with the flavour off, so each is that editor's keymap as yumete has it, the whole of Normal, select (or Visual) and Insert mode and every menu. The Yumete flavour has its own page: each level's items with their keys under both keymaps, then, item by item, every key it changes and what that key does without it. The Keymap page, which mixed helix's keys with the flavour's and did not say which was which, now says how the three layers stack and links the pages.

### Fixed

- **Taking comments off no longer mangles text.** Two comments side by side (`<!-- a -->` then `<!-- b -->`) came back as `a -->` and `<!-- b`; an indented block comment lost its indent; `/// doc` came back as `/ doc`. A `<!-- -->` that would hold another is refused and said, since the inner `-->` would end it.
- **`C-o` comes back from any file you went to.** Every switch to another file is a jump now, as in helix: `ga`, `gn`, `gp`, `:open`, the pickers, the explorer, `gf`, a link, an outline heading. The place noted is the one you left; a link used to note where you arrived, so `C-o` could not take you back to the chapter you came from.
- **The jump list follows the text and the windows.** A place moves with what you write before it, so it no longer lands a paragraph off after an edit above it. Each window keeps its own list, copied when a window is split, as in helix and vim. `C-o` takes a count, and `C-s` then `C-o` goes to the place before rather than nowhere. Under the helix keymap the whole selection comes back.
- **What makes a jump is each keymap's own.** Under helix, `n` `N` and `gt` `gc` `gb` are not jumps (stepping through forty search hits was forty steps of `C-o`). Under vim, `n` `N`, `H` `M` `L` and `{` `}` `(` `)` are, and `ge` is not. A place in a closed file is forgotten under helix and opens the file again under vim; under vim a line is kept once and going back does not drop the places ahead.
- **Under vim with the Space menu on `\`** (the flavour's `vim_space_menu` off), the menu is titled `\` and the sign by the cursor says `\`, where both said Space. The sign also says `` g` `` for vim's case menu, and `␣t` for the table menu, which said `t` since it moved under Space.
- **Under pinyin, the status line says the annotation is on or off**, where it named the mode kept for shape schemes, which pinyin does not draw. `:yume ?` and `:yume-annotation` say the same.
- **A key you bind in `[keys.prompt]`, `[keys.picker]`, `[keys.sidebar]` or `[keys.field]` is on the hints** even when it is another command's default key somewhere in the chain (`C-a` bound to `next_entry` in a picker).
- **`Space S` without a language server lists an open file's headings as the buffer has them**, saved or not, where it read the file from the disk.
- **The links panel's unlinked mentions no longer read every file from the disk** each time another file comes up; the index keeps the texts it read, and a save updates them. `gd` on a `[[link]]` pressed while the index is still being read waits for it rather than reading the project a second time.
- **`gf` on a Windows path** (`C:\notes\a.md`) takes the drive and the backslashes.
- **vim's `z` is vim's.** helix's view keys had leaked into it under the vim keymap (`z Space`, `z Backspace`, `z/` and nine more), and `Z` with any other key went into helix's sticky view even with the flavour off; vim waits for `Z` or `Q` and ignores anything else. With the flavour's `helix_keys_under_vim` on, the sticky view is helix's whole, so `j` `k` scroll there.
- **A count before `z` reached nothing**: `3zj` scrolled one line and vim's `20zt` ignored the 20.
- **Going to a window that shows another file updates the sidebar**; the outline and the buffer list stayed on the file before.
- **`Esc` no longer closes a split you made.** From the first window it closed the other one; it now puts away only a window opened to show something (`:table-find`, `:git-show`).
- **Scroll keys pressed one after another each scroll.** They read the page from the frame before last, so `C-e C-e` scrolled once and `C-f C-f` one page.
- **`ye a.md b.md` opens on `a.md`**, as helix and vim do; it showed the last file named.
- **Under the vim keymap `/` and `n` put the cursor on the match's first character**, as vim does; it stood on the last, so `/bar` then `x` took the `r`.

## 0.16.0 · 2026-11-02

### Added

- **The candidates' annotation has modes again, as in yume.** A mode shows some of eight fields beside each candidate: the decomposition, the full decomposition, the code, the reading, simplified and traditional forms, the meaning, the character set and the code point. yume's two come with it, `double` (the decomposition and the code) and `multi` (every field but the full decomposition). `/` while typing a code moves to the next mode, and past the last turns the annotation off; a scheme that uses `/` in its codes keeps it. Pinyin shows its own fields whatever the mode, and `/` turns them on and off. In the box the annotations start in one column after the widest candidate; when the window is too narrow, whole fields are left out from the end and `…` takes their place. The settings panel's input method group has a page of the modes, one tick per field; `[ime.annotation_modes.<name>]` adds a mode of your own. Switching scheme, or loading a table of your own, keeps the mode, which it used to drop.
- **helix's and vim's keys that were missing.** helix: `gD` the declaration, `gy` the type definition, `gi` an implementation (asked of the language server, as `gd` is), `gm` the file changed last, `C-c` comments the line. vim: `gD` the declaration, `C-e` `C-y` scroll a line, `''` goes back where the last jump came from (and again, forward), and in Insert mode `C-y` `C-e` type the character above or below the cursor, by screen column. vim's Normal `C-c` does nothing, as in vim.
- **The settings panel has a page for the flavour's items.** In `:settings`, the keys group's "flavour items" row (`23 of 26 on`) opens it: the level at the top, Space to change it and watch which items follow, then one tick per item with its keys, in sections for basic, full, and the other keymap's items. The right end of a row says which file set it, or which `[keys.normal]` binding took its keys; the note under the list says what the item does and what its key does with it off. Ticking an item back to what the level gives removes its line from `[keys.flavor_items]`, and `d` does the same. `:w` saves as for any other row.
- **Every Normal-mode key has an action name**, the keys inside the groups too (about 340 in all), so any of them can be bound in `[keys.normal]` and found with `::`: `"A-f" = "file_picker"` puts `Space f` on `Alt-f` as well, and `goto_line_start`, `hsplit`, `goto_next_diag` and `table_add_row_below` are `g h`, `C-w s`, `]d` and `Space t r`. A name does the same thing under either keymap: `delete_char_backward` is vim's `X` under helix's keys too. `:keymap-actions` shows the keys each is on under the keymap in use. The names are helix's wherever helix has the command.
- **A page of every bindable command** on the site (Reference, Bindable commands), written by `ye --docgen`: each name, what it does, and the keys that reach it under helix's keymap, under vim's and in Insert mode, so every key the editor has is listed somewhere. `Space ?` opens the same list in the editor, as helix's command palette does: every command and every key's command with its key, searched by what it does (`::`).
- **Insert mode's keys can be bound**, under `[keys.insert]`: `j = { k = "normal_mode" }` leaves Insert mode on `jk`, and a `j` not followed by `k` is typed after all. Every Insert-mode key is a command by helix's name (`insert_newline`, `delete_word_backward`, `kill_to_line_end`, `commit_undo_checkpoint`…), and a key no binding names types itself.
- **The keys of the command line, the pickers and the sidebars can be bound**, which helix's cannot: `[keys.prompt]` for `:`, `/`, `::` and a picker's query, `[keys.picker]` for a picker's list, `[keys.sidebar]` for the file tree, buffers, outline, links and info panels. `"A-j" = "next_entry"` walks a picker down; `n = "move_line_down"` walks a sidebar. A name the text has too means the same there (`move_char_left`, `page_down`), and a picker takes the prompt's keys as well, its own winning (helix's rule). A picker's query now takes `C-w` like the `:` line, and `first_entry` and `last_entry` can be bound. Each place's commands and keys are on the Bindable commands page and in `:keymap-actions`.
- **A table's keys are commands, and `[keys.table]` binds them.** In the `␣tt` grid a command does its action to a cell however it is reached: a key you bound to `move_char_right` now steps a cell, as `l` does, where it moved one character with no caret drawn; `g h` is the record's first cell, as `Home` is. Four commands are the grid's own: `table_enter_cell`, `table_leave_cell`, `table_next_cell` and `table_prev_cell` (the last two also step while typing in a cell, so `[keys.insert]` can put them on another key). `[keys.table]` lines hold in a table only, laid over `[keys.normal]`. The Bindable commands page lists what each key means in the grid.
- **The search panel takes the tables too.** Its moving keys (`hjkl`, `g G`, `Enter`, and now `J K` a page of results) are the sidebar's commands, so `[keys.sidebar]` and your own `[keys.normal]` lines reach them, and its boxes read `[keys.field]` (`next_field`, `prev_field`), then `[keys.prompt]`: `C-a`, `C-e`, `C-w` and `Delete` work in them as on the `:` line, and `End` goes to the end of the box you are in rather than of the search word.
- **Your own keys follow you into the sidebars, the command line and the pickers** (`[keys] inherit`, on at the factory, and a tick on the settings panel): a `[keys.normal]` line of one key whose command a sidebar has works there too, so a Colemak `n = "move_line_down"` walks the file tree as well as the text, and a `[keys.insert]` line works on the command line and in the pickers. The place's own table wins, and the defaults never come over (Normal mode's `J` joins; a sidebar's pages). Emacs does this with remap by command; helix and VS Code make you write the key twice.
- **The keymap config takes helix's shape**: a group as a table (`[keys.normal.space]` then `q = ":quit"`, or `g = { a = "code_action" }`) adds keys to that group, and its menu shows them beside its own; a list runs several commands in order (`ret = ["open_below", "normal_mode"]`); `no_op` unbinds a key and takes it off its menu; helix's key names (`ret`, `space`, `minus`) are read. A group of your own can be named with `label = "…"` in its table, and its menu is titled with it, which helix cannot do. `[keys.select]` holds select mode's own lines; select mode also takes every `[keys.normal]` line, which helix does not (its users have asked for this since 2022).
- **Select mode's keys have names of their own**, helix's `extend_*` (`extend_char_left`, `extend_next_word_start`, `extend_to_file_start`…, 23 in all). Each extends the selection in either mode, so `"A-l" = "extend_char_right"` grows the selection in Normal mode without entering select mode, and `extend_next_char` extends when its character arrives. A `move_*` command still extends in select mode and moves in Normal mode.
- **`Space R` replaces the selection with the system clipboard**, helix's key, as `"+R` already did.
- **helix's symbol and diagnostics pickers** on `Space s` `S` `d` `D`: this file's symbols (kind, name, container), the project's (asked of the language server again as you type), this file's diagnostics and the project's (severity, source, code, message). Where no server serves the file, `Space s` lists its outline (headings, or code's functions and classes) and `Space S` the headings of every Markdown and Typst file in the project, each with the heading above it; helix refuses there.
- **`Space g` lists the changed files** (`:changed-files`), helix's key: every file git reports in the repository you are working in, staged ones included, with a letter (`M` modified, `A` added, `D` deleted, `R` renamed, `U` untracked, `C` in conflict) in green when the change is all staged, gold when some is not, red in conflict; and every open buffer with unsaved changes, marked `+`. The buffer, file and recent-files pickers mark unsaved files with `+` too.
- **`C-w n`** opens a blank window, helix's way: `C-w n s` below, `C-w n v` beside. Under the vim preset `C-w n` (and `C-w C-n`) opens it below at once. `:hnew` and `:vnew` are the commands.
- **The session keeps the windows.** `ye -r` brings back how they were split, the file and place in each, which sidebars were open and where the keys were. A window whose file has gone is left out; `:resume` adds files and leaves the windows alone.
- **`:line-numbers absolute|relative|none`** sets how the gutter counts for the session, bare says which is on; `[editor] line_numbers` stays the starting point. Relative numbers were already there: the cursor line keeps its own number, the others their distance, counted from the head of a selection and from the primary cursor. Now documented, with the rules pinned by tests.
- **Windows.** The editing area is now a tree of windows, as many as fit: `C-w v` opens one beside, `C-w s` one below, `:vsplit [file]` and `:hsplit [file]` do the same from the command line and open the file there. A new window shows the file you are in; from then on `:open` and the pickers change the window you are in only. `C-w h j k l` walk by position, through the sidebars at the edges; `C-w q` and `:q` close the window you are in; `C-w o` keeps it alone. Each window scrolls and folds its lines by itself, and the rule between two windows names the one you are not in. The words: a *region* is a window or a sidebar, and "the other window" replaces "the second editor region" everywhere.
- **Links between files**, Obsidian's shape. `[[name]]` is resolved across the whole project, nearest first, and `[[` completes from the whole project; `gd` follows, `gr` lists what links back. `:links` opens a panel on the left with two looks (`v` flips them): a list of linked-from, links-to, pages not there and unlinked mentions, or the file among its neighbours with a second hop that folds. `:links-export` writes the whole graph to `.yumete/graph.html` and opens it; `:links-reindex` reads the project again. Inside `[[ ]]` the link's colour wins over a wiki name's gold.
- **`:hard-wrap [N]`** re-fills the selection, or the unit under the cursor, to N cells without changing what the text means: Markdown hard breaks, fences, tables, headings and reference definitions stay as written, quotes and lists keep their markers, Typst headings and code lines are left alone, and in code only comments and Python docstrings are filled, with their markers repeated. Chinese breaks between characters with kinsoku; `0` joins each unit into one line; bare reads the new `[editor] hard_wrap` setting. `gq` and `:reflow` stay the plain vim and helix fillers.
- **A wiki can be a folder**, one file per entry: `.yumete/wiki/` is read when present, a `[yumete] entries/` line or `wiki: entries/` in `wiki.md`'s front matter names another, and `../` names the project itself so every file name is an entry. Sub-folders group, a file's headings are its sub-entries, and `aliases:` in its front matter adds names.
- **`ye --export html|typst|csv|tsv|pdf FILE…`** writes a file out from the command line, beside it with the new extension or at `--out PATH`, printing the path written; an existing file is written over. `pdf` compiles through the `typst` compiler on the PATH: a `.typ` as it is, Markdown through the editor's own Typst export.

### Changed

- **`:yume-chaifen` is `:yume-annotation`**, and takes `off`, `next` or a mode's name (`double` is what `:yume-chaifen on` did); `Space z /` moves to the next mode. `[editor] show_chaifen` is gone: `[ime] annotation = "double"` starts in the same place, and a config that still writes the old key is told so.
- **The `g` group's jumps and links moved to keys free in vim, Neovim and helix alike.** `gz` jumps to a word by its first two letters (it was `gx`), `gZ` to a Chinese character by its pinyin (it was `gz`). `gx` opens the web address under the cursor, as vim's does, written bare or in a link, in any file. `gf` also opens a Markdown link to a file and a web address, as helix's does. `gL` still follows any link, by the same code as `gx`, `gf` and `gd`. The "other window" commands are gone: `gD`'s (it is now the declaration, as in helix and vim), `g?` and `Space t ?`, with `goto_definition_other_window`, `search_selection_other_window` and `table_search_columns_other_window`; `:table-find column` still shows its hits in the other window.
- **Under the vim keymap the keys are vim's, and yumete's additions are flavour items.** `vim_space_menu` puts the Space menu on `Space`; with it off, `Space` moves right and the menu is on `\`. `helix_keys_under_vim` lends helix's keys on keys vim leaves free (the Alt keys, `C-s`, `Z`, `gb` `gy` `g.`, `]g` `[g`, Insert `C-k` and `A-d`; `ga` `gp` `gr` `gc` `]f` `]t` `]m` stay vim's and Neovim's); with it off they do nothing, as in vim. Both are on at `basic`. New vim keys: `gw` fills as `gq` with the cursor kept (`operator_fill_keep_cursor`), the jump labels are `gW`, `` g` `` goes to a mark with the case menu off, `]c` `[c` are the next and previous change, and in Insert mode `C-d` takes an indent off, `C-c` leaves Insert and `C-g u` starts an undo step whatever the flavour.
- **yumete's own keys are flavour items now**, and helix's keys are helix's again. 26 items, each one feature (`tables` is `Space t`, `merge_conflicts` is `Space m`, with `]m` `[m` under helix, `sentences_on_h_l` is `H` `L`), each listed with its level and keys on the Key remapping page, and each switched by name under `[keys.flavor_items]`. `flavor = "off"` leaves helix's keymap exactly: `` ` `` lowercases and `` A-` `` uppercases again, as in helix, and the case menu is the `case_menu` item. `A-k` is no longer a second `K`. New at `basic`: `X` selects the line above, as `x` the line below; `G` with no count goes to the last line; `0` `^` go to the line's start and first character (`line_start_keys`; `$` is left to helix, whose `shell_keep_pipe` is not built yet, and the line's end is `gl`); `D` deletes to the line's end and `A-D` does so without filling the register; `A-j` `A-k` move the selected lines (paragraphs, in prose) down and up; `Space q` closes the window; Insert `C-c` leaves Insert mode. New at `full`: `Esc` also collapses the selections to one cursor. Insert `S-Tab`'s other kind of indent is a `full` item; at `basic` it types the file's indent, as helix's. `:keymap-yumete-flavor` says the level, how many items are on, and the items you set by name or took with a binding. New commands: `extend_line_above`, `move_selected_lines_down` and `_up`, `goto_line_or_last_line`, `delete_to_line_end_noyank`, `normal_mode_and_collapse`, `quit`; `delete_to_line_end` now deletes to the line's end wherever it is bound, and vim's `x` is `vim_delete_char_forward`.
- **The Yumete flavour has three levels**: `[keys] flavor = "off"`, `"basic"` (the default) or `"full"`, and `:keymap-yumete-flavor off|basic|full`. `basic` is what you see at once (menus, new keys); `full` adds what makes a familiar key do something else, which today is `d` and `c` deleting without filling the register, under the helix keymap only (vim has `"_d`). `[keys.flavor_items]` turns one item on or off whatever the level (`delete_keeps_register = true`). `flavor = true` is no longer read: startup says to write `"full"`. The settings panel picks the level, and `:keymap` and `:keymap-yumete-flavor` name it and each item.
- **A table's status word names the layer**: `TBL.NOR` at the cell level, where `hjkl` walk cells, and `TBL.SEL` while selecting whole cells; `CEL.NOR`, `CEL.SEL`, `CEL.INS` and `CEL.REP` inside a cell. It said `CEL` at the cell level, and `CEL.SEL` for both kinds of selection.
- **Key hints follow your bindings.** The key rows under a sidebar, a picker and the reading prompt, the sidebar's keys on the status line, and the search panel's `A-j` line name the keys as they are bound now: a key you bound to something else leaves the row, and your own key for the command joins it. The `::` palette and `:keymap-actions` show the key a command is on now, vim's under the vim keymap and yours where you moved it; they showed helix's default before.
- **A command's name means one thing under either keymap.** Where vim's key does something of its own, it now runs a command of its own, `vim_` and helix's name: `vim_insert_mode` (`i`), `vim_paste_after` (`p`), `vim_join_selections` (`J`), `vim_goto_line` (`G`), `vim_match_brackets` (`%`) and 17 more. Every key does what it did; what changed is that a binding of `paste_after` is helix's paste under the vim keymap too, and `vim_paste_after` can be bound under helix's. vim's Visual-mode keys are rows of the vim keymap now (`vim_yank`, `vim_flip_selections`, `vim_switch_to_lowercase`, `vim_visual_block_mode` for `C-v`…), so a key of your own in `[keys.select]` wins over them. And a key you bind to a motion is that motion after an operator: with `"Q" = "jump_next_word_end"`, `dQ` deletes to the end of the word, as Zed's vim mode reads it.
- **`extend_mode`, `select_line` and `join_lines` are now `select_mode`, `extend_line_below` and `join_selections`**, helix's names; helix's names could not be bound before. A config naming the old ones gets a notice and that line is skipped.
- **`Space ?` opens the command palette** (`::`), helix's key for it, rather than an empty `:` line.
- **`"tab"` on the left of a binding is the Tab key**, as in helix, not the three keys `t`, `a`, `b`; so are the other key names helix writes bare (`space`, `ret`, `del`, `minus`, the arrows).
- **`move_line_up` and `move_line_down` are now `move_visual_line_up` and `move_visual_line_down`**, helix's names for what `k` and `j` do (one row on screen); in helix the shorter names are `gk` and `gj`, a whole line of the file, and that is what they mean here now: a binding to `move_line_down` written before this release moves a whole line of the file, where it used to move one row.
- **Keys moved for helix's pickers**: the problem at the cursor is now `Space l` (float) and `Space L` (sidebar), where `d` and `D` were; the outline sidebar has no key and opens with `:sidebar outline` or `:toc`.
- **The settings panel**: typing a value shows a bar cursor, and the key row then lists only Enter, Esc and Backspace. `c` types a value from empty, where `i` adds to the one there. Messages and the `:` line have their own row under the key hints instead of covering them, and `:w` and `:q` typed on the panel stay out of the command history.
- **Closing a window hands the keys back to the window you were in before it**, as VS Code and tmux do, instead of to the first window on screen. If that one is gone too, they go to the window that takes the room, as in vim.
- **`Home` and `End` are `g h` and `g l`**, one command each as in helix: in a table whose cells are the unit they go to the record's start and end, as `g h` and `g l` did. Under the vim keymap `End` remembers the line end as `$` does.
- **`Space o` followed by a key it does not have** says the key is not a combination, as the other groups do; it used to list the `Space z` keys.
- **The `g` menu under the vim keymap** lists what the keys do there: `g e` back to a word's end, no `g h` or `g l`, and `` g ` `` for the case group.
- **Recovery copies are now `.chapter.md.<number>.yumete-swp`**, and a save in progress is a `….yumete-tmp` beside the file, so `*.yumete-swp` and `*.yumete-tmp` in a `.gitignore` cover them; `*.yumete` would also have hidden the `.yumete/` folder. Copies under the older names are still found and offered.

### Fixed

- In the settings panel, `c` on a tick or a choice changes it, as `i` does; it did nothing, and the letters typed after it ran as the panel's keys. A hint no longer wraps with a comma or a full stop at the start of a line, and backticks no longer show in the hints.
- **Keys that did not do what helix or vim does.** helix's `ge` went to the end of the file; it goes to the start of the last line, as in helix, and `ge` while selecting extends to it. Under the vim keymap: `qa` started recording and then the `a` entered Append (`q` and `@` now take their register letter, all naming one macro); `]p` `[p` moved by paragraph instead of putting; `C-n` `C-p` turned two-thirds of a page instead of moving a line; `_` trimmed the selection; `&` aligned selections and `!` opened a shell prompt (both do nothing now); the fold keys `zc zj zk zn zN` centred, scrolled or searched, and `gt` `gs` moved (they do nothing now); and `C-^` in Normal mode switched the input method where vim goes to the previous file (it still switches it while typing, which is vim's own Insert-mode `C-^`).
- **On a vertical page a key bound by name walks the screen as its default key does.** With the letters walking the screen (the default), `h` is one column onward, but a key bound to `move_char_left` moved one character back; `j`, `k` and `l` likewise. `gj gk gh gl` still do not turn with the page.
- **The count panel under the vim keymap named `gt gc gb` for the screen rows**, while that keymap binds them to vim's `H M L`; it reads the keys the commands are on now, yours included, and so does the `n N` line under a search list.
- **The line under a floating problem or change named the wrong key** for sending it to the sidebar: `␣D` (now the project diagnostics picker) for a problem and `␣I` (the record panel) for a change. It asks the command for its key now, so it reads `␣L` and `␣X`.
- **A binding's command reaches every cursor its own key reaches.** With several cursors, `"zx" = "delete_selection"` deleted at the first and moved the others as a plain `x` would, and a list of commands ran at the first cursor alone.
- The changes panel's key row named `u y` twice.
- **`h` and `l` fold the outline only in the outline's own sidebar.** With the outline open on the left and the keys in the right sidebar, they folded and opened the heading highlighted on the left.
- The `goto_last_line` action did nothing (with the flavour off, a bare `G` does nothing under the helix keymap); it goes to the start of the last line, as helix's does. The `outline` action opened the symbol picker since `Space s` became one; it opens the outline sidebar.
- A key bound to a command line ran it but ignored the result: `"C-q" = ":quit"` never quit, and a failing command said nothing. A run of keys that types `:quit` lost it the same way. Both are heard now.
- `goto_next_paragraph` and `goto_prev_paragraph` moved one line; they now go a paragraph, as `]p` and `[p` do.
- Under the vim keymap, named actions did the vim key's thing: `delete_selection` waited for a motion like vim's `d`. An action now does the same under either keymap.
- A key bound to one other key (`"C-q" = "@w"`) moved only the first of several cursors.
- A `.csv` with an old `.yumete/tables/*.toml` naming it opened as plain text, and `Space t t` refused it: the notice that the old schema is no longer read was treated as a broken schema. It is now only said, and the file opens as a grid by its header row.
- Saving on the settings panel, or `:reload-config`, left a dark band across one row of the page: the check of how wide the terminal draws `—` ran again mid-session, printed on the screen and wiped that row. It now runs once, at start-up.
- A table under `[keys]` other than `normal` (a typo, or `[keys.insert]`) made the whole config file fail and the factory settings load. Now only that table is skipped, with a message on its line; a binding whose right side is not a command, a list or a table is skipped the same way.
- The `g` menu on a vertical page offered `g k` and `g j` for a line's start and end, though `g h` and `g l` have done that on every page since 2026-10-13; each menu is now read off the keys themselves, so it cannot drift from them.
- A macro recording stopped by any key but a literal `Q` (a key bound to `record_macro`) kept that key, so replaying the macro started a new recording.
- `Space t` then `Esc` outside a table said the cursor was not in a table; `Esc` now just closes the menu.
- A counted `J` from the line break itself (`A Esc 4J`) joined once and stopped: the count's early stop judged by the buffer's length and the cursor, and a join that swaps a line break for a space moves neither. It now watches the buffer's revision.

## 0.15.0 · 2026-10-30

### Added

- **`:h`** opens the help, as in vim.
- **vim's `gq`** fills lines to 79 columns (`gqip`, `gqq`, `gq` on a visual selection): paragraphs stay apart, comment leaders and quote marks are written again on every line, list items hang, and Chinese is never cut.
- **`:reflow [width]`**, helix's: each selection refilled to the width, 80 by default.
- **A live count on the status line**, after the position: the file's, and the selection's beside it when there is one. It shows in text files by default (`[editor] status_count = "text" | "all" | "off"`, settings panel: Marks) and is the first thing to give way on a narrow window.
- **The outline sidebar counts each heading**, its sections included, at the right edge.
- **`:export html` and `:export typst` carry a document's structure**: lists (nested, numbered or not), block quotes, footnotes (numbered as they are met; a list at the end in HTML, `#footnote[…]` in Typst), pipe tables with their alignment, and rules. They used to come out as their source.
- **Rename, references and code actions from the language server**, on helix's keys: `gr` lists every place a name is used (one is gone to, several open a picker with the lines around each), `空格 r` renames it everywhere through `:lsp-rename <name>`, and `空格 a` offers the server's code actions over the selection, quick fixes found by the diagnostics there. A server's edits are applied across files, opening the ones not open, one undo point per file; nothing is saved.
- **Prose can have a language server when the config names one** (`[[lsp.markdown]]`, `[[lsp.typst]]`, `[[lsp.text]]`): a spelling and grammar checker such as `harper-ls` reports in the gutter and through `空格 d`, and its fixes are `空格 a`. With nothing named, a manuscript hears nothing about servers, as before.
- **Citation keys complete**: `[@` in Markdown (Pandoc's syntax) and `@` in Typst list the keys of the bibliography beside the file — the `.bib` files in its folder and the BibTeX or hayagriva file the document names — each with its title; in Typst the labels the document sets come first. `Tab` writes one in.
- **Four more grammars: TypeScript (with TSX), C++, Bash and Lua**, colouring code files and fences, with indent, comments and the outline as the others have them. `.cpp` used to be sniffed and read as Typst. A language server you configure for them (`typescript-language-server`, `clangd`, `bash-language-server`, `lua-language-server`) now attaches. The binary is about 7.6 MB larger.
- **Invisible characters are marked**: the cell after a zero-width space, soft hyphen, mid-text byte-order mark or bidi control (the "Trojan Source" trick) gets an amber ground, as does a space that is not a plain space, and the status line names what is hidden when the caret is there. On by default (`[editor] unicode_alarm`, settings panel: Marks); U+3000, emoji joiners and variation selectors are left alone.
- **`:git-show [commit]`** opens the committed draft (`HEAD` by default) read-only in the other work area, on the line you are on, to read beside the one you are writing.
- **`:earlier` and `:later`**, helix's: undo or redo so many steps, or to the change nearest a span of time back or on (`:earlier 5m`, `:later 1h 30m`).
- **A table file is described by a `datapackage.json` beside it** (a Frictionless Data Package): each table file is a `resource` with its `schema` (`fields` with `name`, `title`, `type`; `primaryKey`) and `dialect` (`delimiter`, `header`). A file the package lists opens as a table. `:table-schema` says how the current table is read; `:table-schema write` writes this file's description into the package beside the data, making the package when there is none. Nothing is written by looking.
- **What you choose while reading a table is remembered for the file**, in yumete's data directory and never beside the data: `:table-delimiter space|tab|…` reads the file cut by that character, `:table-header` (and `Space t H`) says whether the first row names the columns, `:table-hide 7` / `:table-show 7` take a column off the page and put it back (it is still read and written).
- **A GFM table written without its outer pipes** (`a | b` over `--- | ---`) is read, coloured, edited and exported as a table; `Space t F` writes the pipes in.
- **`Space t p` and `Space t P` put a copied column in** to the right or left of this one, as `p`/`P` put a copied row; `Space t v` writes the copied column over this one.
- **vim's numbered registers**: `"1` to `"9` hold the last deletes of a line or more; `"0` is the last yank; `"_` keeps nothing; `"+` and `"*` are the system clipboard for `y`, `p`, `P` and `R` in both keymaps.
- **vim's `gi`** resumes the last Insert where it stopped, per file, following the text; `3.` repeats the last change with a new count; `2R` writes what is typed twice over the text; `;` and `,` repeat a find made under an operator (`dfa;`); `d%`, `d+`, `d-`, `d<Enter>` work.
- **The terminal's title names the project**: `note.md [+] — proj — yumete`, the folder being the project root's (found by its `.git` or `.yumete`); a lone file stays `note.md — yumete`.

### Changed

- **The manual is now the documentation site**, https://yumete.shurufa.app/, rewritten shorter on helix's plan, with a book view of the same pages at `/book/`. Its key, command and settings tables are written by the editor itself (`ye --docgen`). Release archives no longer carry `docs/manual.md`.
- **The interface language follows the system** when the config does not name one (`[editor] language = "auto"`, the new factory value): `zh_TW`/`zh_HK` is 繁體, other `zh` is 简体, anything else English — it used to be 繁體 everywhere. Set `language = "zh"` to keep 繁體 on an English system. `:tutor` has an English lesson for an English interface, and the Chinese lesson's `.` exercise and `:layout` (now `:vertical`) are brought up to date.
- **Counting follows Word's rule**: a 漢字 is one and a Latin word is one. `:count`, the daily target and `:count-progress` used to count 漢字 only, so English read 0; Chinese counts are unchanged. `:count` reports the new count first.
- **`.` under the helix keymap is helix's `.`**: it types the last insert again (the key that went into insert mode and what was typed) and no longer repeats a `d`, an `r` or a paste. The vim keymap keeps vim's `.`, which repeats any change.
- **Enter between an empty pair opens it onto three lines**, as helix does, with the closer on the line below; it used to ride down stuck to the caret.
- **The change bar works outside git**: a file not in a repository, or one the repository does not track, is compared with its saved copy, so the bar shows what changed since the last save.
- **An English file exports as English**: the page's language comes from the text (`lang="en"`, a Latin serif, spaced paragraphs, no two-字 indent), and a line break between two Latin lines is a space, as CommonMark reads it. Chinese keeps its line breaks and its indent.
- **`o` in a code file indents after an opener** (`fn f() {`, `def f():`), as Enter already did.
- **The old table schema is no longer read.** `.yumete/tables/<name>.toml` (with its `link`, `detail` and `ranges`) is replaced by the `datapackage.json` above; opening a table such a file names says so once. To move over: open the table, set the header with `Space t H` if needed, run `:table-schema write`, and delete the TOML. The record panel and `Enter` still lead from a cell to the rows its characters name when the table has a `primaryKey`; with no column named, `Space t /` searches every column but the key column. `Space t e` is retired; `:table-check` no longer looks for components with no row.
- **A plain `.txt` is no longer guessed to be a space-separated table.** Lines that all held the same number of spaces (a shopping list) opened as a three-column grid, and `:w` then wrote quotes nobody typed. Tab, comma and semicolon are still guessed; a space is named (`:table-delimiter space`, `:convert-table space …`).
- **Config errors are reported in the interface's language**: every complaint has an English wording, and lists such as "only auto, always or never" come from the setting's own values. `[editor] ruby_dialects` is gone — both ruby syntaxes were always read — and a config that still has it is told so.
- **In vertical layout, punctuation turns according to `:render`**: `off` draws the file's own marks, `basic` (the default) turns the CJK marks as before, and `full` also sets `“”` as `﹃﹄` and `‘’` as `﹁﹂`.
- **`gq` keeps paragraphs that open with the two-square indent (U+3000) apart**: such a line is never joined to the one before it, and its filled continuation carries no indent.
- **`s`, `S`, `K` and `A-K` read a regular expression** whatever the search bar's matching setting says, as helix's do: `%s[a-z]+` selects the words.
- **Under the vim keymap, `v` or `V` and then `Esc` leaves nothing selected**, with the cursor where it stood, as in vim. The helix keymap keeps the selection, as helix does.
- **`:q` and `:q!` in a split close the region**, as helix and vim close a view, and with a sidebar focused they close the sidebar; the last region quits. They used to close the file, or quit the editor, and `:q!` threw the changes away.
- **`C-w E` and `C-w I` always open the sidebar** they go into.
- **`:ruby-auto rare`** counts a character ordinary when any of the four everyday lists has it (通用規範漢字表, its traditional forms, Taiwan's, Hong Kong's); the menu says so.
- **Messages**: stale command names (`:yume abc`, `:table-render full`, `:layout`, `:table-pipe`, `:sidebar-left`), the `Space z` labels, the `w`/`b`/`e` and `.` help lines, and "this book" is the project in 25 messages. About 120 English messages were rewritten against what the editor does, with `--help`, `:help` and the English `:tutor` checked line by line.

### Fixed

- **`Space z i`, `Space z n` and `Space z /` do what their menu says**: pick a scheme on the command line, switch to the next scheme, and show or hide the component breakdown beside the candidates. They used to answer that there was no such scheme. `Space z y` turns prediction on or off instead of only saying which it is.
- **The `follow_link` action** (for `[keys]`) presses `gL`; it pressed `gx`, the two-letter jump.
- **Visual `gu` `gU` `g~` under the vim keymap** change the selection. They waited for a motion as though nothing were selected, and the next key let them go having done nothing.
- **Closing the terminal window, or a `SIGTERM`, no longer loses what was typed**: the copy of every unsaved file is written on the way out, and the signal is heard even after a slow moment. The process used to end on the spot, and once aborted on a closed pty. A recovery copy that belongs to a yumete still running is not offered.
- **The session is written whenever the open files change**, not only on a clean exit, so `-r` after a crash brings the files back.
- **Five crashes**: `r` over an emoji family or a combining sequence near the end of the file; typing `:12s#漢`; `Space c` on lines indented partly with U+3000; `:settings` in a window under 22 columns; `:export` of a list followed by a U+3000-indented line. A long `|` line on a vertical page took 12.8 s a frame; now 0.35 s.
- **Table edits that lost or faked data**: sorting a CSV with a multi-line field left stale record starts, so the next row delete took the wrong lines; a torn Markdown table refused an edit and then reported "added a column"; `Space t d` filled the register with a row it had not taken; a pasted column lost its empty last cells; a CSV with one quoted comma was "no delimiter in sight". Restoring a git change dropped removed lines that were `---` and wrote CRLF files back with LF.
- **A turned table's rules line up in vertical layout**: cells are measured in the slots the page packs them into, so the rules sit at one depth in every 縱.
- **Export**: hard line breaks were lost, and U+E000/U+E001 in the text were eaten by the footnote marks; a Typst export keeps the marker of an empty list item.
- **vim keys measured against nvim**: `3p` pastes three copies as one piece and leaves a cursor where vim does; `3rX` and `3~` act on three characters and `u` lands at their start; `r<Enter>` writes the file's own line ending; `%` looks along the line; Visual `J`, `gJ`, `r`, `>` and `<` return to Normal, `>` and `<` keeping the column; `.` repeats a visual `>`, `<` or `J`; `w` and `b` stop on an empty line; Insert `C-u` and `C-w` stop where the Insert began; `gUgU`, `gugu`, `g~g~` and `gqgq` are the line; `a` on an empty line types there; `d%` with the partner behind the cursor.
- **helix keys measured against helix 25.07.1**: Insert `A-d` takes to the end of the word and all of a run of trailing blanks; `A-J` joins every line a selection spans; `2R` pastes two copies; `Space z n` walks on past a scheme whose 碼表 is not installed.
- **`--grep` from a subdirectory** printed paths that did not exist (hits were joined to the project root), and on Windows printed them absolute.
- **A `|` table's padding on the page** used to be recomputed for the row the caret was on at `:render basic`; the word count split a word at a combining mark; the change bar marked line 1 of a file with a byte-order mark; the which-key "N more" count was one short; a wide character at the right edge with wrap off is scrolled fully into view.

## 0.14.0 · 2026-10-29

Fifty-nine commits, three days after 0.13.0. Writing gets help it did not have:
the words of the open files are offered as you type, Chinese ones by either script
or by pinyin, paths complete where they are typed, and brackets and quotes close
themselves. The `m` group, several selections, `C-a` and the shell line now follow
helix closely, and the vim keymap gains blockwise visual mode. Pages can stand side
by side, the candidate bar wears the theme, and a resumed session brings back how the
page looked.

### Added

- **Brackets and quotes close themselves**, as in helix (`:auto-pairs off|basic|full`, `[editor] auto_pairs`, settings panel: Editing). `basic`, the factory setting under both keymaps, pairs helix's six ASCII pairs; `full` pairs every bracket and quote the `m` group knows but `<>`, the Chinese ones included, also when the input method commits them. Typing the closer steps over it, Backspace inside an empty pair takes both, and nothing pairs in front of a letter, a digit or a Chinese character.
- **`[editor] completion_page_size`** (settings panel: Editing): how many items the word, code and shell completion lists show at once, 6 by default (was 9), as the input method's candidates.
- **The completion list steps aside while the input method is composing**, so it no longer lies under the candidate panel; it comes back after the commit.
- **Word completion from the open files.** After four Latin letters
  (`[editor] word_completion`, `0` off) a list of the words in every open file floats
  under the caret: words that start with what you typed first, in the case you typed
  (`when` offers `whenever`, `When` offers `Whenever`, names such as `JavaScript` stay as
  written), then fuzzy matches as helix's word completion finds them; Chinese characters
  come up after half as many, offering only longer words the segmenter finds, a
  simplified character finding the traditional words and the other way round. `C-n` /
  `C-x` lists them at any length, and also offers the Chinese words that letters in
  full pinyin spell (`shuzhai` offers the word for "study" as the file writes it);
  over a list that typing opened, `C-x` asks again this way.
- **Path completion where a path is typed**: any word with a `/` in it, or after `](`,
  relative to the file's folder, as helix's path completion (plus Markdown links).

- **A shell line has its own label, ghost and history.** A command line that starts
  with `!`, `sh` or one of the `pipe` commands shows a gold `Shell:` in place of the
  `:` (the `!` drawn inside it), offers the last shell command in grey for Tab, and
  `C-p`/`C-n` walk only shell lines. `!` in a `:!` line is the previous `:!` command,
  as in vim: `:!!` runs it again, `\!` is a literal `!`. Tab completes program names
  from `$PATH` for the first word and file names after it, in a float drawn like code
  completion.

- **`-r` and `:resume` bring back how the page looked**: the layout, the `:view-*`
  settings and the theme, where they differed from the config when you quit. They
  are kept beside the session as the commands that set them.

- **`:read <file>`** puts a file's contents after each selection, as helix's
  `:read`; under the vim keymap, on new lines below the cursor line, as vim's `:r`.

- **`:r` is short for `:replace`**, as `:s` is for `:search`. vim and helix use `:r`
  for `:read`, which yumete spells out in full.

- **More pairs for `mi` `ma` `ms` `md` `mr`.** `<` also takes « », `[` takes ｢ ｣, `"`
  takes 〝 〞, and each bracket key takes the vertical forms of its family (﹁ ﹂ for
  「 」, ︽ ︾ for 《 》, and so on), for texts set for vertical printing. The menus
  list one row per key with the shapes you can tell apart, ending in `…` for the
  look-alikes (full width, half width, vertical forms).

- **`:view-pages-horizontal`: pages side by side**, the text running on from the left
  one to the right, as in a newspaper or Emacs's `follow-mode`. 1 to 4 pages, as many
  as leave each 30 cells of text. Each page has its own line-number gutter and wraps at
  its own width, wrap off or not; moving, scrolling, paging, `zt` `zz` `zb` and clicks
  work through all of them. `[editor] pages_horizontal`.

- **Each step of the `m` group lists what it takes**, as helix's do. `mi` and `ma`
  list the objects: word, sentence, paragraph, the nearest pair, Markdown marks,
  function, type definition, parameter, comment, table cell, and the brackets and
  quotes. `md` and `mr` list the pairs they find, look-alikes included; `ms` and
  `mr`'s second key list the pair each key writes, and `ms` also lists `Enter`,
  which puts the selection on lines of its own. Each step used to show one line
  saying "type a bracket".

- **`[editor] remember = false` keeps no memory of where you have been**, as vim's
  `viminfo=` does: no line to go back to, no recent files or projects, no session,
  read or written. `--private` does the same for one run. Recovery copies are still
  kept.

- **`mi T`, `mi e` and `mi x`**, as helix's `T` `e` `x`: the test function the cursor is
  in (Rust, Python, Go, JavaScript, Java), the key and value or field (JSON, TOML, YAML,
  Rust, Python, Go, JavaScript), and the HTML element.

- **`mi f`, `mi t`, `mi a` and `mi c` work inside a Markdown code fence**: a function,
  type, parameter or comment in the ```` ``` ```` block the cursor is in, read with that
  block's language. They used to work only in files that are code throughout.

- **`mi g` and `ma g` select the change around the cursor**, whole lines, as helix's
  `g` does: the lines the change bar marks, against git's `HEAD`. They work with the
  change bar off too.

- **`ms` then `Enter` puts the selection on lines of its own**, as helix's does: a line
  break before and after it.

- **`mr` shows the pair it found before you name the new one**, as helix's does: after
  its first key the two brackets are selected, and the next key (or `Esc`) puts your
  selection back.

- **Counts in the `m` group**, as in helix: `2mi(`, `2md(` and `2mr([` act on the
  second pair out, and `2mim` on the second pair of any kind.

- **The `m` group acts on every selection**, as helix's does: `ms`, `md`, `mr`, `mi`,
  `ma` and `mm` each take their own pair at every cursor, as one undo step. `md` and
  `mr` change nothing when a cursor has no pair, or when two cursors share one.

- **Any character is a pair in the `m` group**, as in helix: `ms*` wraps the selection
  in `*…*`, `md$` takes off the two `$` around the cursor, `mr$(` turns `$x$` into
  `(x)`, and `mi$` / `ma$` select between them. In `mi` and `ma` a letter or digit is
  still the name of an object.

- **`C-v` under the vim keymap: blockwise visual mode**, as in vim. `I`, `A` and `$A`
  write before, after or at the end of the block on every line, the text copied to the
  other lines on `Esc` (`I` skips short lines, `A` pads them); `c`, `d`, `y`, `r`, `~`,
  `u`, `U`, `>`, `<` and `J` act on the block; `o` and `O` change corners; `p` puts a
  taken block back as one; `.` repeats a block change. Measured against vim 9.1.

- **`mi u` selects the clause the cursor is in**: up to any punctuation mark, brackets
  and quotes included, in Chinese and in English. A mark inside a word (`3.14`,
  `don't`) does not end it. `ma u` takes the closing marks and following spaces too;
  under the vim keymap it is `iu` / `au`.

### Changed

- **The input method's candidate bar follows the theme**: its ground, ring, code and highlight now come from the theme the way the completion list's do, so it no longer stays a dark box on a light theme. `[panel] ink` and `[panel] paper` are no longer read; a config that still sets them keeps working.
- **`C-a` and `C-x` follow helix under the helix keymap**: they change the selection only when it is a whole number (`12`, `-5`, `007`, `0x0f`), and the new number is then selected. With the cursor on the `1` of `12` you get `22`; on a letter nothing changes. A selection that is a date or a time steps too, as in helix: `2024-01-31` by days to `2024-02-01`, `23:59` by minutes to `00:00`, a date with a time by minutes. The vim keymap keeps vim's rule, the number at or after the cursor.

- **The signature stays up while you type the arguments**, as in helix: entering
  Insert inside a call shows it, each edit or caret move asks again after 120 ms so the
  highlighted parameter follows the caret, and it closes when the server says the caret
  has left the call. The server's own trigger characters ask too (rust-analyzer adds
  `<`), and `)` no longer closes it by itself.
- **In code, words fill in when the language server has nothing**, as Zed's
  `"words": "fallback"`: in comments and strings, or in a language with no server, the
  open files' words come up after the same number of letters as in prose.
- **Code completion narrows as you type, without asking the server again.** Only the
  first letter of a name waits for the language server; each letter after it narrows
  the list on screen at once, and Backspace widens it, as in helix. Items that no
  longer match leave the list instead of sinking to its end, matched by the server's
  own filter text. The server is asked again only when it said its list is incomplete.
- **Code completion shows up as soon as the server answers.** The editor used to look
  for a language server's answers every 120 ms, so a completion list could appear up to
  that long after it arrived; an answer now wakes the editor at once.

- **`:reload-config` puts back everything commands changed in the view**: the
  layout, every `:view-*` setting and the theme. It used to re-apply only what the
  config files wrote, so a page count or a `:theme` stayed on. A save in the settings
  panel still reloads without this.

- **Warning: `:view-bands` is now `:view-pages-vertical`, and `[editor] bands` is
  `pages_vertical`.** It takes 1 to 4 only: `on` and `off` are gone, and a config value
  outside 1–4 is reported. The old names are not read.

- **`i` keeps the selection**, as helix's does: what you type goes before it and the
  selection is still there on `Esc`. Moving with the arrows while inserting drops it
  to a cursor. `>` and `<` leave the cursor on the text it was on rather than on the
  new indent. `u` restores whole selections, not only the cursor.

- **The table cell is `mi l`, not `mi c`**: `c` is the comment only, as in helix.

- **`mi s` no longer selects the line break after a paragraph's last sentence.** Under
  the vim keymap `dis` still removes a sentence's whole lines where vim does: when the
  sentence fills its lines and another line follows.

- **Under the helix keymap, `mi(` and `ma(` outside any pair take nothing**, as helix's
  do; they used to reach ahead to the next pair, which is vim's rule and stays under the
  vim keymap.

- **The session file lists only which files were open.** The line each was left on is
  kept once, in `places.txt`, which already took you back to it; the two files used to
  repeat each other. Older session files still open.

- **The name 「宇夢編輯器」 is no longer drawn at the right of the hint row.** It is on
  the start screen and in `:version`, as vim says its name only on its start screen.

- **Warning: `m` after `mi`, `ma` and `md` is the nearest pair only, as in helix;
  Markdown marks moved to `k`** (mar*k*up). `mik` and `mak` select inside and around
  `**bold**`, a link and the rest; `mdk` takes the marks away. Under the vim keymap
  these are `dik` and `dak`, and `dim` is the nearest pair. `mdm` on a link now
  takes only its `[` `]`, as helix's does; `mdk` takes the whole link.

### Fixed

- **Pages**: only the page the cursor is on slides sideways to follow it along a long table row, so the first page's text no longer goes blank while the cursor is on the second; with readings or `:view-margin always`, the cursor no longer ends up on no page.
- **The shell line**:
  - The grey ghost is the last command as it ran, with its `!` replaced, so Tab can no longer run a different command.
  - File names with a space or other shell characters are completed with backslashes.
  - `C-p` on a `:!` line brings back the command alone and keeps `:!`, instead of the `:pipe` it may have been run with.
  - `!` means the previous command whichever verb ran it.
  - A full-width space before `!` no longer hides part of the command.
  - The cursor can no longer go before the hidden `!`, where a letter typed turned the line into a command.
  - A shortened verb (`:pip sort`) is labelled Shell and completes file names, as `:pipe` does.
  - Completing file names no longer reads the folder again on every frame.
- **`:read`**: a CRLF file read into an LF one (or the other way) takes this file's line ending and leaves its byte-order mark behind; an empty file puts nothing in; the error names the file.
- **Redo puts the cursors back where the change left them**, as helix's `U` does, instead of where they were when you pressed `u`; an undo after it puts them back where they were before the change.
- **Quotes in the `m` group follow helix under the helix keymap**: `ma"` takes the quotes and no blank after them, and a count goes out quote by quote (`2mi"` on the `b` of `x "a "b" c" y` selects `a "b" c`, `2md"` takes off the outer two). They used to follow vim's rule.
- **Block mode `d` through half of a wide character** leaves a space for the half outside the block, as vim does, so the text after it keeps its column. `c` does the same before you type, and `y` takes the half inside as a space, or the columns of a tab it cuts as spaces.
- **A count before `C-a` or `C-x` is the amount**, as in helix and vim: `3 C-a` on `7` gives `10`. It used to stop after one step whenever the number kept its width, so on a date or a time it stepped once.
- **Under the vim keymap `$` sticks to the line end**, as vim's does: `j` after it goes to the end of the next line, also in visual and block mode.
- **Block mode keeps its column across a short line**: `C-v` then `j` past a line too short for the column, or through a tab, comes back to the column it left, as vim's does.
- **The settings panel's "written" line** no longer says to run `:reload-config`: saving has applied the settings at once since the panel reloads by itself.
- **`md` keeps the selection**, moved past the pair it took off, as helix's does, instead of leaving one cursor.
- **Sessions**: a theme or mood you chose that the config gives too is no longer kept, so a later change to the config is not overruled; `:resume` keeps saying how many files it reopened instead of the theme's name.
- **Markdown links with a space in the path**: completion after `](` writes a space as `%20` and `%` as `%25`, as VS Code does, and `gL` opens `my%20notes.md` as `my notes.md`.
- **Completion**:
  - A slash on its own (`//`, `</`, ` / `) no longer lists the root folder, and Tab after `//` no longer writes a path into the file. A folder typed in full offers its `/`.
  - A language server's item without a replace range replaces the word you typed (`pri` gives `print`, not `priprint`).
  - An answer is placed by the question it answers, not a newer one still waiting, and no list appears after Esc.
  - `<` no longer floats a method's documentation as a signature.
  - With very many lines open, typing no longer re-reads every buffer.
  - `ß` keeps its shape when the case typed is followed.
- **Sessions and `:reload-config`**:
  - Quitting with a program file or a table in front no longer saves "horizontal" over the layout you chose.
  - The wrap width is kept together with its on/off, so a resume does not turn wrapping on.
  - `:reload-config` puts wrapping and settings that need vertical layout (`view-sentence`, `view-hanging`, `view-meter`) back the way the config has them.
  - A resumed session no longer overrides `-v` or `--horizontal`.
  - `:theme-mode system` is kept as "system".
  - Quitting no longer asks the terminal about character widths after the screen is handed back (a 120 ms wait, and a stray reply at the shell prompt over ssh).
  - Unticking "remember" in the settings panel stops the session being written without a restart.
  - Setting a page count back to 1 in the panel takes effect.
- **The `m` group**: `m` takes the nearest pair whose halves differ, so `mdm` no longer takes two apostrophes out of `don't` and `it's`; `md"`/`mr"` with the cursor on a quote mark take the pair `mi"` would; a count (`2md[`, `2mi(`) steps out to the pair that holds this one instead of a neighbouring pair, and across a bracket family (`2md(` reaches `（）`).
- **Several cursors**:
  - An edit that runs once now moves the other cursors with it instead of leaving them on shifted text.
  - `Space c` comments every cursor's lines, deciding once for all of them, as helix does.
  - Under the vim keymap, an operator and its motion (`dw`, `cw`, `yiw`) run at every cursor, `u` brings every cursor back, and a counted insert (`3iX`) repeats at each.
  - `J` joins a line once however many cursors are on it, and `C-a`/`C-x` bump a number once.
  - `md` on a pair that encloses another cursor no longer moves that cursor too far.
- **Block mode** counts a tab to its next stop and a combining mark as part of its letter, so a block past a tab or over `é` takes the right characters; a block pasted past the end of the file puts one piece on each new line.

- **A run with only a scratch buffer no longer wipes the session.** Typing into an
  unnamed buffer and leaving with `:q!` used to delete the project's session, so the
  next `ye -r` had nothing to bring back. With no file open, the last session now
  stays, as persistence.nvim's `need = 1` does.

- **With two or more vertical bands, the cursor goes on into the next band.** It used
  to stop at the left edge of the top band while the page scrolled one column at a
  time, because the page counted only one band's columns as on screen.

- **Single-cursor keys follow helix.** `I` writes after the indent (under the vim
  keymap too, as vim's does); `t` and `T` right before their character go on to the
  next one; `J` leaves the cursor on its text; `w` and `e` at a line's end go on to
  the next line's first word instead of stopping on the line break; in insert mode
  `C-u` keeps the indent and joins the line above at a line's start, and `C-k` joins
  the next line at a line's end.

- **Under `v`, `n`, `N` and `/` add the match as another selection**, as in helix, so
  `e` `*` `v` `n` `n` `c` changes three of the same word. They used to grow one
  selection over everything between. While `v` is on, the primary cursor keeps its
  block under the terminal's underline, as the other cursors have theirs.

- **Making selections follows helix's rules.** `C` on a selection of several lines
  copies it that many lines down instead of one; `A-s` puts a cursor on an empty line
  and `S` keeps an empty piece between two separators, so `%` `A-s` `A` reaches every
  line; `C-d` and `C-u` move every cursor (`C-f` and `PgDn` move the primary, as in
  helix).

- **Several selections leave insert mode, indent, merge and undo as helix's do.**
  After `a` and `Esc` the other selections were one character too long; `>` with two
  cursors on one line indented it twice; overlapping selections after `v` `j` stayed
  apart; `u` and `U` brought back one cursor and now bring back every selection, where
  the typing began. A merged selection faces backward only when both pieces did.

- **With several selections, every key acts at every cursor**, as in helix. `~`, `J`,
  `R`, the glyph group, `Home`, `End`, `H`, `L`, `{`, `}`, `gg`, `ge`, `]f` `]p` and their
  kin, and in insert mode the arrows, `Home`, `End`, `C-w`, `C-u`, `C-k` and `A-d`
  used to reach the primary selection alone. Pasting two copied pieces at one cursor
  now pastes the first, not both joined.

- **Every cursor is drawn, as helix draws them.** With several selections, the other
  cursors disappeared in insert mode, and a cursor on a line end was not drawn in any
  mode, so `C` from the end of a line or `A` on several lines showed one cursor.

## 0.13.0 · 2026-10-26

Thirty-four commits, two days after 0.12.0. Most of them are themes: seven from the
editors people already use (`one-dark`, `github`, `monokai`, `dracula`, `tokyo-night`,
`catppuccin`, `gruvbox`), each drawing code and Markdown in its own colours, with seven
of the house themes retired to keep the set at ten. Light moods now space their greys
by contrast, so a selection or a table's cursor row is as easy to see on a light page
as on a dark one. On the command line: `:write-quit-all`, two-letter names for the
scoped search and replace panels, and a menu that lists commands only.

### Added

- **`:write-quit-all`** (`:wqa`, `:xa`), as in vim and helix: saves every file that
  changed, then leaves. A file that cannot be saved keeps the editor open. `:wqa!`
  writes over files changed outside, as `:w!` does, and leaves even if a file could
  not be saved, keeping that file's recovery copy for the next open. A buffer with no
  file is let go. The question about a save that would make a file many times bigger
  still stops both.

- **Two-letter names for the scoped search and replace panels**: `:sb`, `:sw`, `:sp`
  open search in every open buffer, the working directory and the project; `:rb`,
  `:rw`, `:rp` open replace in the same three. `:s` is still this file.

- **`:theme one-dark`.** Code and Markdown in One Dark Pro's colours, value for
  value: keywords purple, functions blue, built-in functions cyan, types yellow,
  strings green, numbers orange, fields red; headings red, bold orange, italic
  purple, inline code green, a link's text blue and its address purple, each mark
  coloured by what it marks. The page's ink and paper are One Dark's own text and
  ground, and everything else is worked out from them as in every other theme.
  Dark only: in a light mood it stays dark, and `:theme-mode light` says so.
  Variables are in the text colour, as helix and Zed draw them; where a grammar
  does not tell two things apart (Python's `self`, for one), neither can the theme.
  The MIT notices of One Dark Pro and Atom's One Dark are in `licenses/`, and the
  release archive carries them.

- **`:theme github`**: GitHub Dark Default and Light Default, the most installed
  theme in VS Code, and the first borrowed theme with both moods: `:theme-mode`
  turns it light or dark, each with GitHub's own code and Markdown colours.
  Keywords and operators red, functions purple, types and parameters orange,
  constants, numbers and built-ins blue, strings a pale blue (dark) or navy (light),
  HTML tags green; in Markdown, headings and inline code blue, quotations green,
  bold and italic in weight and slant only. Variables are the text colour, as in
  `one-dark`. Errors take GitHub's own error colour. Its MIT notice is in `licenses/`.

- **`:theme monokai`**: Monokai as VS Code ships it, built the same way. Keywords
  and operators pink, functions green, built-in functions and types cyan (types in
  italics), strings yellow, numbers and constants purple, `self` and parameters
  orange; in Markdown, headings green, bold and italic cyan, inline code orange,
  quotations pink, and a list item yellow as a whole, as VS Code colours
  `markup.list`. Errors take VS Code's own red, since the theme sets none. Dark only.
  Its MIT notices (VS Code, and the Colorsublime themes it comes from) are in
  `licenses/`.

- **`:theme dracula`**: Dracula, built the same way. Keywords, operators and HTML
  tags pink, functions green, built-in functions and types cyan (types in
  italics), strings yellow, numbers, constants and `self` purple (`self` in
  italics), parameters orange and italic; in Markdown, headings purple, bold
  orange, italic yellow, inline code green, link text pink and its address cyan,
  list markers cyan, and quotations italic yellow behind a cyan `>`. Errors take
  Dracula's own red. Dark only. Its MIT notice is in `licenses/`.

- **`:theme tokyo-night`**: Tokyo Night and Tokyo Night Light, built as `github`
  is, so `:theme-mode` turns it light or dark. Keywords and attributes purple,
  functions blue, built-in functions and types cyan, strings green, numbers and
  constants orange, parameters yellow, `self` and HTML tags red, comments italic;
  names in code a step brighter than the text, as Tokyo Night draws them, and all
  punctuation a light cyan. In Markdown each heading level has its own colour,
  from cyan at `#` to grey at `######` in Tokyo Night (the Light half uses its own
  darker inks); inline code, list markers, a quotation's
  `>` and a link's brackets are the punctuation cyan, link text teal, quotations
  italic. Errors take its editor error red. Its MIT notice is in `licenses/`.

- **`:theme catppuccin`**: Catppuccin Mocha and Latte, built as `github` is, so
  `:theme-mode` turns it light or dark. Keywords mauve, functions blue and
  built-in functions peach, both italic, types yellow and italic, strings green,
  numbers and constants peach, parameters maroon and italic, `self` red and
  italic, operators teal, punctuation and comments grey, comments italic. In
  Markdown each heading level has its own colour, red at `#` through peach,
  yellow, green and sapphire to lavender at `######`; bold and italic red, inline
  code green, list markers teal, a link's text lavender and its address blue,
  quotations pink. Its MIT notice is in `licenses/`.

- **`:theme gruvbox`**: Gruvbox Dark and Light (Medium), built as `github` is, so
  `:theme-mode` turns it light or dark: retro colours on a warm brown ground.
  Keywords red, functions and operators aqua, built-in functions orange, types
  yellow, strings green, numbers and constants purple, punctuation grey, comments
  italic grey. Names, parameters and `self` stay in the text colour, as the
  original vim Gruvbox draws them (the VS Code port paints them blue). In
  Markdown a heading's title goes red, orange, yellow, green, blue and purple by
  level while its `#`s stay grey; bold orange, inline code aqua, a link's text
  grey and its address purple. Its MIT notice is in `licenses/`.

### Changed

- **The command menu lists commands only.** Shortcuts such as `:wq`, `:qa` and `:bc`
  no longer take a line of their own; each shows in brackets beside its command,
  and typing one shows that command's line. The root menu has 63 entries where
  0.12.0 had 70.

- **墨香's light text is `#2A2923`, at the paper's own hue.** It was a green-leaning
  `#262A27`, and every grey between it and the cream paper (line numbers, markers,
  table rules, the selection) leaned olive. The contrast is the same 12.2:1.

- **Light moods space their greys by contrast.** The shades between a theme's
  text and paper used to be mixed in equal sRGB steps, which on a light page
  come out about a quarter closer together than on a dark one. Each step is now
  the same contrast ratio, so a light page's selection, a table's cursor row and
  its column stripes stand as far apart as they do on a dark page, and grey text
  is a shade darker. Dark moods are unchanged.

- **Warning: `:word-show` is `:word-mark`, and it takes one of `off`, `color`, `ink`, `tint`,
  `line`.** `on` is gone: it meant "whichever way it was drawn last", while naming a
  way turned the mark on as well, so one argument was setting two things. Every
  value now says what the page will show, as `:wiki-mark` and `:render` do, and a
  bare `:word-mark` reports which. In the config, `show_segmentation` is folded into
  `word_mark = "off"`; a file that still has it is told so. The settings panel's two
  rows are one. `:word-show` points at the new name.

- **Warning: the `amber`, `kiln`, `firefly`, `mogao`, `cyanotype`, `complement` and `meridian` themes are gone**, to
  keep the set at ten. A config that names one keeps the default theme, and the config
  check says the name is not a theme's.

- **The line number of every line a selection touches is in the writing's colour**,
  the rest in the usual grey, as in Zed, VS Code and helix. A line whose break `x`
  took is lit; the line after it is not. The current search hit's number is still
  red.

- **A `.jj` or `.svn` checkout is a project.** The project root is the nearest folder
  with a `.yumete`, or else the nearest with a `.git`, `.jj` or `.svn`, as helix's
  markers go; a jj repository without git and an svn checkout used to be rooted
  wherever you started.

### Fixed

- **A footnote is drawn as one, all the way down.** A note hard-wrapped over several
  lines had only its first line set back in grey, and the rest drawn as writing. The
  indented lines that follow `[^1]:` belong to the note, after a blank line too, and
  so does a plain line straight after its text, as GFM and pandoc read them.

- **`*.{md,txt}` works in the search panel's include and exclude fields.** A comma
  inside braces belongs to the glob, as in VS Code's; the field used to split there
  and report the whole search as written wrong.

- **A replacement across files says how many read-only files it skipped**, instead
  of a count one short with no reason. `r` on a hit in a
  read-only file says the file is read-only, not that the line has moved.

- **A window too narrow for a sidebar draws none.** Under 36 columns the keys already
  went back to the text; a panel four to six columns wide was still drawn, a number
  and an ellipsis to a row.

- **`:help` no longer lists `D C`**, which are not bound under the helix keymap, and
  the label on `:toc`'s argument says it is the heading's place in the list, not a
  heading level.

- **`:w` keeps a hard link.** A file with a second name was saved by writing a new
  file and renaming it over the old one, so the other name went on holding the old
  text, and the file's own attributes — Finder tags among them — were left behind.
  Such a file is now written in place, as vim and helix write it, with the old
  contents kept aside until the new ones are on disk.

## 0.12.0 · 2026-10-24

Nine commits, one day after 0.11.0, nearly all of them from using the grid on real
files. One of them matters: `Space t y` and `Space t p` split a two-line value and
wrote the cells below it two rows down, without a word. The rest is `t` at the cell
layer doing what the opening message said it would, a double click that goes into a
cell, a grid that scrolls by screen lines, and helix's `f` running on over line
breaks.

### Added

- **`t` at the cell layer is `Space t`.** A till stops before a character, and at the
  cell layer there is none to stop before — the whole cell is the unit — so there the
  key opens the table's group: `t o` back to the source, `t H` the heading, `t r` a
  row. Inside a cell, and everywhere outside the whole-window grid, `t` is till as it
  was. 0.11.0 shipped without it, while the message a delimited file opens with was
  already telling you to press `t o` to go back to the source; under 0.11.0, `t o`
  searched the cell for an `o`.

- **A double click goes into a cell**, with the caret on the character clicked; a single
  click still selects the cell. Terminals report presses, not clicks, so two presses on
  the same place within 400 ms are paired into one.

### Changed

- **The whole-window grid scrolls by screen lines, not by records.** A record whose cells
  wrap or hold line breaks counts for the lines it takes, so `scrolloff` is kept above and
  below it, and the cell the caret is on is kept on screen whole. Before, `j` into a
  record eleven lines tall threw it to the middle of the screen. The page still starts
  where a record starts, so a tall record scrolls off in one piece.

- **Under the helix keymap, `f` `t` `F` `T` run on over line breaks**, the way helix's
  own do — measured against helix in a terminal: `f d` on `ab⏎cd` lands on the `d`
  below, `2f d` counts past lines, `t d` stops on the line break when `d` opens the
  next line. They used to stop at the end of the line under both keymaps. The vim
  keymap keeps vim's line-bound `f`. A miss says whether it searched ahead or
  behind; inside a cell the cell is still the bound.

### Fixed

- **A column is as wide as the rows on screen need.** The widths were measured over a
  fixed number of rows from the top, and those could include rows below the last one
  drawn: a long value further down widened its column while nothing on screen needed it.
  Now only the rows that are drawn count, and a row with the wrong number of fields does
  not count at all, unless the caret is typing in it.

- **`Space t y` and `Space t p` take a column one record at a time.** A record whose field
  holds a line break is written on two lines, and the column was walked a line at a
  time: on a 41-row table it went out as 42 values, the two-line one as two halves with
  their quotes, and `Space t p` wrote every cell below it two rows down — with the row and
  column counts unchanged, so the table still read as a good one. A value with a line
  break now travels quoted, as one line of a one-column TSV, and comes back whole. A `|`
  table, whose cells are one line, refuses such a column whole and says which value
  holds the break.

- **`Space y` at the cell layer copies the cell.** It copied the one character the caret
  sat on, while `y` took the whole cell: at that layer the cell is the unit and the
  character selection is one wide. It now copies what `y` takes — the cell's value, the
  run of cells standing, or the records selected — to the system clipboard.

- **The record panel shows a cell's value, not its bytes.** A two-line field read
  `"first line second line"` there, with its quotes and without its line break, while
  the grid drew it on two lines. The sidebar now breaks it where the writer did; the floating panel,
  one line to a field, shows the break as `␊`.

## 0.11.0 · 2026-10-23

Seventy-three commits, five days after 0.10.0. Most of them are one feature: a
table is a **grid**, and a cell is the thing a key means. The rest is vim's
sentences and paragraphs measured against vim, a file explorer measured against
helix, and a search that no longer reads the file it is writing.

### Added

- **A table is a grid, and the cell is the unit.** Open a `.csv`, a `.tsv`, a
  code table or a markdown table and `hjkl` walk **cells** rather than
  characters: `h` and `l` cross to the next cell at the cell's own two ends,
  `j` and `k` keep the column, `0` and `$` are this row's first and last cell
  (`gh` `gl` `gs` under the helix keymap), and `Tab`/`S-Tab` step on regardless
  of which layer you are standing at. The status line names the column you are
  in — 「列 3 [碼]」 — so a 123,380-row 拆分表 is readable without counting
  commas.

  **The keys say what they say about the cell.** `c` replaces this cell (the
  most pressed key in a grid), `d` empties it and leaves the delimiter, `y`
  yanks it, `x` selects this whole **record** — every line of it, where a
  quoted field runs over several — and `%` selects the whole table, heading and
  all, rather than the chapter it sits in. `A-d` and `A-c` do the same without
  touching the register, key for key with the text. `v` then `h`/`l` grows the
  selection by whole cells. `i`/`a` go in before the first character and after
  the last.

  **`p` puts in and `R` writes over**, and that division is the grid's own: a
  row's cell count belongs to the table, so the only thing it can take *in*
  without changing shape is a whole record — `p` below, `P` above. A cell, a run
  of cells, a block copied out of a spreadsheet: all of those can only be
  written **over** what is there, and that key is `R`. A run of N cells and an
  N-column row are the same text, so one key covers both.

  **Two layers, and `Enter`/`Esc` between them.** The top layer is where the
  grid opens and the whole cell is the unit; `Enter` goes down into the cell,
  where this is an ordinary editor over one field — `j`/`k` walk the cell's own
  rows before they leave it, `o` and `O` open a line *of the cell* rather than a
  row of the table — and `Esc` comes back up. `Esc` never leaves the grid.

- **`空格 t` is the table's command group.** `空格 t r`/`R`/`d` add a row below
  or above and delete this one; `空格 t j`/`k` move this row; `空格 t y`/`p`
  yank and paste a whole column; `空格 t i` is the record panel; `空格 t H` says
  whether the first row is a heading; `空格 t e` opens this table's schema in
  the other half, writing one out if there is none; `空格 t /` and `空格 t ?`
  search **column by column** — 「who used it」 — with `空格 t1/` for column 1
  only and `空格 t2-10?` for columns 2 to 10, and `n`/`N` walk what they found.
  `:table-jump 木` goes to the row this table calls 木. `空格 t ]`/`[` walk to
  another table, and a different column count is no obstacle.

  The group is on `空格 t` and not on `t`, because `t`/`T` is vi's till and
  stays that.

- **Three surfaces, one model.** `空格 t o` is the source, where `|` is just a
  character and the text's own keys apply; `空格 t b` is table keys over the
  file as it is written, commas and tabs still visible, the rows no longer
  wrapping so you can count which column you are in; `空格 t t` hands the whole
  window to one table and draws the delimiters as rules, and `空格 t q` hands
  the window back. In the whole-window grid the heading row is drawn rather than
  stood on, the line numbers are this table's own rows, and the cursor cannot
  walk out of the file. `空格 t w` cycles how a cell too wide for its column is
  drawn: wrapped under itself, cut at the cap with a `>`, or whole.

  **A table can have no rows at all**, and a heading is not one of them: delete
  the last row and the grid draws the column names and nothing else, the status
  line writes 「行 —」, and every key that means 「this cell」 says there is
  none. `空格 t r`, `o`, `O` and `p` open a row with this table's own columns in
  it.

- **A stretch inside a document can be a table too.** A code table pasted into a
  chapter, a `dict.yaml`'s body under its front matter, LaTeX's `tabular`: put
  the cursor in those lines, `:table-render basic`, and it is a grid —
  `:table-render off` comes out and not one byte has moved. It only **reads**:
  walking cells, `空格 t g`, the two searches and the column yank all work,
  while every key that would rewrite a whole row is refused. A code table is
  somebody else's data and what surrounds it is somebody else's prose; to really
  tidy it up, `:convert-table` it into a table first, so that the file itself
  says on every line what it is.

- **`空格 e` and `空格 E` browse one directory at a time**, the way helix does
  it: the picker component with a directory in it, `../` on the first line,
  typing filters, `Enter` goes into a directory by reopening the picker rather
  than closing it. `空格 e` starts at the project root and `空格 E` beside the
  file you are in. The floor is the one `空格 f` already walks, so hidden files,
  `.gitignore` and `target` are treated identically.

- **`空格 空格` turns the page and `空格 退格` turns it back.** A reader's thumb
  is already on the space bar, and here the space bar leads the menu — so
  turning a page is pressing it twice. A whole page, the same step as `C-f` and
  `C-b`; `J` and `K` are still the half-page pair.

- **`:keymap-yumete-flavor` — a short list of changes laid over helix or vim**,
  not a third keymap. 「We only modify limited cases. This keeps the majority of
  helix/vim keymap and is easy to maintain.」 The set holds one item today: `d`
  and `c` do not fill the register, and `A-d`/`A-c` are the pair that cut.
  Three layers rather than four — `[keys.normal]` over the flavour over the
  preset — and the command says when `[keys.normal]` has covered it.

### Changed

- Warning: **Breaking: `:yank-on-delete` and `[editor] yank_on_delete` are gone.**
  That behaviour is the flavour's single item now: `:keymap-yumete-flavor on|off`,
  or `[keys] flavor`.

- Warning: **Breaking: the sidebar is one command.**
  `:sidebar [off|explorer|buffers|outline|search|info]`, bare to report, `off`
  closes both sides, a name opens that panel on the side it belongs to. 「The
  location of each type of panel is fixed by yumete and users cannot change it
  to left and right themselves. This makes our model concise and stable, and
  also makes it less buggy.」 The four old commands have signposts, `files` is
  now `explorer`, and the `[sidebar]` config table is gone — **a config file
  that still has one does not load at all**, since every table refuses unknown
  fields, so take the table out before upgrading. Rather more was deleted than
  added, and the empty document panel `空格 4` used to open came out with it.

- Warning: **Breaking: 碼表 are no longer looked for in
  `~/.local/share/yumete`.** That directory sat first in the search order and
  the error message told people to put tables in it, so anyone who ever copied
  one there had it silently covering 宇浩's own — which updates with the
  install, and lost anyway. One Linux reader was stuck exactly there: `yuman
  yume update` fetched a new package, 拼音 still did not work, and
  `:yume-where` showed an 08-28 table (`YFL3`, `YTB1d`) in the first layer.
  Naming your own directory is now one road only, `[ime] data_dirs` — a line of
  configuration can do it, copying a file into a directory cannot, and that is
  the point. The directory itself stays: word lists, the line each file was
  last left on, and sessions are still read and written there.

- **One rule for twenty-three switches.** Bare reports, `on`/`off` sets,
  `toggle` flips — the same three answers from every one of them.

- **vim's sentences cross lines, its paragraphs break on blank lines, and a
  motion that cannot move fails.** Measured against vim rather than reasoned
  about: `)` goes to the next sentence instead of selecting this one, and an
  exclusive motion follows vim's own rule about the last line. The sweep that
  compares the two keeps a list of the differences that are **meant** to be
  there, and it starts empty, because the first five entries on it turned out to
  be this editor's bugs.

- **A hyphenated name is recognised before the arguments are read.** `:wiki
  panel on` looked up an entry called 「panel on」, `:search project` searched
  for a path called `project`, and `:table check`, `:theme mode`, `:indent tab`,
  `:pipe to`, `:replace buffers` and `:view-wrap vertical` all did something
  that looked like success. Nine commands have both a subcommand and a first
  argument wide enough to swallow its name; the gate now asks the first word
  only, and a word an argument declares for itself still wins, so `:indent
  basic`, `:view-wrap off`, `:theme 墨香` and `:write ./all` are unchanged.

- **The 「did nothing」 notice and `--help` teach spellings the editor really
  has.** `--help` was offering four the parser refuses, and `:view-preview on`
  answered 「so `:preview` did nothing here」 about a command retired two
  releases ago. A string is the one kind of documentation nothing walks, so
  `--help`'s output and that notice are now walked by tests against the command
  table. `:cy` used to be `:clipboard-yank`, and prefix fallback sent it to the
  `cyanotype` theme — a vi hand reaching to copy landed in the theme switcher.
  Eleven retired names gained signposts, and prefix fallback no longer reaches
  into the values.

### Fixed

- **The 拆分表 opens five times faster.** Every line of the file was read to
  build a record boundary, and the lot thrown away when none of them joined. A
  `"` is the only thing that can join two lines into one record, and the real
  123,380-line table holds not one — so asking the chunks for a quote first (a
  memchr over 8 MB) settles it. Opening falls from 250 ms to 49 ms, and an `Esc`
  out of a cell from 50 ms to 1 ms, which filling a row used to pay once per
  cell. A file that does hold a quote walks exactly as it did.

- **Eleven things the grid got wrong, found by sweeping it rather than by
  reasoning about it.** Every key pressed on every shape of cell — empty, one
  character, quoted, holding the delimiter, holding a line break, the first cell,
  the last, the only one — across three surfaces and both keymaps, with `u`
  after every square that moved the file, and then again on shapes taken from
  the real table instead of invented. Among them: a quoted cell doubled its
  quotes, cutting a ragged record and putting it back lost it, a quote that never
  closed went through the sort, and a table deleted down to zero rows drew its
  heading a second time as row 1 — after which `i` typed a one-column record
  under a three-column schema and `d`/`y` named a cell that was not there.

- **A search no longer reads the file it is writing.** `ye --grep word . >
  out.txt` found `out.txt`, read back what it had just written, and wrote it
  again: one such command reached **315 GB** and left 1.6 GB on a 926 GB disk,
  silently from beginning to end. The walk now asks `fstat(1)` for the identity
  behind this process's stdout and skips that file — identity rather than name,
  so a symlink and a second path to it are both caught — and says on stderr
  which file it did not look at.

- **The cursor is drawn on the cell the editor counted.** Under `ambiguous_width
  = "wide"`, two presses of `l` on `a—b—c—d` put the status line on 「列 4」
  while the highlight sat a cell to the left, one cell further out per `—`. The
  editor counts `—` as two cells and ratatui leaves it one, so a two-cell glyph
  painted over its neighbour. The private-use half of this was fixed in October;
  both halves are now one predicate, 「this end counts two cells where Unicode
  Annex #11 leaves one」.

- **`:yume-menu-size 3` says 3.** It used to answer with the previous number and
  only tell the truth when asked twice: the clamp runs a frame later, and the
  status line is written in this one.

- **`--shot` survives a closed pipe, and the command list keeps the entry you
  are on.**

- **The search panel rescans whichever file you edited, by name.**

## 0.10.0 · 2026-10-18

Seven commits, the day after 0.9.0. The input method's keys gathered under one
`空格` group, a second group for what you had open before, and a data page that
says enough to diagnose an install from a screenshot.

### Added

- **`空格 o` opens something you had open before.** `o f` the files you have opened
  under this project, newest first; `o g` the same list with every project in it;
  `o p` the projects you have worked in — choosing one goes there and starts again,
  with that project's files already open, no command to copy and no Enter to press;
  `o r` takes up this directory's last session and **adds** it, so nothing you have
  open is closed. The commands are `:recent-files`, `:recent-files-global`,
  `:recent-projects` and `:resume`.

  Almost nothing new is written down for it: the file list is the one yumete has kept
  since it learned to put you back on the line you left, and the project list is one
  line per directory beside it. Two pickers for the files rather than one with a
  switch, because a picker is in Insert from the moment it opens — a digit typed
  there is a digit in the query, not a key.

### Changed

- Warning: **Breaking: `--continue` is now `--resume`, and `-r` is its short name.** One
  word for one thing, and it
  is the word that still reads correctly as a command inside a running editor:
  `:resume` takes up a session that was interrupted, where `:continue` would be
  asking to continue something that never stopped.

- Warning: **Breaking: the IME's keys are one group now, `空格 z`, and `空格 空格` is
  gone.** The letter under `z` is **the letter Yume gives the same thing on its own
  ⌃⇧ chord**, so a hand that knows one knows the other: `m` when a word commits
  (⌃⇧M), `y` prediction (⌃⇧Y), `i` pick a scheme (⌃⇧I), `n` the next scheme (⌃⇧N),
  `/` the 拆分 beside a candidate (⌃⇧/), `3`–`9` candidates on a page (⌃⇧3–9). The
  three settings with more than two values put them one level down: `z p b`/`m`/`i`
  for the candidate bar, `z e o`/`c`/`p` for the preedit, `z m 0`/`d`/`u`/`f` for the
  commit method. `空格 z z` turns the engine on and off, which is what `空格 空格`
  did. The letters Yume uses for things this editor has no answer for — `O U D L H K
  J A .` and `0` — are left empty, so the day one of them arrives the key is already
  the same on both sides.

- **`:yume-where` names every file it found, and the format stamp each one carries.**
  The page used to fold the list after four names (「… 共 19 個」), and the four it
  kept were never the ones in question: a reader whose 拼音 has gone missing needs to
  see `data/pinyin.yflb` on the list, not a count. Each line is now the path **as it
  was found**, so the two layouts in the wild are told apart at a glance — 宇浩's own
  tree and the macOS bundle keep `data/pinyin.yflb`, an older Linux install lays the
  same file flat — followed by the file's magic (`YTB20260828`, `YFL20260913`). A
  table one format generation behind is refused by the engine with nothing said but
  「bad magic」; now the page says which generation it is, and a report about an
  install that types no 拼音 can be one screenshot.

### Fixed

- **`--shot` waits for the file picker's walk.** `ye --files PAT --open --shot`
  photographed 「没有符合的」 and a turning spinner on a tree the pipe walks in eleven
  milliseconds: a still picture waited for the search's background walk but not the
  picker's, which moved off the drawing thread three days later. Driving the picker
  with `--keys` was never affected.

## 0.9.0 · 2026-10-17

Forty-seven commits since 0.8.0. The table modes, the candidate bar's three places,
and a diff that shows both drafts.

### Added

- **`mi c` takes the table cell the cursor is in** — `mi c c` replaces the whole
  cell, `mi c d` empties it, `mi c y` copies it. Replacing a cell outright is the
  commonest edit a table gets and it had no key at all; now it has the one Helix
  spells for "the thing I am inside". It works at every level a table is read at,
  an empty cell counts as a place (so `mi c c` fills one in), and in a code file
  the same keys still take the comment.

- **A count gets a hint panel of its own.** Type `10` and a small table appears, the way
  `空格` and `g` already do: `J` welds ten lines into one, `gg`/`G` go to line ten,
  `gt`/`gc`/`gb` take the tenth row on the screen, `A-.` (`;` under the vim keymap)
  finds the tenth match after an `f` or a `t`, and one last row says that every other
  key simply repeats ten times. It lists only the keys where the number is not a repeat
  — fifty-seven of them take a count, and a panel holding all of those is the keymap
  over again.

### Changed

- **Walking down a column lands on a character, not past one.** `j` from a long cell
  into a short one in the same column used to park the caret on the space beside the
  wall — drawn, but not a character of the cell. It now stops on that cell's last
  character. Insert mode keeps the far end, which is where appending happens.

- **In the full-window grid a line is a cell, and a line number is a row.** `g h`,
  `g l` and `g s` — and so vim's `0`, `$` and `^` — go to the ends of the cell
  rather than the ends of the row, where they used to park on a wall; `Home` and
  `End` with them. `1G`, `2G` and `g g`/`g e` count the rows the gutter draws
  instead of the file's lines, so `2G` is the second record even when the table
  starts halfway down a chapter, and `g e` lands in a cell instead of on the last
  row's `|`. Outside the window nothing changes.

- **In the full-window grid, a word motion stays in its cell.** `w` `b` `e`, `f` `t`
  `F` `T`, the sentence pair `H` `L`, `{` `}` and the text objects all stop at the
  cell they started in — they used to run across the wall into the next column and
  drag the separator into the selection. Crossing is what the fine keys are for:
  `h`/`l` a character at a time, `j`/`k` a row, `Tab`/`S-Tab` a cell. `f` and `t`
  simply do not find a character in another cell, rather than moving part of the way
  there, and a bracket has no match outside the cell. The three levels drawn in the
  document (`t o`, `t b`, `t f`) are unchanged: there the separators are text.

- **A record selected in the full-window grid lights as one band.** `x` selects the
  row, and the highlight used to appear on the caret's cell alone, so the rest of the
  record looked untouched; a selection that reached across a wall was drawn nowhere
  at all. Every cell the selection reaches is now lit, the gap between two selected
  cells with it, and a cell the selection runs past is lit to its box rather than to
  the end of its letters. Two cells of the same drawing were wrong with it: a caret
  resting outside a cell's content (which `x` leaves on the row's last `|`) is drawn
  on that cell's last character instead of scrolling the cell, and a cell that fits
  its column is never scrolled at all — `reads` in a five-wide column used to turn
  into `<ads` the moment the caret stood on its last letter.

- **`l` no longer wastes a press at the end of a row in the full-window grid.** It
  used to land on the line's newline — a place the grid has no column for, so the
  cell scrolled inside itself and drew `dog` as `<g`; a second `l` then went on to
  the next row. One press now goes from the last cell of a row straight into the
  first cell of the next, and never onto a separator.

- **An empty cell can be walked into again, and the grid pages with the same keys as
  everything else.** Two things on the way to 全窗表格 becoming a view that only ever
  touches content:
  - `| one |  | three |` — the blank cell is reported at a single offset, and that
    offset was one of the two spaces drawn as part of the wall beside it, so it was
    hidden along with the wall: `l` ran `one` → `three` and the middle column could
    not be reached from the keyboard at all. On a 拆分表, four cells in five are
    blank. No run of hidden characters may now swallow the place a cell begins.
  - `J` `K` `L` `H` no longer page in a grid. Outside one they are 合併行, 篩選多重
    選區 and the two sentence motions, and paging moved off them everywhere else long
    ago. The grid now pages with the same six keys as the rest of the editor — `C-n`
    `C-p` (two thirds), `C-d` `C-u` (half), `C-f` `C-b` (whole) — of which it was
    missing the first two.

- **Every key stands on the wall between two cells, and whole rows can be cut and
  pasted.** Three changes with one rule behind them: in a table a character you can
  see is a character the caret can sit on, and an edit is allowed when the table is
  still a table afterwards.
  - `h`/`l` now stop on the `┆` between two cells, once, instead of crossing it in a
    press — it is drawn, so it is a place. The space either side of it is drawn
    nowhere and is still skipped, so a wall costs exactly one press.
  - `j`/`k` now stop on the `| --- |` rule row wherever it is drawn (`t b`, `t f`).
    `d` there says 「分隔行是畫出來的——用 t < = > 改對齊」, which names the keys that
    do change it — a message the generic refusal used to print over the top of.
  - `x d`, `2x d` and `3x d` take whole rows out and `p` puts them back. Taking a row
    takes its own walls with it and leaves every surviving row whole, so nothing is
    damaged; a wall taken out of the *middle* of a row still is, and still refuses.
    `t d` now puts the row it took in the register on a Markdown table as well as on a
    `.csv`, so `t d` then `p` moves a row.
  - **全窗表格 `t t` is the exception, by design**: there the separators are not part
    of the text at all, so no motion stops on one. 「`to`, `tb`, `tf` are about the
    texts (content + separators though rendered), and `tt` is only about the content.」

- Warning: **`:git-diff` and `:diff` now show the paragraph before and after, not one
  hybrid line — and a wholesale rewrite no longer refuses to diff at all.** The word
  diff used to run over the whole file at once and give up past 1200 word-edits with
  「差得太遠」, which is what an afternoon of rewriting costs; and what it drew was a
  single line carrying both drafts' marks, a sentence nobody ever wrote. It now pairs
  the lines first and diffs the words inside each pair, so there is no practical
  ceiling, and each change is two rows:

  ```
  2-  她伸手去碰，指尖一涼。
  2+  她伸手去碰了碰，指尖一涼，那朵花就化了。
  ```

  the old draft's line number on the `-` row and the new one's on the `+`, each row on
  a faint ground and the changed words brighter — the same four colours `空格 x` has
  always used. `gf` from **either** row goes to where that change is now.

  The filename is gone from the rows: the whole report is about one file, which the
  buffer's own name already says, and repeating it cost 25 cells of every row on a
  long filename.
- **`空格 x`, `空格 X` and `:git-diff` are one diff drawn three ways.** They used to
  compute it three times over, and differed in four things: the sidebar had no line
  numbers and no word marks at all, its rows wore the strength of ground meant for a
  few characters rather than for a whole row, the float could not wrap so a long
  paragraph simply stopped at the edge with nothing to say it was cut, and a
  multi-line hunk listed every old row before every new one. All three now read the
  same builder: `537-` / `533+`, a faint ground per row, the changed words brighter,
  each line against its own earlier draft, and the float wraps the way the page does
  (禁則 included), continuation rows indented to the text column.
- **A report about one file no longer repeats the filename on every row.** `:check-punct`,
  `:check-usage`, `:check-charset`, `:check-names`, `:table-check` and 習慣詞 all said
  `ch01.txt:12: …` on every line of a report that was about `ch01.txt` and nothing else;
  the buffer's own name already says which file. The row is now `12: …` and `gf` still
  goes there. `:grep` and `:diagnostics-all` keep the name — they span files, so there
  it is the thing that differs.
- **A generated report is read, not edited.** `:git-diff`, `:diff`, `:check-punct`,
  `:count-progress` and the `:write` verification stay fully rendered wherever the
  cursor is — the markup no longer opens up under it — and no info panel follows the
  cursor in one. `空格 n` still answers if you ask it.

- Warning: **Breaking: the candidate bar has three places now, and the two commands are
  spelled differently.** `:yume-panel full|off` is `:yume-panel box|bottom|inline`, and
  `:yume-preedit header|code|top` is
  `:yume-inline-preedit off|composition|preview`; the config keys are `[panel] display`
  and `[panel] inline_preedit`. The old spellings are gone, not aliased.

  - **`box`** is the bordered list beside the caret, as before.
  - **`bottom`** is the same list laid across the **command row** — the last row of the
    window, reserved whether you are typing or not, so the manuscript loses nothing.
    `off` used to draw nothing at all and `Tab` summoned the box for one word.
  - **`inline`** is that strip moved under the line you are writing, covering it, so
    the candidates are where the eyes are. Set 竪排 it is a 縱 instead of a row — the
    column left of the one being written — and with no line under the caret it flips
    to the one above.

  The strips are the box moved, not a different thing: the same markers, the same ink,
  the same highlight; `1`–`9` pick, `=`/`-` page. What they drop is the 拆分 and 注解 a
  bordered row has space for — a strip carries the number and the character and nothing
  else. How many fit is measured against the line, so a narrow window shows fewer;
  `[panel] page_size` is still the ceiling.

  Under `bottom` with no command row (`[editor] command_line = false`, or a window too
  short for two rows) the candidates go on the status line while you compose. A `:`, a
  `/` or a picker takes that row for itself, so the bordered box comes back while you
  type into one of those.
- **`Tab` asks the 字典 on the first press, whatever the panel setting is.** With the
  candidates always on screen there is nothing left for it to summon, so the two-press
  detour under `off` is gone.
- **The arrow keys walk the candidate list, and PageUp/PageDown page it.** Two arrows
  move the highlight and two page, and which two follows what is drawn: the box in 橫排
  is a column, so `↓`/`↑` move and `→`/`←` page; the box in 竪排 runs right to left, so
  `←`/`→` move and `↓`/`↑` page; the row at the foot runs left to right in both
  layouts, so `→`/`←` move and `↓`/`↑` page; `inline` follows the page, so it is the
  row's mapping in 橫排 and `↓`/`↑` to move, `←`/`→` to page in 竪排. Past the last
  candidate the highlight runs on into the next page. All of these used to be
  swallowed.
- **`--shot` answers the `:yume-…` settings now.** `--keys=':yume-panel bottom\ni…'`
  used to draw the box and print 「nobody acted on this」: the whole family was treated
  as 「needs the event loop」, though five of them only move a dial on the session. The
  offscreen path answers those five between one key and the next, which is what lets a
  frame be taken of each candidate-bar setting at all.
- **`:yume-commit default` hands the 上屏方式 back to the scheme.** The three methods
  are each a particular one, so once you had set one there was no way back to 「this
  scheme decides」 — which is what leaving `[ime] commit` out of the config has always
  meant — short of editing the file. `default` is that word, in the command and in the
  config alike.
- **The 設置 page has the 上屏方式, and 候選旁的拆分 moved into 輸入法.** `[ime] commit`
  was the one `[ime]` key with no row; it is the second row of the group now, factory
  `預設`. 候選旁的拆分 (`:yume-chaifen`) sat under 標記, which is about what the
  manuscript draws — it only does anything while you are typing, so it is with the
  candidate bar now.
- **`:yume-panel`, `:yume-inline-preedit` and `:yume-menu-size` no longer ask for a
  碼表.** All three say where things are drawn and how many of them, which is a setting
  the session carries whether or not a table is loaded — the config file sets all three
  at startup with nothing loaded. With no 碼表 they used to answer 「還不行，需要：載入
  碼表」 and offer a `!` that would have loaded a table so you could move the candidate
  bar. `:yume-chaifen`, `:yume-commit` and `:yume-autocompletion` still ask: those
  three reach the engine.
- **The code is drawn in one place.** It used to appear beside the caret and at the
  right end of the status line whenever the panel was off and nothing was inline; it
  now heads the candidates, wherever they are.
- **A word anywhere in a command's name now finds it.** A name is a path of
  hyphen-separated words, so typing `panel` offers `:yume-panel` and `:wiki-panel`
  alongside the `:panel-…` family rather than only the ones that begin with it, and
  `scheme` finds `:yume-scheme`. They are listed after the prefix matches and drawn as
  the guesses they are. The scored guess layer below this one could not do it — `panel`
  is a low-information word in that table, so it never cleared the threshold.
- **`C-p`/`C-n` on the `:` and `/` prompts now walk the history, not the completion
  menu.** `Tab`/`S-Tab` walk the menu, as they always did. The editor opens the
  completion menu as soon as you press `:`, so those two keys could never reach the
  history before — which is what vim and helix both give them.
- **Either direction reaches the whole history on its own.** From a prompt you have not
  walked yet, `C-p` starts at the newest command and `C-n` at the oldest, so you can
  come at the list from whichever end is nearer. Both stop at the far end instead of
  wrapping, and forward past the newest no longer empties the line — `C-u` does that.
- **`空格 N` no longer takes the keyboard.** It opens the character panel in the
  sidebar and leaves the caret in the text, so you can keep typing — the same rule
  `空格 K` already kept. `C-w w` walks in when an answer needs scrolling.
- **The character panel answers for every character, not only the ones in the 拆分
  table.** 統一碼 and the new 統一碼區塊 are computed from the character itself, so a
  symbol, a letter or an emoji now gets `U+203B` and `General Punctuation` instead of
  one line saying there is nothing to show. Where the 拆分 is genuinely missing, that
  is said underneath, quietly, after a blank line.
- **`gK` is gone.** It joined a line onto the one above, and neither vim nor helix has
  it: in both, joining upwards is `k` then `J`, which is two keys you already know. A
  config line still puts it on one key if you want it — `"z" = "kJ"`.
- **A bare `G` now does nothing under the helix keymap**, which is what helix does — `ge`
  is the last line there. `30G` still goes to line 30 under either keymap, and under the
  vim keymap a bare `G` is still the last line, as in vim. It used to be the last line
  under both, which was never a decision anybody made.

### Fixed

- **Eleven older faults the review turned up, mostly around tables.**
  - A one-column table with a `| --- |` rule row is a table. Two halves of the editor
    disagreed: the door entered the mode and said 「表格：1 欄」, while the renderer
    and the guards said no — so the mode protected nothing and `x d` cut the header
    off, leaving an orphan rule row.
  - A `.csv` with a schema beside it opens on its first row of data. It used to open
    on the frozen header: the status line read out a column name and the arrow keys
    walked along it.
  - A comma inside a quoted field is a character in that field. 完整 drew a wall
    through `"one, two"` (the other two levels never did), and a row holding one
    could be cut but not pasted back, because the two counted cells differently.
  - Deleting a whole table is allowed — nothing is left to damage. `%d` in a document
    holding a table, or in a whole `.csv`, used to be refused.
  - The header row refuses with its own reason instead of the divider's.
  - `I` and `A` in the full window go to the ends of the cell, not the ends of the
    row, which are walls.
  - Walking down a column into a narrower cell stays in that cell instead of landing
    on the row's closing `|`.
  - A count larger than the rows that are left selects the rows that are left: `4x`
    on three rows is `3x`, and the `d` after it takes three rows rather than one
    character.
  - A wide glyph no longer carries the caret onto the `>` mark; the cell scrolls, as
    it already did for Latin letters.
  - Pasting a row back into a table whose last line has no trailing newline works.
  - `m m` says when the other half of a pair is in another cell, instead of doing
    nothing in silence.

- **Six things the day's own table work had broken.** A `.csv` read in the full
  window now hides its comma the way a `|` table hides its wall — the caret used to
  stand on the separator, where the row reports the cell *before* it, so a forward
  `w` was dragged backwards. `Tab` no longer stops in the `| --- |` row (standing
  there was decided for `j`/`k`, which walk lines; `Tab` walks cells and that row has
  none). A selection on a wrapped row lights every line of the record instead of
  leaving holes where the short cells are, and a selection inside a cell that has
  scrolled is painted where the characters actually are — and a selection that merely
  *reaches* a cell's last character stops there, where only one that runs on past the
  cell lights the empty part of its box. In Insert, `→` can reach the
  place at the end of a cell where appending happens. And in a `.csv` the caret is
  drawn on the last cell's last character rather than one column past it.

- Warning: **Five ways to break a table are shut, with the rule the cuts already
  follow**: an edit goes through only if the table is still a table afterwards.
  - After cutting a row, the caret was left on the next row's leading `|` — and the
    grid draws a caret outside a cell on that cell's last character, so it looked
    like an ordinary in-cell cursor. One `i` then wrote before the pipe and the table
    split in two.
  - `o` and `O` inside a `|` table opened a blank row and put the caret on **its**
    leading `|`, with the same result; `O` on the header row also wedged the new row
    between the header and its `| --- |`, which Markdown needs adjacent. Both now go
    the way `t r` already went.
  - `:%s/---/xxx/g` was accepted because every row kept its cell count — and the file
    stopped being a table at all. A rule row now has to stay a rule row.
  - `] 空格` put a blank line between two rows, leaving a headerless second table.
  - And the insert side now asks **where** the text lands, not only what it is, so a
    caret outside a cell refuses the keystroke instead of damaging the row.

- **`w` in a table no longer drags the selection across the cell wall.** In `空格 t f`
  and `空格 t t`, a word motion from a cell's last word swallowed the trailing space,
  the wall and the next cell's cushion, and left the caret in the next cell — so `w` on
  the `p` of `| some people | love me |` selected `eople ┆ ` and landed on the `l`. The
  wall is a stop of its own now, exactly as it already was in a table you have not
  entered: `w` gives `people`, then the wall, then `love`, like the comma in
  `people,love`. Deleting the wall is still refused, as before. `h`, `l` and the arrows
  still cross it in one press — three file characters behind one `┆`, and a caret
  parked inside them looks stuck.

- **Selecting the last word of a table cell no longer leaves a grey mark beside the
  pipe.** The padding that squares a table up hung on the end of the cell's *content*,
  so the cell's own trailing space was drawn seventeen columns further right, past all
  of it — and a selection covering both was drawn as two pieces with a hole between
  them. The padding now hangs against the pipe, which looks identical (it is all
  spaces) and keeps the file's own characters next to each other.
- **A 竪排 table no longer grounds the cell the caret is in.** Tables there are
  read-only by design — `t t` turns the page flat to edit one — and the 竪排 table
  draws its own rules around every cell, so the caret is enough; the ground was only
  competing with the selection.

- **A selection inside a table cell is visible again.** The caret's cell and the caret's
  row each painted a ground, and the selection's own ground is one rung away from
  them — measured on the rendered frame, a selection read at 1.98:1 on a plain row and
  **1.37:1** on the row you were working in, which is the one place it matters. The
  grid dropped the cell's ground in September for this reason and kept the row's; the
  `|` table in a chapter added the two 金 walls for it and kept the cell's. Both
  grounds are gone now: the cell is its two walls, the row is its line number lit gold
  the way its column number already was, and the only thing on a table using a ground
  is the selection — back to 1.98:1 everywhere. This is the spreadsheet rule, where
  the fill belongs to the selection and the active cell is said at the two headers.

- **Under the vim keymap, the right arrow in insert mode reaches the end of the line.**
  It was clamped to the *last character* — vim's Normal-mode rule, where the caret may
  not sit on the newline — so in insert mode you could not move the caret past the last
  character of a line at all, let alone of the document, and had to go back to Normal
  and press `a`/`A`. Measured against `nvim --clean`: on `abc`, three presses now land
  after the `c`, and a fourth stays there, because `]` is not in the factory
  `whichwrap`. Normal mode is unchanged.
- **A system input method composing on a vertical page no longer covers the wrong
  character.** The rule that marks the insertion point sits on the boundary above the
  character you are typing in front of, and it used to *be* the terminal's own cursor,
  put one slot up so that the line it draws at the bottom of its cell landed on that
  boundary. That left the cursor on the character above, and macOS draws its inline
  preedit wherever the cursor is. The rule is now painted into the page and the cursor
  stays, hidden, on the character the text will appear at.
- **A 字根 is drawn two cells wide.** Characters in a Private Use Area — which is where
  the 字根 Yuniversus carries live — were given one cell, because Annex #11 calls the
  whole area Ambiguous and the editor had no reason to think otherwise. Every glyph in
  that font is full width, so the ink painted over whatever stood in the next cell: in a
  vertical 縱 the 字根 was hung against the right half of its slot and spilled into the
  column beside it. They now take the two cells a 漢字 in their place would, and the
  block cursor covers both of them across the page as well. The status line's character
  readout lines up on one too — it was placed as if the 字根 were two cells and drawn as
  if it were one, so the glyph's ink ate the space after it and the row finished a column
  short of its own edge.
- **The block cursor is drawn by the editor, not by the terminal.** Across the page as
  well as down it, the block is painted into the page the way the vertical layout has
  always painted it: it is as wide as the character it stands on, its colour comes off
  the theme rather than out of the terminal's settings, and it is in the picture when
  the page is photographed. Insert's bar and the underscore that marks 延伸 are still
  the terminal's own.
- **`Tab` on a candidate no longer forces the sidebar open.** Asking about the
  highlighted candidate floats the answer beside the caret, the way `空格 n` does; if
  the sidebar is already showing info the answer goes in there instead. It used to do
  what `空格 N` does — open a sidebar — which moved the page out from under you in the
  middle of a word.
- **The opening screen no longer comes back when you empty the buffer.** It is shown on
  a scratch buffer nobody has touched; once you have typed anything, deleting it all —
  or undoing back to nothing — leaves the page blank, the way vim does it. Keys that
  only move around still leave the screen up.
- **The newline at the end of a file is no longer numbered as a line of its own.** It is
  the terminator of the line above it, so the row it draws now carries `~` where a number
  would be, the way helix marks it. Whether the cursor can stand there follows the keymap:
  under helix it can, under vim it cannot — and under vim `j` on the last line of the file
  now does nothing at all instead of sliding the cursor to the end of the line.
- **`:w` on a file that ends without a newline no longer reloads itself.** The save added
  the newline and then read its own byte back as somebody else's edit, so the status line
  said 「存了」 and then 「文件被外部修改，已同步加載」, and the line came back.

## 0.8.0 · 2026-10-13

Twenty-two commits since 0.7.0. The vertical keys, the vim preset, a four-gigabyte
file, and the settings panel.

### Changed

- **`h j k l` on a vertical page now go where they point.** `j` and `k` run down and up
  inside a column, `h` steps leftward to the next column. The reading that follows the
  text instead — `h` and `l` a character back and on, `j` and `k` a line down and up —
  is `:vertical-keys logical` (or `[editor] vertical_keys = "logical"`). The setting
  moves those four letters and nothing else: `gh` `gj` `gk` `gl` mean the same thing
  either way, because a paragraph and its two ends do not point anywhere.

- **The vim preset gets vim's own four letters under the writing-direction keys.** `j`
  walks the paragraph and `gj` the column, which is the other way round from helix, and
  `h` and `l` stop at the two ends of a paragraph unless their letter is in
  `[editor] which_wrap`. `gh` and `gl` are not bound there at all — vim spells the line
  ends `0` `^` `$` and keeps `gh` for Select mode — and `s` is one change like `cw`, so
  one `u` takes it back.

- **A saved file ends the way its own lines do.** A file whose lines end `\r\n` gets a
  `\r\n`, one whose lines end `\n` gets a `\n`, and an empty file stays empty — what
  vim and helix both do. `[editor] insert_final_newline = false` gives you the
  byte-for-byte round trip back, for a data file meant to end without one.

- **Replacing everything in the search panel always asks in the window in the middle**,
  whether it is one file or a book; and replacing a whole file leaves the highlight on
  the next file's first hit rather than at the top of the list.

- **`q` no longer closes the settings panel.** `:q` does. It sits next to `jk`, and
  nothing in that panel is typed, so a stray `q` only ever threw away unsaved changes.

### Fixed

- **A very large file opens in about a tenth of the memory.** The reported case — a
  3.91 GB JSON — went from about 40 GB and 19 seconds to 4.3 GB and 6.8 seconds. Four
  things: a code file past 16 MB gets no syntax tree (parsing one held the whole text
  three more times over), opening a file no longer copies the whole book into a request
  that may never be read, the file streams into the rope instead of being read whole
  first, and guessing what a file is written in reads its first few lines rather than a
  copy of all of it.

- **An empty line answers `dd` and `dw`**, which did nothing before; **`p` on an empty
  line** pastes after that line rather than after the one below it; and **`yy` on a last
  line with no line ending** is still a whole line, so `p` starts a new one.

- **Replacing one hit in the search panel follows the highlight**: the page moves to
  where the highlight went, and the order of the files in the list stays put.

### The settings panel

Rebuilt around the item you are standing on.

- **The value column runs to the right edge.** The "which layer" column that used to cut
  it off at eighteen cells has moved: under the list there is now a block holding what
  the item does and its three layers — factory, global, project — with the one in force
  in gold and `unset` for a layer that says nothing. Both halves of one question
  ("what is this, and what is it set to now") in one place.

- **The two columns are sized from what the group actually holds**, so a long name like
  「NORMAL模式下屏蔽系統版宇夢輸入法」 is shown whole where there is room, and ends in an
  ellipsis where there is not — it used to be cut with nothing to say so.

- **The title says which file an edit lands in** — `設置 [全局]`, `設置 [本項目]` — with
  that file's name beside it, and a `+` when it is not there yet and saving will make it.


## 0.7.0 · 2026-10-12

0.6.0 到這裏七十三個提交。挑七件。

### 新的 · New

- **Windows。** 四個平台的包現在一起出：`yumete-<版>-windows-x86_64.zip`，一個 exe 就是
  整個包（靜態 CRT，不必裝 VC++ 運行時）。1968 條測試在那一端跑過。真機上打得了字、查得了
  拆分、竪排讀得了稿子。**那一端報不出「單獨按下的一個 Shift」**（crossterm 的 Windows 輸
  入路把修飾鍵整類丟掉了），所以 中/ABC 用替身鍵 `C-^`，也可以 `[editor] language_key`
  改綁一個順手的（`F9`、`A-l` 都行）。

- **`空格 n` 不載方案也答得出。** 宇浩全息拆分表嵌進了二進制：没載方案的時候它答拆分、
  讀音、字集與碼位（一個字簇有幾個碼位就寫幾個）；載了方案再在上面加方案自己的拆分、編碼、
  分節編碼。發布的包從此也帶星陳的碼表——從前那張表誰都没去取，於是發出去的包裏根本没有。

- **竪排的 `hjkl` 跟着行文走。** `h`/`l` 是上一個字／下一個字，`j`/`k` 是上一行／下一行，
  不再是螢幕上的左下上右。想要視覺那一套的按 `:vertical-keys visual`（方向鍵永遠是視覺的，
  不跟這個開關）。`:layout vertical` 拆成了 `:vertical` 與 `:horizontal` 兩條命令，
  `:layout` 整個去掉了。

- **`A-j` 把搜索放寬到繁簡與拼音。** `/書` 找得到「书」，`/shuzhai` 找得到「書齋」；提示符
  自己說是哪一種（`搜索:` ／ `通配搜索:`）。出廠是關的。`:s` 那一頭分得開：`y` 讀音、
  `j` 繁簡。三家（`/`、`:s`、搜索面板）現在共用同一支匹配器。

- **任何一個手按得出來的鍵都綁得了。** `[keys.normal]` 收 `C-` 組合，也收 `<tab>`、
  `<S-tab>`、方向鍵這些寫得出名字的。一下 Shift 現在在**任何模式**裏都翻 中/ABC，不再只在
  插入態——手冊一直是這麼寫的，是代碼没跟上。

### 修了 · Fixed

- **竪排的視口。** 一頁有多大從前按「剩下多少文字」算，於是光標會自己往左漂三四格；`zb`
  落在正中而不是到邊；走出邊緣那一下一次挪四縱。根子是一道「不許超過半頁」的夾子，拿掉了。
  緃中横裏的光標現在只標它站的那一個字母，不再整組反白。

- **文本對象照 vim 自己那兩支函數重寫。** 神諭上 554 格差異做到 188，而剩下的**一格不紅**
  ——全是兩種有意的中文分歧（全形括號 nvim 不認，分詞 nvim 没有）。括號對象往前找不限行、
  引號在自己那一行上從行首數起、`ib`／`iB` 是括號的別名、`aw` 那一串空白跨得過一個換行，
  數目在包着與不包着兩種情形下各有各的意思。

- **浮動的窗讓開整個詞**，不再只讓開光標那一格——一個漢字兩格，而百科詞條好幾個字，從前被
  蓋掉大半。另外：換方案在没裝宇浩的機器上退得到出廠表了（從前只有開機那條路退得到）；
  `[[維基鏈接]]` 一律用 `/`（Windows 上寫出來的 `\` 在另一臺機器上解不開）。


## 0.6.0 · 2026-10-10

0.5.0 到這裏四十三個提交。挑五件。

### 新的 · New

- **兩套鍵位各自對齊各自的參照，而且是量出來的。** 神諭這一輪從動作擴到了 `:s` 命令族和
  文本對象：`dis`/`das`（句對象）從 310 格裏 254 格不一樣做到**零差異**——一句話的邊界從
  「這一行」改成「這一段」，兩句之間那一段空白成了自己的對象。vim 鍵位下 `j`/`k` 改走文件
  的行（`gj`/`gk` 走屏幕行，和 helix 正好反過來），竪排下 `j` 走得出一段，helix 的 `a`
  打完 `Esc` 剛寫的那一段就是選區。

  新配置 **`[editor] which_wrap`**，和 vim 的 `whichwrap` 同名同字母：寫進哪個字母，哪個
  鍵就走得出一行的兩頭。順帶補上普通模式的退格（vim 裏它一直是個移動）。

- **`gx` 跳單詞、`gz` 跳漢字，兩套鍵位一個拼法。** 從前是 `go`/`gu`，而**那兩個字母 vim
  自己都佔着**——`go` 是「cursor to byte N」、`gu` 是小寫算子。`gu` 那一邊讓了，於是跳漢字
  在 vim 下没有 `g` 門，只好另開一個 `空格 u`；`go` 那一邊連讓都没讓。

  按兩家自己的源頭數（vim 的 `runtime/doc/index.txt`、helix 的 `keymap/default.rs`），
  `g` 組兩邊都空着的小寫**只有 `x` 和 `z`**。所以搬過去，`空格 u` 那一格還回菜單；
  「跟着鏈接走」讓出 `gx`，去 `gL`。

- **`空格 空格` 開關輸入引擎**，寫漢字的人一天按得最多的那個開關從前只有 `:y`。命令行上
  `C-n`/`C-p` 也能上下翻了，空手打開 `ye` 看見的那一屏多了兩行（`:lang` 改顯示語言、
  `:keymap` 改鍵位）。候選欄那幾項設定搬進了「輸入法」那一組——不打中文的人不該在「界面」
  裏撞見它們。

### 修了 · Fixed

- **會丟字的那一族。** 救命稿按進程分家之後留下的四個洞：pid 重用時蓋掉上一回崩潰留下的
  草稿、收下草稿會刪掉另一個**還在跑**的 yumete 的唯一保險、那一問無論新舊一律說「比文件
  新」（現在說兩個時間）、`--readonly` 下唯一按得動的是「丟棄」。另外 `:convert-table p`
  會當場把表格改寫成 `甲p乙`（一個字母是打了一半的名字，不是分隔符）。

  **用相對路徑開檔，語言服務器整個靜靜地死**：告訴它的是一個不存在的檔，於是診斷存在一個
  鍵上、編輯器問的是另一個鍵。同一個毛病讓 `空格 f` 的「最近去過的排前面」一次都没生效過。

- **打錯了會出聲，寫在屏幕上的不再撒謊。** 配置檔裏超出範圍的數、十七個打錯了只會靜靜退回
  出廠值的鍵、以及「一行寫錯整份配置都不算」這件從前没人說過的事，現在都說。窄到畫不下的
  時候四扇面板不再拿着鍵卻一個字不畫；提示行整對整對地丟、末尾畫 `…`，不再留一個寫在屏幕
  上而没有意思的鍵；側欄的 `q` 改成「回編輯區」（關那一格是 `C-w q`），提示行跟着改了。

  ⚠ **一個會讓終端壞掉的**：`:settings` 裏改一項再 `:w`，探針把正在用的 raw mode 關掉，
  於是每一鍵被終端回顯成 `^[[104u`。看着像輸入法壞了，其實是終端狀態。

### 不一樣了 · Breaking

- `go`/`gu` → **`gx`/`gz`**；「跟着鏈接走」`gx` → **`gL`**；**`空格 u` 没有了**。
- `:yume abc` 拿掉了，`:yume` 只剩 `on`/`off`（英文模式是另一根軸）。
- `:keymap actions` 改名 **`:keymap-actions`**。
- 側欄裏 `q` 不再關面板，關是 `C-w q`。
- vim 鍵位下 `j`/`k` 走文件的行，`gj`/`gk` 走屏幕行。

## 0.5.0 · 2026-10-09

0.4.0 到這裏兩百五十二個提交。挑十件。

### 新的 · New

- **鍵位對着 vim 和 helix 校了一遍。** vim 那邊補上了 `ys`/`ds`/`cs`（surround 那三個）、
  `gv`、插入模式的 `C-o`、`g;`/`g,` 走改動表、`U` 撤一整行、`gJ` 接行不塞空格、
  `i`/`a`/`o` 前面的數字重複整段輸入、可視模式認選區、`q` 錄巨集、`R` 改寫；`H`/`M`/`L`
  成了真正的動作，所以算子吃得下（`dL`）；光標不再停在換行上；按住 `x` 走到行尾就停，
  不再一路走穿整本稿子。helix 那邊 `J`/`K`、`A-J`、`A-u`、`A-x`、`z` 那一層補齊，
  `空格 s` 是大綱，類是 `t` 不是 `c`。

  對完的結果是量出來的：vim 的神諭 2256 格裏差 9 格，helix 的 240 格裏差 3 格。

- **`go`/`gu`：打你要去的那個地方寫的字，跳過去。** `gw` 是屏幕給位置**發號碼**；
  這兩個反過來。一條規矩管兩種文字：西文打字面那兩個字母，中文打**讀音**的頭幾個。

  ```
  go do     dock 和 dog 當場發標籤；讀 do… 的漢字列進面板
  1         挑「冬」——它在這一屏的每一處換成兩個字母
  ab        去那一處
  ```

  `go` 定長兩個字母、中英一起問；`gu` 不定長、只問中文。字母和數字是兩個不相交的集合，
  所以一個鍵同時答兩種文字不含糊。**只剩一處也不自動跳**——這個鍵同時是「這一屏上
  哪裏有 X」。

- **大文件和長行不再卡。** 從前一行長到一定程度，每敲一鍵都要把整行拷幾遍、把整行重新
  分一次字。現在量出來：四百萬字符一行上，敲一鍵從 **75 毫秒變成半毫秒**，`w` 從
  **56 毫秒變成 1 毫秒**；壓縮過的 js 一幀從 **2.54 秒變成 0.05 秒**；二十萬字符一行的
  代碼一幀從 **165 毫秒變成不要錢**；項目裏放着一個 G 的文件，從前開頁要停一分半，
  現在每個文件只讀一個額度。長行的門檻在五萬字符（`:view-long-line`），過了那條線
  只是不上色，字照樣在。

- **搜索挪到了按鍵那條線程旁邊。** 邊走邊搜邊印，第一條命中不等整棵樹走完；面板上有
  進度和正在走的那個文件；一棵大樹每個核一起走。四兆那道閘**拿掉了**——從前比它大的
  文件整個跳過，一個不完整的答案。一串讀不成拼音的字母會把讀音那一路整條關掉，
  所以代碼樹上搜英文不再繞遠路。命令行上 `ye --grep`/`ye --files` 也不再被長尾淹掉。

- **挑選器只剩一層。** 開起來鍵就在搜索框裏，`Esc` 關掉，`A-h` 輪換走查跳過什麼。
  走查在旁邊的線程上跑，所以面板當場就開、單子**没有上限**（走查還没走完就在數字後面
  寫一個 `+`）；翻頁是按頁翻，不再拖着選中那一行貼在底邊；選中那一行
  用正常的高亮色。

- **多光標真的是多光標。** 十個光標上剪一刀再貼回去，回來的是十段，不是同一段十份——
  有名字的寄存器也一樣。每一個選區在**它自己的模式**裏跑那一刀，所以十個光標上按 `a`
  落在各自後面，而不是前九個的前面。

- **跨文件替換會問你。** `R` 動到一個以上的文件，先彈一扇中央窗問；撤銷再問一次；
  替換之後又被改過的文件**不動它**，並且點名告訴你是哪幾個。

- **`::` 一條線上搜命令，也搜快捷鍵。** 每個快捷鍵都配上了人會拿去搜它的詞，`Tab`
  走單子、`Enter` 做它。命令面板把說明擺在橫線上面、數量擺在框上，認得出哪個參數寫錯了；
  命令還可以**先看再跑**，`:theme` 是第一個。

- **語言服務和上色。** 打開括號就問簽名，浮窗把正在填的那個參數點亮，巨集没有簽名就拿
  文檔第一段頂上；補全單子站在光標底下（而不是別處），按已經打了的字排序。另外
  C、Java、R、Ada、Pascal 五種語言上色了，一共十五種，各帶自己的定義、文字對象、
  縮排和註釋記號。

- **配置不再默默吃掉錯字。** 二十六項從前拼錯就靜靜用缺省值，現在點名說它本來要什麼；
  不認得的表頭像不認得的鍵一樣註釋掉——從前一個打錯的表頭會讓那個文件裏**所有**設置
  一起作廢。設置面板能滾了、存了當場生效、`Esc` 退一層而不是關掉整扇、只在你改過的
  那幾行做標記。

### 破壞性改動 · Breaking

- **`:/` 和 `:?` 拿掉了。** 它們長得像 vim 的行地址，做的卻是普通搜索。用 `/` 和 `?`。
- **`:info` 換了意思**，現在答「這是個什麼文件」；從前那個叫 `:instant-info`。
- **`:table` 和 `:ruby` 只管開關**，三檔渲染交給 `:table-render` 和 `:ruby-render`
  （`空格 t o|b|f` 就是那個命令帶着參數）。
- **`view-wrap` 拆成兩個**：`view-wrap` 只管橫排，`view-wrap-vertical` 只管竪排，
  都缺省 0。從前一個數字管兩種排法，而兩種排法的上限不一樣。
- **`!` 只剩一個意思**：「順手把前提辦了」。從前它還會吃掉別的命令的參數。
- **`:g` 不再是 `goto` 的別名**，`:grep` 開高級搜索面板。
- 四個單詞參數名改成獨立命令：`reload-config`、`ruby-auto-rare`、
  `markdown-footnote-inline`、`convert-opencc-install`。

### 修好的 · Fixed

兩百多個提交裏大半是這一類，只說成族的幾件：CRLF 文件上 `J`/`gJ` 不再留下那個 `LF`；
`b` 走得出緊跟標點的那個詞；`mi`/`ma` 等的是物件的名字，不再被輸入法吃掉；`md` 也去得掉
markdown 的標記；`gw` 跳到看得見的地方不再把版面挪動；退出插入模式光標退回它站着那個字；
中文改完按 `.` 把中文放回去，而不是刪掉目標留個洞；保存不再把目標没了的符號鏈接換成普通
文件還說成功；一個字符是一個字簇，所以帶變體選擇符的漢字算一個。

手冊換成了英文正本（繁簡兩版擱到穩定之後再跟），順手瘦了一輪：警告從一百五十五條降到
十八條——這樣一條警告纔算句話。

## 0.4.0 · 2026-10-03

### 新的 · New

- **拼音搜索快了五倍。** 整條都是字母的查詢（`zhuyuhao`）從前對**每一行**都要先攤成
  一個字的數組、再從每一個位置試一遍讀音，而代碼樹上那些行一個漢字都没有、本來就
  不可能中。現在整行都是 ASCII 就直接跳過——讀音表裏一個 ASCII 字符都没有，所以這
  一跳證得出不丟命中。量出來的（本倉帶 `target/`，`-uu`，熱緩存）：12.74 秒 →
  **2.59 秒**，而同一棵樹上的漢字查詢是 2.40 秒——拼音那一趟現在只佔 8%。

  同一棵樹上 `rg` 是 1.68 秒（多線程）/1.84 秒（`-j1`）。

- **`ye --grep` 邊搜邊印，而且不再封頂。** 從前是「整棵樹走完、每個檔整個讀進內存、
  全部搜完，纔開始印」，於是兩件事：等得久，而且超過四兆的檔整個跳過、走到兩萬個檔
  就停，末了在 stderr 上說一句「這不是全部」——一個不完整的答案。

  現在走查一邊走一邊搜，第一條命中在第一個檔讀完就印得出來；檔是**按行流着讀**的
  （搜索本來就是逐行做的，式子配不過換行），多大的檔都不佔內存。編輯器裏那兩道閘
  護的是畫面那條線程，**命令行上一道都没有**。量出來的（本倉，六千多個檔）：
  `ye --grep de | head -1` 從 0.414 秒掉到 **0.011 秒**——拿到第一行就收攤，剩下的
  樹不走了。整趟跑完的時間没有變化。

- **「不搜」那一格拆成了四態：`[隱藏+忽略]`/`[隱藏]`/`[忽略]`/`[無]`。** 從前它是一個勾，
  一撥就把「點開頭的文件」和「`.gitignore` 裏寫着的」兩件事一起放開——可這是兩件事。
  一個工作區的 `.gitignore` 裏寫着 `/子倉/`（兄弟倉各是各的倉，父倉有意不跟蹤），在根上
  搜就整個子倉一處都搜不到，而要撥的那個開關名叫「隱藏」。

  按 `7` 轉一格，先放開的是**忽略**那一半：一個搜不全的結果多半是某個目錄被 `.gitignore`
  擋住了，不是點文件。`target/` 和 `node_modules/` 跟忽略那一半走。

  **破壞性改動**：命令行跟着拆成 `ripgrep` 的樣子，`--hidden` 只管點文件、`--no-ignore`
  只管被忽略的。從前它們是同一個開關的兩個名字；要回到那個意思，兩個都寫。

  短名也照 rg 原樣：`-u` 是一把梯子（`ye -Gu zhongguo` 連被忽略的一起搜，`-uu` 再加上
  點文件），`-.` 是單給點文件的那一個。rg 的第三級是「連二進制一起搜」，我們没有那一檔
  ——二進制檔這裏是根本不讀的，打 `-uuu` 會說只有兩級。

- **不開編輯器也搜得了：`ye --grep` 和 `ye --files`。** 高級搜索那一扇面板，在命令行上
  也問得到——而且它認拼音，`ripgrep` 和 `fd` 都不認。

  ```
  $ ye --grep zhongguo
  卷一/初雪.md
  3:5:那年「中國」還叫作別的名字

  卷二/驚蟄.md
  1:1:中国很大。

  $ ye --files di120
  卷01/第120章.md
  ```

  同一個檔的命中擺在它的名字底下，同 `ripgrep`；**接進管道就自己換成一行一條的
  `檔:行:列:文字`**，每一行自己說得出自己是哪個檔的，`awk`、`xargs` 那一頭照舊
  （要固定成哪一種就寫 `--heading` 或 `--no-heading`）。
  找到了退出碼 0，一處都没有 1，問題本身說不通 2——所以
  `if ye --grep 霜; then …` 在腳本裏是一句話。缺省搜當前目錄（和別的命令行工具一樣），
  `--project` 往上搜到書根。開關的名字照 `ripgrep`：`--ignore-case`、`--word`、
  `--regex`、`--hidden`、`--glob=`、`--color=`…… 外加 `--chinese=off|glyphs|pinyin|both`。

  **加 `--open` 就不印了，直接開編輯器**：`--grep` 開起來面板已經跑完、鍵落在第一處
  命中上；`--files` 開起來挑選器已經打好。

- **字母和漢字可以混在一條查詢裏。** 從前要麼整條是拼音、要麼整條是字面：`zhongguo`
  搜得到「中國」，而 `zhongguo很大`、`zhong国`、`中guo`、`di120`、`juan03` 一個都搜不着
  ——可真實的查詢幾乎都是混的，找第一百二十章打的就是 `di120`。**高級搜索面板和挑選器
  一起變好**，它們問的是同一支。

  純字母的查詢仍然只整條當拼音問（稿子裏真的那幾個字母歸字面那一路管）；混着寫的時候，
  不是讀音的那一段照字面配。簡拼（`zg`）仍然不支持，那是另一件事。

- **`;` 的快捷符號表放不下的時候會說一聲。** 窗口矮到畫不全，最後一行是 `…`，而不是
  一聲不響地少掉幾行。

- **搜索的「位置」重做了，現在是四檔**：本文件、緩衝區、工作路徑、項目路徑，按 `6` 輪替。
  **「本文件夾」那一檔没有了**——它跟着光標走，而別的每一條路徑都從工作路徑算起，一個編輯
  器裏不該有兩種算法。**「緩衝區」是新的**：搜每一個打開着的檔，連還没存過盤、没有名字的
  草稿也算。

- **搜哪些文件：包含、排除、不搜。** 面板底下多了三格。「包含」裏寫 `*.md` 或者
  `docs/*.py`，「排除」裏寫 `**/舊稿/*`，多條用逗號隔開；寫法同 `.gitignore`——不帶斜杠的
  只看檔名，帶斜杠的釘在範圍的根上。「不搜」那一格列着**不搜哪些**，出廠是「隱藏＋忽略」，
  按一下就全都搜。這三格只在走磁碟的範圍下出現。

- **面板從十五行壓到七行。** 「簡繁異體」和「拼音」合成一行「中文匹配」（`[繁簡+拼音]`
  四態）；「正則」和「模糊」合成一行「匹配模式」（字面/正則/模糊三選一——**「字面」這一
  檔從前没有名字**，只能從兩個空方框去推）；「替換」和「跟原文的大小寫」合成一行三態。方
  框從名字前面挪到了名字後面。

- **挑選器長出一個搜索框。** 畫在列表上面，寫着「搜:」，和列表之間一道橫線。`k` 走得上
  去，走上去按 `i` 打字（在哪一行按 `i` 都行）。搜索面板那一整套編輯鍵搬了過來：
  `i I a A d D c C`。鍵位提示挪到了命令行那一行，面板裏那一行只剩「第幾條/共幾條」。
  `/` 去掉了——一件事一個鍵。

### 修的 · Fixed

- **四種會丟字的情形，全部在盤上重現過，全部修了。**

  1. **兩份没有名字的草稿會共用一個檔**，先打的那幾百字被蓋掉。草稿名從前按緩衝「排在
     第幾個」取，而名字是黏住的、下標不是。
  2. **`:recover` 之後按 `u` 再 `:q`，崩掉那一輪的字一聲不響地没了。** 恢復那一下把草稿
     檔刪了，而撤回一步正好退回「存檔的那個深度」，於是緩衝報「乾淨」、`:q` 不問——那一
     刻救回來的字只在重做棧裏。
  3. **別人崩掉留下的草稿，你這邊按一次 `:w` 它就永遠不再被提起。** 「比盤上那一份新纔
     算數」對的是自己這一輪的草稿，不是別的進程没救過的活兒。
  4. **`--readonly` 下 `:w! 別的檔` 照樣寫**，蓋掉一個毫不相干的檔。

- **`:format` 的 filter 把整份稿子貼在光標那一個字上。** 餵進去的是整個緩衝，而回來那一段
  從前當成「換掉選區」——Normal 模式下選區是一個字，於是文稿重了一遍還少一個字。

- **轉換表格的幾件：**
  - **`ye --table 表.csv` 之後 `␣t x t` 只轉了光標那一塊**，檔子落得一半 TSV 一半 CSV。
    整檔網格現在整檔轉。
  - **帶引號的 CSV 格子轉完把引號帶進了值裏**，所以 csv → pipe → csv 是單程。現在三條路
    一個規矩（`:export` 早就是這麼做的）：讀出值，再按目標的規矩寫回。
  - **格子裏有目標分隔符不再被拒絕，而是加引號**——那纔是一次讀得對的轉換。
  - **圍欄裏的 CSV 不再被當成表格改寫**（連 ``` 一起）。反方向本來就擋着，兩半從前不一致。

- **一章正文當中幾行逗號分隔的東西，排得了序了**（`␣tt` 進格子、`␣t1s` 排、`␣tq` 回正文）。
  從前答「文中的表格區塊只讀不改寫」——那說的不是規矩，是當時的做法。只動那幾行。

- **兩段貼在一起的強調不再一起消失。** `**粗***斜*` 從前畫成一條斜體裏裝着三顆裸星，
  `***both***` 畫成 `*both`。

- **竪排的光標蓋得住吊到旁邊的句讀了。**

- **窄窗口（不到 36 欄）按 `␣/` 不再開一扇看不見的面板**，退回 `/` 行內搜索並說一句。
  矮窗口下數字鍵也不再上屏一個從没畫出來的候選。

- **在結果名單裏走到另一個檔的命中上，標題不再變成「按 Enter 重新查找」**——預覽不是修改。

- **一行很長的檔快多了。** `:view-wrap off` 在一行四十兆的檔上從 14.9 秒降到 1.8 秒：
  不折行時整整兩千萬個字符被拷了一遍，而窗口右邊之外本來就不畫。

- **三千個檔的「全部替換」從 101 秒降到 11.7 秒**，而且中間會報進度、不再是一塊死屏。
  超過 10 個檔**且**超過 100 處的時候，先出一扇「安全核驗」。

- **簡繁異體在正則和模糊底下也管用了。** 從前兩個都會讓它失效：正則那一邊是因為整串改寫會
  把你寫的 `.`、`*`、`[` 一起吃掉（現在先解析式子，只改寫你原樣打出來的那些字）；模糊那一
  邊是我們没做（挑選器一直是兩個一起生效的）。而面板上那一行從前還畫成亮的。

- **二進制檔不再被讀進來。** 頭一千零二十四個字節裏有 NUL 就當它不是散文，連讀都不讀。從
  前開着「搜索隱藏和忽略」搜一個帶 `target/` 的倉，要從盤上讀 5.26 GB 的 `.o` 進內存再一個
  個丟掉，而且它們還佔着走查的名額——結果是**找到的比不開那個開關還少**。

- **`:search ~/某處` 和 `:search /絕對/路徑` 現在真的進得去。** 前者的 `~` 從前不展開，後
  者被當成「項目根底下的 usr/share/…」——絕對路徑從來就打不進來過。相對路徑現在從工作路
  徑算起，和 `:open`、`!` 跑的命令、命令行補全同一條規矩。

- **走查停得下來，而且停了會說。** 兩層地板（兩萬個文本檔、二十萬個條目）加一隻錶（到了地
  板還不到三秒就接着走，五秒無論如何停）。停下來的時候數目那一格寫成 `21+結果`——從前它一
  聲不吭，一張半截的清單看着像是全部。

- **`:search` 不再把開着的面板關掉**（那條命令說的是「去那裏找」，不是「開關一下面板」）。

- **包含/排除也篩你正在編輯的那一份。** 從前那一份是從內存掃的，篩子篩不到它：寫着「只搜
  `*.txt`」，打開着的 `.md` 照樣出結果。

- **`gw`：一眼跳到這一屏上任何地方。** 按下去，每一小句的頭一個字換成兩個字母；打那兩個字
  母就飛過去，`C-o` 回得來。永遠兩個字母，所以手指學會「`gw` 加兩下」就不用再看。helix 有這個鍵（vim 那邊是 easymotion/leap 那一族的插件），而
  這裏的落腳點是**中文的單位**：「那年冬天，雪下得早。」是兩處，不是六個詞——一屏六十個標
  籤，不是六百個。

  Warning: **標籤蓋住那個字，一行的寬度一格都不動。** 一個漢字兩格、標籤也兩格。插進去的話整屏
  重排，而你按 `gw` 之前已經用眼睛鎖定了要去的地方。

  Warning: 打錯任何一鍵都只是把標籤收掉，不會變成一條命令。竪排下一樣有——一個縱兩格，正好裝
  得下一個標籤。


### 新的 · New

- **搜索結果裏走一步，正文就跟着看一眼。** 在結果名單裏 `j`/`k` 走到哪一處，正文就滾到
  那一行、把那一處反白，而**鍵留在面板裏**——看一眼覺得該換就按 `r`，不該換就接着 `j`，
  全程不必進出工作區。`Enter` 從此只有一個意思：「我留在這兒」，把鍵交給正文。

  跨文件的時候走到哪一處就把哪一個文件開出來，**同一時間只留一份**：走到下一處，上一處
  那一份就還回去（改過的那一份不還）。`Enter` 把當前這一份釘住。

- **`u` 在搜索面板裏撤回剛纔那一次替換。** 從前這個鍵在面板裏什麼都不做，要撤回得先出去
  再回來。

- **命令行那一行現在寫着替換的鍵位**：`r 換這處`/`R 全部換`/`u 撤回`，而 `r` 那一句跟着
  你站的那一行走——站在文件名上它寫的是「換整個檔」。從前那一行畫的是命中的前後文，而預覽
  已經在正文裏了。

- **一句說完就走的話。** 邊欄寬了一檔這種回聲三秒之後自己從命令行上下去，不再擋着鍵位提示。

### 新的 · New（搜索面板收尾）

- **`Enter` 跳過去之後，命令行寫着 `n N 下一處/上一處` 和 `C-w/空格 w 回名單`。** 從前
  那一行從那一刻起整個空白：名單還在屏幕上，而没有一個字說怎麼走它、怎麼回去。

- **跨檔的時候檔名那一行從左邊截。** 從前是從右邊截的，於是一個項目裏五個不同的檔全都畫
  成 `▾ crates/yumete-core`，連後面的處數也被切掉——五行一模一樣。路徑的身份在尾巴上。

### 修了 · Fixed

- **一個 emoji 站在行首，後面的東西不再往左錯一格。** `Warning: ` 是兩個字符拼起來的（一個警告
  號加一個「請畫成 emoji」的記號），而編輯器從前是一個字符一個字符地數格子，數出來一格、
  終端畫出來兩格。看得見的幾處：注音和列號畫在旁邊那個字頭上、鼠標點在旁邊那個字上、橫向
  捲動從半個字中間切開、搜索結果那一行把它切成兩半（留下一個畫不出來的半截）。

- **打字的地方光標是豎線了。** `/`、`:`、`::`、注音那一行、挑選器的查詢、搜索面板的三個
  框——這六處在打字，而光標畫的是方塊，和正文裏 Insert 的豎線不一致。現在整台編輯器一條
  規矩：**豎線＝下一個鍵是字，方塊＝下一個鍵是命令**。框裏按鍵不打字的時候照舊是方塊。

- **`空格 /` 開出搜索面板那一下，正文上不再多一根光標。** 框裏的內容整條選中的時候，硬件
  光標會掉到稿子的第一行上閃——而打的字進的是搜索框。Warning: macOS 的系統輸入法跟着的正是那一
  格，候選框會畫到稿子上。


- **`--shot` 拍得到「項目」和「本文件夾」的搜索了。** 那一趟掃描是畫完一幀之後纔跑的（好
  讓走一本書的那幾秒裏屏幕上寫着「正在找…」），而 `--shot` 只畫一幀，於是照片上永遠是
  「正在找…」。

### 新的 · New（搜索面板第三批）

- **結果那一行圍着命中截，命中本身反白。** 從前是從行首截的：一行上兩處命中就出現兩條
  一模一樣的行，而你站着的那一處常常在截斷線外面看不見。

- **表頭右上角寫着 `4/11`**：走到第幾處、一共幾處。

- **同一屏上別的命中用更淡的一層底色標着**。兩層各說一件事：站着的那一處說「按 `r` 它會
  變成這樣」，別的那幾處說「這裏也有一處」。

- **名單底下長出一塊「換後」**：這一處換完長什麽樣。上下文只印一遍，變的那一段印兩次——
  換下來的是朱加刪除線，換上去的是綠。最多佔面板的三分之一，而且名單至少留三行。只在勾
  了「替換」、站在一處命中上、而且「換」那一格不空的時候纔出現。

  Warning: 換上去的那一段是**算出來的**：正則那一路的 `$1` 會展開，所以預覽寫的和 `r` 換出來
  的是同一個東西。

- **走磁盤的時候表頭寫「正在找…」。** 從前搜一本書的那幾秒裏屏幕完全靜止，分不出它在幹活
  還是卡住了。

### 破壞性改動 · Breaking

- **單字母的命令行參數撤掉了**，只留 `-h` 和 `-V`：`-t -v -H -R -c -n -p -s` 一律寫全名
  （`--table`、`--vertical`…）。按舊的會說它現在叫什麼。單字母是命令行上最稀缺的東西，
  留着等搜索那一族定下來再分。

### 破壞性改動 · Breaking

- Warning: **候選的編號出廠改成全角數字 `１２３`**（從前是帶圈中文數字 `㊀㊁㊂`）。按下數字鍵
  「2」，畫面上對應的那一條現在寫着「２」——從 yume 桌面版過來的人不必先想一下 `㊁` 是第
  幾個。自己設過 `[panel] markers` 的不受影響。

  Warning: **不是半角。** 編號字符必須是兩格寬：半角的 `1` 在竪排下只佔一個 `縱` 的左半格，量
  出來編號在第 28 欄而它底下的候選在第 33 欄，差五格，框的右邊也跟着歪。


- Warning: **狀態行開頭那個模式詞重寫了。** `-- NORMAL --` 十四格變成 `NOR` 五格（金色、加粗），
  `-- INSERT --` 變 `INS`，`-- NORMAL (sel) --` 變 `SEL`。

  Warning: **多了兩個詞，因為從前有兩處寫的是同一個。** 鍵在邊欄的面板裏時寫 `PAN.NOR`，在面板
  的框裏打字時寫 `PAN.INS`。從前站在搜索結果名單上和站在正文裏都寫 `NORMAL`，而 `d` 在
  名單上清的是搜索詞、在正文裏刪的是這一行。

  Warning: **`:`、`/`、注音、`::` 和挑選器不再寫模式詞。** 下面那一行已經寫着 `:`、`搜索:`、
  `注`，再寫一遍是同一句話說兩次——而這一行上每一格都有人搶：窗口一窄，文件名、位置、
  字符讀數是逐樣讓開的。

- Warning: **一個根，開 yumete 的時候定死。** 從前「在哪裏找」屏幕上有四個互不相同的答案：文件
  樹看項目根，「本文件夾」看**當前緩衝**的資料夾，「工作區」看啓動時 shell 的目錄，而位置
  那一格裏的 `.` 也跟着當前緩衝走——換一個 buffer，`.` 就換了地方，而屏幕上看不出來。

  現在命令行第一個路徑說了算：`ye 稿/` 那個目錄就是根，`ye 稿/卷一.md` 就從那個檔往上找
  項目根，什麼都不給就是從 cwd 往上找。**根定了就不動**，從別處打開一個檔只是多一個緩衝。
  文件樹、「項目」這個範圍、相對路徑的基準，從此是同一個地方。

- Warning: **`ye 稿/` 現在開得了一個目錄。** 從前它報「不是一個檔案」。

- Warning: **「工作區」這一檔没有了**，連同 `:search-wd`、`:replace-wd`、`:word-discover-wd`
  三個命令。它和「項目」說不清區別，而多數時候是同一個地方。

- Warning: **位置那一格裏開頭的 `/` 是根，不是磁盤根**（同 VS Code 的「包含文件」框）。要搜根
  以外的地方寫 `~/…`。從前填一個 `/` 進去，編輯器會去遍歷整塊磁盤。

### 新的 · New（第二批）

- **位置那一格改成了四選一**：`0` 或者左右鍵輪一圈——本文件 → 本文件夾 → 項目 →
  指定資料夾… → 回本文件。走到最後那一檔，鍵就進了框裏，可以打路徑。從前這一格唯一的用法
  是打字，而打字是看不出來的。

- **第八個開關：跟原文的大小寫。** 只在勾了「替換」的時候出現。勾上之後搜 `server` 換
  `daemon`，`SERVER_DEBUG` 出來是 `DAEMON_DEBUG`、`Server notes` 是 `Daemon notes`。
  出廠關着，和 VS Code 的 `AB` 一致——它在那邊也是放在替換那一行，不和「大小寫」放一起。

### 改了 · Changed（搜索面板的名字和鍵位）

- **七個開關全改了名字**，判準是說這一項做什麼，不說它的實現：

  | 舊 | 新 |
  | --- | --- |
  | `[智能]`/`[敏感]`/`[不敏感]` 大小寫 | `[自動]`/`[要分]`/`[不分]` 分大小寫 |
  | 匹配簡繁異體 | 簡繁算一個 |
  | 匹配拼音 | 拼音也找得到 |
  | 完整匹配 | 整詞（西文） |
  | 模糊 | 隔字也算 |

  「完整匹配」是最誤導的一個：它聽上去是「一字不差地找」，於是有人勾上，然後中文一處
  都找不着——因為中文没有詞界，這一項對中文一律無效。名字裏那個「（西文）」現在說了。

- **開關的號碼挪到了最左邊。** 從前它在右邊自成一欄，而那一欄是量出來的：窗口窄一點
  整列就出界，屏幕上只剩七行 `[ ] 正則`，而鍵位行還寫着「1–7 開關」。

- **鍵位行按重要性排**：`r R u` 在最前，`/` 和 `d c a` 在最後。那一行是硬砍的，從前砍掉
  的總是 `u 撤回`——按錯之後唯一的退路。

- **勾上替換之後，面板的標題寫「搜索與替換」。**

- Warning: **站在文件名那一行按 `r`，現在也先問一句。** 從前只有 `R`（全部換）問，而 `r` 站在
  文件名上一聲不吭就換掉整個文件——兩個鍵差一個 Shift，兩行差一個 `j`。「全部換」那句
  問話也說清楚了動的是幾個文件。

- **`Tab` 在輸入框裏是「下一格」。** 從前它在框裏什麼都不做，於是「搜的詞 Tab 換的詞」
  連成了一個。

- **`Esc` 在結果名單上退回搜索框。** 從前它在那一格完全没反應。

### 修了 · Fixed

- Warning: **`u` 撤不乾淨跨文件的替換。** `R` 改了兩個文件，`u` 只撤回一個，然後說「已經到
  最早的改動了」——而接下來 `:write-all` 會把没撤回的那個寫進磁盤。現在 `u` 撤回一整批。

- **位置那一格填 `/`，編輯器會遍歷整塊磁盤**，没有進度、取消不了，只能強殺。現在走到
  兩萬個文件就停下。

- **站在一條命中上按 `i`，從前靜悄悄跳回搜索框接着打字**：`server` 變成 `serverXX`，
  結果名單變成「無結果」，屏幕上一個字都没說。現在它出一句話。

- **`d` 按了什麼都不發生**，而鍵位行寫着「d 刪」。光標停在文字後面那個空位上的時候，
  刪的現在是它前面那一個。

- **英文界面上印着一個漢字**：`C-w/空格 w`。

- **英文的 `1 hits`。**


- **拼音和 模糊 找到的那幾處，從前換不掉。** 找和換問的不是同一個問題：找會折讀音，換卻
  自己編一個正則。於是搜 `sifuqi` 找得到「伺服器」，按 `r` 卻報「那一處已經不在那裏了」，
  看着像文稿被人改過。現在兩邊走同一支。Warning: 換字串裏的 `$1` 仍然只有正則那一路認得。

- **邊欄裏的話賴着不走。** 按 `w` 調過邊欄寬度之後，「邊欄：4/10」一直佔着命令行，連在
  邊欄裏換行都散不掉，鍵位提示因此一直看不見。

- **邊欄裏按 `Esc` 挂不起系統輸入法。** 在別的程序裏用過宇夢再切回來，`Esc` 只有在正文裏
  按纔管用；光標在邊欄裏的時候按下去没有反應，系統輸入法的候選框還會畫在正文的光標上。

- **搜索面板上下那兩道橫線去掉了**，省出兩行。

### 改了 · Changed

- Warning: **破壞性改動：`:yume-panel bare` 拆成了兩個命令。** 從前一個 `bare` 說三件
  事——面板不畫、正在打的那一段寫進正文、寫的是首選——於是「面板照畫，而正文裏站着
  首選」這個組合按不出來。現在是兩格：

  | 命令 | 說的是 |
  | --- | --- |
  | `:yume-panel full\|off` | 候選框畫不畫 |
  | `:yume-preedit header\|code\|top` | 正在打的那一段寫在面板第一列，還是寫進正文；寫進正文的時候寫編碼還是寫首選 |

  舊的 `:yume-panel bare` ＝ 今天的 `:yume-panel off` 加 `:yume-preedit top`；
  配置文件同理，`[panel] display = "bare"` 寫成 `display = "off"` 加
  `preedit = "top"`。

  Warning: **`top` 這一檔從此編碼哪兒都不顯示**：讀的是句子不是碼。要一邊收起面板一邊看
  見自己打了什麼，選 `:yume-preedit code`——碼就站在它要上屏的地方。

  Warning: **`:yume-p` 不再是 `:yume-panel` 的簡寫**，它現在兩頭都認。最短的寫法是
  `:yume-pa` 和 `:yume-pr`。

## 0.3.0 · 2026-09-26

這一版三頭都長。**寫程序的那一半**：編輯器接上了語言服務器，紅綫、跳定義、說明、補全
四件一齊到位。**找東西**：搜索長成了一扇真正的面板，會折簡繁異體、認得拼音，改完正文
按一下 `Enter` 就重跑。**版面**：工作區和邊欄合成了一個名詞「區域」，四個區、四個動詞、
四檔寬度，而邊欄從此圍成一圈框。順帶有了一整頁的 `:settings`，竪排的年份與章節號不再
一位一行，而程序文件一律橫排。

Three directions. Writing programs: a language server behind the editor, with
diagnostics, go-to-definition, hover and completion. Finding things: the search
panel now folds 簡/繁 variants, reads pinyin, and re-runs on `Enter` after you
have edited the prose. The layout: work areas and sidebars are one idea now —
four regions, four verbs, four widths — and a sidebar is drawn as a frame. There
is also a full-page `:settings`, a four-digit year in one vertical slot, and
program files always laid out across.

### 新的 · New

- **語言服務器（#53/#54）。** 打開一個 `.rs`、`.go`、`.py`，yumete 在背後起一個語言
  服務器，四件事跟着來：

  | | 鍵 | 做什麽 |
  | --- | --- | --- |
  | ① 診斷 | 自己出來 | 行號左邊一格：朱鋪滿是錯，另外三檔淡底加 `!` `i` `·`。光標移到那一行，話就浮在旁邊；`:diagnostics-all` 排成一張 `gf` 跳得了的單子 |
  | ② 跳定義 | `gd` | 站在名字上按，去它寫着的那一行，跨檔也行，`C-o` 回來 |
  | ③ 這是什麽 | `空格 k` | 簽名、類型、文檔註釋浮在旁邊。**服務器送的是 Markdown，就照 Markdown 畫**——粗的是粗的，代碼是代碼的墨色 |
  | ④ 補全 | 打字自己出來，或 `C-n` | 單欄九行跟着選中項滾，`Tab` 就這一條，`Esc` 收起來 |

  **rust、go、python 三種是填好的**（python 按 PATH 挑：`ty`/`ruff`/`pylsp`/
  `jedi`，先裝哪個用哪個）。機器上没有那個程序就說一聲、檔照常打開。別的語言寫一行
  `[lsp.<語言>]`。
  Warning: **稿子不起服務器**：Markdown 與 Typst 在外面也有語言服務器，可這個編輯器本身
  就是寫稿子的工具。
  Warning: **補全和輸入法不打架**：編碼串還在輸入法手裏的時候，編輯器不知道你在打字——
  空格與 `2390` 一直是輸入法的；一個詞上屏了纔輪到問服務器。所以中文註釋裏也補得出來。

  A language server behind `.rs`, `.go` and `.py`: diagnostics in the gutter and
  floating beside the caret, `gd`, `空格 k` for hover (drawn *as Markdown*), and
  completion that comes up as you type. Three languages come filled in; the
  candidate list and the IME's own never contend, because a code in composition
  has not reached the buffer yet.

- **縱中橫是一個數了，出廠裝四個。** `[editor] tatechuyoko = 4`：一格裏最多擠幾個
  連着的半角字母或數字。`1997`、`2026`、`CPU`、`第12章` 各成一行，不再一位一格往下
  堆。**整串一起裝，裝不下就整串都不裝**——半格半格地填會把 `1997` 讀成兩個數。
  三位以上那一串比格子寬，多出來的幾格從**行間**借：只有真有長串的那一縱纔付這個錢。
  排版界的上限是 4（CSS `text-combine-upright: digits <integer [2,4]>`、InDesign 的
  組數字 2/3/4），yumete 讓到 8。
  Warning: **破壞性改動**：`tatechuyoko = true` 不再接受——「開着」說不出一格裝幾個。那一行
  會被拒收並當場報一句，同一個檔裏別的設定照常載入。

- **`` ` `` 那一組會換簡繁了。** 從前它只管大小寫（`` `l `` `` `u ``）；現在同一組裏
  `` `s `` 繁→簡、`` `t `` 簡→繁、`` `w `` 臺灣繁、`` `h `` 香港繁、`` `c `` 大陸繁、
  `` `g `` 古籍繁、`` `j `` 日文新字體——**只換選中的那一段**（没選就換光標底下那一個
  字）。整本書還是 `:convert`。要裝 opencc。

- **腳注畫成印刷的樣子。** `:render full` 之後 `[^1]` 畫成 `⁽¹⁾`，註文那一行的
  `[^1]:` 同樣。光標壓上去源碼就回來（和 `**` 一樣）。Warning: 只有純數字的號碼換得了——上標
  字母 Unicode 不齊，`[^note]` 原樣留着。

- **一份 `.csv` 打開就是表格。** 它没有第二種讀法，所以全窗表格直接開着，不用再按
  `空格 t t`（`.tsv`/`.tab` 同理）。`.md` 裏的表格不這樣——那只是正文的一部分。

- **搜「書齋」找得到「书斋」。** 搜索面板多一個開關「匹配簡繁異體」，**出廠開着**。一個字
  展開成它在通規簡體、通規繁體、古籍繁體、臺灣繁體、香港繁體、opencc 繁體裏的各種寫法。
  Warning: **含混的那個字放寬，精確的那個字保持精確**：`头发` 找得到「頭髮」和「頭發」，而
  `發` **不會**誤中「髮」——「发」是兩個字共用的簡體，「發」自己說得清。這也是搜索可以
  用一張字表、而 `:convert` 不可以的原因：後者要在 發/髮 之間挑一個，挑錯了是毀稿。

- **搜 `shuzhai` 也找得到「書齋」「书斋」。** 又一個開關「拼音」，**出廠開着**。
  Warning: **只認全拼**：每個字要吃掉一整個音節，`sz` 和 `shuzh` 不算——首字母那一路在一本書裏
  是幾百處，而你要的是那一處。多音字全收（`chang` 和 `zhang` 都找得到「長」）。
  Warning: **兩路命中合並，不是替掉**：只有查詢全是字母時它纔跑，字面那一路照跑，所以搜
  `hello` 先找到的還是稿子裏那個 `hello`。字表編在程序裏，**没裝宇浩的數據也能用**。

- **`:wiki <詞條名>` 查一個詞條。** 彈一扇挑詞條的面板，`Tab`/`Shift-Tab` 挑、`Enter`
  定住。**打錯了順序也找得到**——`朱浩宇` 挑得出「朱宇浩」。
  Warning: **從前打 `:wiki 朱宇浩` 是靜靜地重讀一遍詞庫**（不認識的詞一律當 `reload`）。

- **`:git-diff` 跟 git 裏那一份逐詞比。** 和 `:diff` 同一種畫法（逐詞，不是逐行），比的是
  **編輯器裏這一份，含没存的改動**。

- **`:clipboard` 開粘貼菜單**（就是 `空格 "` 那一扇）。

### 鍵位變了 · Keys that changed

- **`t`/`T` 還給 vi 的 till**（`tx` 走到 `x` 前面一格）。表格那一組整個搬到
  **`空格 t`** 底下：`空格 t t` 整個窗口都給表格、`空格 t b` 排齊並把鍵交給表格、
  `空格 t i` 詳情欄……一個槽位買一整組，是這個菜單能做的最划算的交易。
  Warning: **格子裏按 `t` 也是 till**：手冊那句「一個鍵不會因爲光標停在哪裏就換一個意思」
  是這次搬家買的東西。
- **`空格 k`/`空格 K`** 新的：問服務器「這是什麽」，小寫浮在角落、大寫進邊欄（同
  `空格 d`/`空格 D`）。（`K` 不動，還是上半頁。）
- **`C-n`** 在插入模式裏叫補全單子；單子開着的時候 `Tab` 是「就這一條」，没開還是
  原來那件事（引用補全）。
- **`h`/`l` 進了動作表**，所以 `dh`、`2dl`、`ch` 都對了；**段落成了文本對象**，
  `dip`、`dap`、`cip`、`yap`、helix 的 `mi p` 一併有了。

- Warning: **破壞性改動：工作區和邊欄合成了一個名詞「區域」。** 一共四個——①正文 ②第二
  工作區 ③左邊欄 ④右邊欄——四個動詞管它們：

  | 鍵 | |
  | --- | --- |
  | `空格 1`–`4` | **點名**去那一區，没開的開出來 |
  | `空格 w`/`C-w` | **走一步**：去下一個**開着的**區，按 ①②③④ 的次序 |
  | `空格 W` | **全開**：四個區域都擺出來 |
  | `空格 q` | **關掉站着的這一區**（在邊欄裏和 `q` 同一件事） |
  | `空格 Q` | **只留一個工作區**：優先留光標所在的 |

  **`空格 s` 和 `空格 S` 没了**（被 `w` 和 `Q` 吸收），`空格 w` 也**不再開**第二工作區
  ——它只走開着的，開一個是 `空格 2` 或 `空格 W`。
  **理由**：從前 `w`/`W`/`q` 只看得見工作區，`s`/`S` 只看得見邊欄，而 `1`–`4` 兩個都
  看得見——三套坐標系說同一件事。

- **`空格 1`–`4` 點名去某一區**：`1` 正文、`2` 第二個窗格、`3` 左邊欄、`4` 右邊欄。
  没開的就開出來再過去。`C-w` 是「下一個」，這四個是「就這一個」。

- **搜索那扇面板，鍵整過一遍。** `/` 回搜索框（和選擇器那一扇裏的 `/` 一個樣）、
  `j k` 竪着走格、`h l` 橫着在框裏挪光標（框裏站着一個塊光標，和正文 Normal 一樣）、
  `d D c C a I A` 就地編輯、`1`–`7` 翻那七個開關、`r`/`R` 換這一處/全部換。
  **`Enter` 一律是「再找一遍」**——只有站在結果上而名單没過期的時候纔是「去那一處」。

### 命令變了 · Commands that changed

- Warning: **破壞性改動：`[editor] sidebar_width` 與 `[editor] detail_width` 没了**，
  `:table-detail <寬>` 也没了。邊欄的寬度現在是**四檔**，按 `w` 輪：`2/10 → 3/10 →
  4/10 → 5/10`（佔窗口的幾分之幾）。
  **理由**：寬度是**那一格**的屬性，不是裝在裏面那扇面板的。從前面板說得上話，於是
  同一個格子裏有三套「最少要多寬」的算法，而 `w` 在多數情況下按下去没有反應。那兩行
  寫在配置檔裏會被拒收並當場報一句，同一個檔裏別的設定照常載入。

- Warning: **破壞性改動：`:wiki` 那一族的子命令全改成連字符。** `:wiki edit` → `:wiki-edit`，
  `global`/`panel`/`reload` 同理；`:wiki line`/`:wiki hide` 併成 **`:wiki-mark`**
  （`line`/`color`/`off`），另有新的 `:wiki-where`（那個詞條寫在哪個檔裏）。
  **理由**：`:wiki` 的參數位子讓給了詞條名——`:wiki 朱宇浩` 現在是「查這個詞條」。
  它們本來就是各做各的事，不是同一件事的幾種樣子。

### 變了 · Changed

- **一次插入是一次撤銷，上屏算在裏面。** 從前開着輸入法時 `u` 是**一個詞一個詞**地
  回撤——一句中文要上屏七八次，於是一句話被切成八次撤銷。現在從進 Insert 到回 Normal
  算一次，跟 vim 和 helix 一樣。
- **程序文件一律橫排。** 縮進與對齊是那門語言語法的一部分，竪過來就没有了；行號、
  改動條、診斷那一欄也都建立在「一行一列」上。`:layout vertical` 與 `-v` 碰上 `.rs`
  只回一句話。Warning: **這是對那一份檔說的，不是把你的設定關掉**：稿子開着竪排，中間去看
  一眼代碼，回來稿子還是竪的。

- **邊欄的寬度是四檔了，按 `w` 輪**：`2/10 → 3/10 → 4/10 → 5/10`，狀態欄寫的就是那
  個分數（**分母都是十**，所以次序一眼看得出）。出廠 3/10，**記在那一側上**——換視圖不變、關掉再開也不變，字典和表格詳情按 `w`
  一樣管用。Warning: **正文永遠保得住 `max(窗口/3, 24)` 欄**：兩欄加起來超了就一起按比例
  縮，所以同一檔在左在右一樣寬（從前右欄拿的是左欄剩下的再取 1/3，60 欄下是 20 對
  13）。

- **邊欄圍成一圈了。** 左右兩堵牆、底下一條，而**最上面那一行就是它的標題**。拿着鍵的
  那一欄整圈是**塗滿的金**，没拿的是一圈細灰線——粗細和顏色各說一遍，分不出顏色也看得
  出來。**底下那一條寫着 `Tab` 走的次序**（`Tab 文件 > 緩衝區 > 大綱 > 尋找`），這一欄
  有哪幾個視圖不必按下去纔知道；窄了就截着寫，`w` 放寬看得全。

- **`:settings` 鋪滿整個窗口。** 它是獨佔的一頁，底下兩行（狀態欄與命令欄）讓給它；
  有話要說的時候命令欄纔畫回來。

- **跨文件的搜索結果不往裏縮了。** 檔名那一行自己就帶着 `▾`/`▸`、又是金色粗體，縮進是
  第三重說法，而邊欄每一格都要用在正文上。行號那一欄也改成按**真用得上的寬度**：三百行
  的稿子就一兩格，不是永遠五格。

### 修好的 · Fixed

- **刪掉出錯的那一行，紅色不跟着走。**（2026-09-21 報的）根子是從來没發過
  `textDocument/didSave`：rust-analyzer 說的話分兩路來，它自己的分析每次改動都重算，
  而 `cargo check`（「cannot find value…」那一種）**只在存盤時重跑**。不告訴它存了盤，
  那一路自開機第一次之後再没跑過——屏幕上那句話是上一次 check 的舊帳。
- **診斷那一格不再是半個圓。** `●▲◆` 在 CJK 等寬字體裏是**兩格寬**（量過：一格
  7.5 像素，它們 15 像素），擠進一格不是被裁半邊就是把整行推開。現在朱是鋪滿一格
  不畫字，另外三檔淡底加 `!` `i` `·`——一百個男人裏有八個分不出紅綠，鋪滿加字符他們
  分得出。
- **起來就死的語言服務器不再每一趟循環重起一次**；答過話的那一個死了纔重起。
- **小終端上按 `空格` 不再什麽都不出**：鍵表按放得下的高度分欄，末一格說還有幾個。

- **光標停在 ruby 上，源碼會展開了**（和 `**粗**` 一樣）。從前不展開，於是一個單獨佔
  一行的 ruby 詞**前面插不進字**——從上一行走下來，光標落在標籤後面而畫面上看不出來，
  打的字就悄悄進了 `<ruby>` 裏。

- **插入模式下不再彈診斷浮窗。** 每打幾個字母就彈一個 warning，比補全還快，於是先看見
  的永遠是抱怨。正在打的那一行本來就是壞的。行號旁那一格照舊亮着，`Esc` 回 Normal 話就
  浮出來。（Neovim 的出廠設置也是這樣。）

- **`N` 往回搜真的往回走了。**（2026-09-25 報的）兩個字以上的詞它會**找回自己**：從光標
  處往前數，而光標就停在這一處的**開頭之後**，於是「上一處」數出來的還是這一處。現在從
  這一處的開頭起算。

- **改完正文回到搜索面板，按 `Enter` 名單會刷新了。**（2026-09-25 報的）從前面板看不見
  正文動過，而且没有任何一個鍵是「重跑」。現在正文一改，右上角當場換成「Enter 開找」——
  不管你人在面板裏還是在正文裏——按 `Enter` 就重跑。

- **選擇器在矮窗口裏不再畫穿狀態行。** 它拿的是整個窗口卻自己算高度，14 行的窗口裏下邊框
  正壓在狀態行上（`-- PIC╰────────╯ Latin`）。

- **大綱與文件樹的長標題截斷處補上省略號。** 從前是**悄悄**斷在那裏，而「斷了」和「本來
  就這麽長」是兩件事。

- **`:settings` 的「設置」二字左邊不再有一個光標。** 那一頁没有可以打字的地方。

- **typst 預覽不再打開一張空白頁。** `tinymist preview` 開兩個端口，先印出來的那個是控
  制面板，對 `GET /` 什麽都不回——現在認的是端着頁面的那一個。**關掉那個檔案，預覽也跟
  着停**（切到別的檔案不停）。

- **切回來發現輸入法還開着？Normal 下再按一次 Esc。** 在別的窗口用系統輸入法打完字切回
  來，它有時候還亮着、鍵被吞掉——編輯器這頭記着「已經讓它讓開了」而事實上没有。

- **picker 走到大文件上不再卡住。** 預覽從前把整個文件讀進內存再切掉 99.99%；現在只讀頭
  上那幾行。一份 19 MB 的碼表：15.18 ms → 0.047 ms。

- **一格表格裏的腳注也浮得出來了。** 兩條規矩（行優先、散文頁上的行不主動打開）夾出一個
  洞：站在 `[^1]` 上什麽都没有，而狀態欄還寫着「腳注」。

- **Linux 上找得到宇浩的數據了。** `yuman` 把碼表平鋪在 `~/.local/share/yume/` 頂層，而
  清單裏寫的是 `data/…`——路徑對，層級差一級。現在兩種布局都認。

- **一段話正好排滿一行，後面不再憑空多一個空行。** 那一格本來是留給段末光標站的，可它
  一天到晚都開着——讀起來像分了段。現在照 vi 的辦法：光標到了纔開（`A` 打到行尾它就長
  出來），Normal 模式下不佔地方。導出、預覽、面板裏一併没有了。

- **表格裏的腳注不再把格線頂歪。** 算列寬的時候 `[^1]` 藏起來當零，畫的時候卻畫了三格
  `⁽¹⁾`——每一條帶註的行都寬出三格。

- **百科邊欄翻得到底了。** `G` 從前停在三分之二處（拿源碼行數去夾，而屏幕上是折過行
  的），短條目按住 `j` 又能把整頁滾成空白。`Tab` 換視圖、`w` 寬窄、`R` 重讀在這一頁上
  從前是死鍵，提示行卻照樣寫着——三處一起補上，`w` 現在把這一欄開到半扇窗寬。

- **`` `j ``（日文新字體）從前按下去什麽都不會發生。** 它寫的是「簡→日文」，而 opencc
  只有繁→日文這一條路。現在是 `繁→日文新字體`。

- **還没載碼表的時候，`空格 d` 不再說「拆分表裏没有這個字」。** 出廠是不載的，於是剛裝
  好的人問哪個字都得到這句假話。現在照實說「碼表没載——`:yume-scheme` 載一次」。

- **`空格 D` 再按一次收起來**（同 `空格 d`），**`空格 k` 的浮窗底下也寫着「空格 K 進邊
  欄」**了——服務器說的話可以有十幾行，而浮窗不收鍵。

- **`空格 t` 那次搬家補完了。** 表格裏按 `t` 從前還是表格組，而手冊寫的是「一個鍵不會
  因爲光標停在哪裏就換一個意思」——現在格子裏的 `t` 也是 vi 的 till。按錯鍵時那一行
  「`空格 t` 後面：…」也從真的鍵表生出來，不再是另抄的一份（那一份少了三個鍵、多了一個
  不存在的）。

- **補全：問題作廢之後回來的答案不再擺出來。** 打了個空格把那次補全取消掉，服務器的回答
  要是這時候纔到，單子會錨在新光標上，而 `Tab` 用的是按舊正文算的範圍——會改錯字。

- **`gd` 的答案不用再等你按一下鍵。** 也不再按服務器手上那一版舊正文去數行列號。

- **搜索那一扇面板，四件**（2026-09-23 提的）：
  **①「哪裏找」成了一個框**——`Esc` 出框、`k` 一下就到它，`i` 進去打一個路徑、Enter 落地，
  和 `:search` 後面那個參數完全一致。`:search` 開着卻想搜整個文件夾，不用退出去重開。
  **② 結果列表回得去了**——走到第一條上再按 `k` 就出來，從前那是個進得去出不來的地方。
  **③ `[智能] 大小寫`**——三態也裝進方括號，和底下三個 `[ ]` 排在同一欄開頭，所以一眼看得出
  它也是空格切換的；四行的次序改成 大小寫、正則、完整匹配、模糊。
  **④ 多一個 `[ ] 替換`**——勾上就長出替換行（從前只有 `:replace` 開得出）。Warning: 它和 模糊
  互斥：勾上替換，模糊自動關掉並畫灰，而那一行**位子還在**，底下的行不會往上跳。

- **`:settings` —— 整頁一扇設置面板**（2026-09-23 提的：「用戶（特別是寫小説的）不需要
  面對 toml 和一堆 key 發呆」）。左邊八組、右邊那一組的項，每一項有名字有一句説明。
  `hl` 換欄、`jk` 上下、**空格**翻開關/換選項/數字加一、`i` 打一個數進去、`d` 撤掉這一
  層、`Tab` 換改動落到哪一份（全局 ↔ 本項目）、`:w` 存、`q` 走。

  **第三欄説「這一項現在從哪一層來」**，後面跟着被它蓋掉的那一個值——`本項目 ← 出廠 0`
  就是「本項目設成 2，出廠是 0」。
  Warning: **存盤不會當場生效**（「即時生效不好，改錯了都没辦法反悔」）：存完 `:reload config`，
  或者下次啓動。
  Warning: **改的那一行改掉，別的一個字節都不動**——你寫的註釋、排的次序、留的空行全在。
  Warning: **不認得的鍵會被註釋掉而不是刪掉**。聽着多事，其實是修復：一個打錯的鍵名**會讓整份
  配置作廢**，同一個檔裏對的設定一條都不生效。
  **八組五十三項**：版面、標記、界面、配色、輸入法、編輯、文件、鍵盤。
  Warning: 没畫出來的只剩兩類，手寫 toml 永遠管用：二十四個色位（十個內置主題已經夠用，而
  終端裏没有取色器），以及值是一張單子或一條命令行的（`[keys.normal]`、`[syntax]`、
  `screenshot`——最後這個**有意不做**：設置面板不該變成從菜單裏運行任意程序的入口）。

- **`:` 的命令菜單裝得下整張單子了。** 從前它最深只到「窗口高的一半」（連兩道框綫和頁腳
  一起算）——24 行的窗口就是 9 行 × 6 欄 ＝ 54 格，而命令正好 55 條，末一條要翻頁纔看得
  見。放寬成**三分之二**：24 行的窗口現在是 **13 行 × 6 欄 ＝ 78 格**，正文還剩 8 行；
  12 行的終端是 5 行，和從前一樣。（2026-09-23 提的。）

- **搜索面板走到別的檔的命中上，不再崩潰。** 空開一個 yumete（草稿只有一行）、`:search .`
  搜整個文件夾、按 `j` 走進結果——命令行那一句「這一條長什麽樣」拿命中的行號去問**眼前**
  那個緩衝區，而命中在別的檔的第六千多行，當場崩。現在別的檔取它自己抓下的那一段。

- **搜索面板打字時，系統輸入法的候選框畫在正文上。** 鍵在邊欄的框裏，而報給終端的光標還
  留在正文第一行——macOS 的輸入法跟着硬件光標走，於是候選框和拼音串都跑到正文上去了。

- **兩個邊欄都開着的時候，看得出鍵在哪一欄了。** 拿着鍵的那一欄，分隔線是粗的、金色
  （`┃`）；没拿的是細灰線。粗細和顏色各説一遍，所以分不出顏色的人也看得見。
  （2026-09-23 提的：「空格 s 切換，但是我不知道目前焦點在哪個裏面。」）

- **一個語言服務器崩了，不再把別的語言的紅綫一起抹掉**，也不再讓狀態欄那句「分析中」
  從此收不回去。

- **typst 預覽：斷了會自己接回來，光標也跟着走了。** 控制面的連接斷掉（排版器重啓了一下），
  從前這一場就再也不跟着按鍵走了，而且**没有任何跡象**——現在兩秒一次自己接回來。預覽也跟着
  光標滾了（那條消息去年就寫好了，一直没人叫它）。順帶一個看不見的開銷：從前**每一幀**都把
  整份稿子複製一遍去問「變了没有」，一章三百 KB 就是每幀三百 KB；現在先問再複製。

- **typst 預覽跟着按鍵走了，而且不必存盤。** 從前只有存盤纔會重畫；現在每打一個字，正文就
  從一條 websocket 推給排版器，它增量重編（實測 68 µs）。**磁盤一個字節都不動**——没存的稿
  子也看得見排出來是什麼樣。Warning: 推的是**你正在寫的那一個檔**，不是被預覽的那一個：一本書是
  主文件 `include` 幾十章，而人整天待在章裏。第一次打開仍然要等它把整本編一遍（三千頁的書
  要幾分鐘），之後就跟得上手了。

## 0.2.0 · 2026-09-19

一本書寫到一半會缺什麼，這一版就補什麼：**書自己的百科**、**竪排裏的表格**、
**一整套 vim 鍵位**、**行號旁邊的 git 改動條**，以及把螢幕上所有浮框收成同一個
東西。

What a half-written book turns out to need: **a wiki of its own**, **tables on a
vertical page**, **a whole vim keymap**, **git's changes beside the line
numbers**, and every floating panel on the screen finally being one thing.

### 新的 · New

- **行號旁邊那一格顯示 `git diff`**（2026-09-19 提的，P1）。綠是這一行是新添的，
  藍是改過的，一條朱綫畫在被刪掉的那一段的下緣——刪掉的行没有行可以着色，畫成一整格
  等於說「這一行不見了」而它明明在那兒。**形狀也分得開**：加與改是實心一格，剪口是一
  條邊綫，不必靠顏色分紅綠。竪排另給一條橫帶，貼着縱走（號碼是畫在正文那兩格上的，
  底色鋪上去會把數字吃掉）。
  Warning: **比的是 `HEAD` 和緩衝區**，所以記號跟着你打字走：在一段上面插一行，那一段的
  竪綫跟着挪；改過還没存的行也亮着。停手 300 毫秒算一次，打字的時候一個子進程都不生。
  Warning: **換行符不算改動**：倉裏開着 `core.autocrlf` 時 `HEAD` 存的是 CRLF 而緩衝區是
  LF，逐字節比會說每一行都改過——helix 就是這麽把整篇標成紫色的。兩邊行尾的 `\r` 都去掉。
  Warning: **不加 git 依賴**，跑 `git diff -U0` 讀它的 hunk 頭；開檔與存檔各一次，量到
  11246 行的檔一趟 4.3 毫秒，畫一幀多花 0.00 毫秒（一次二分查找）。
  出廠開着——它用的那一格本來就是空的，没話說的時候什麽也不畫。
  `:view-diff on|off`，或者 `[editor] diff_gutter`。

- **作品百科（#287）。** `.yumete/wiki.md` 裏寫下人名、地名、門派——一行 `## 名字`
  加底下幾段——編輯器就把這些名字交給分詞器，**在正文裏標出來**（金墨，或者一條
  點線加一塊底色，`:wiki hide|color|line`）；`:wiki edit` 開那個檔，`:wiki panel` 開側欄那頁，`:wiki reload` 重讀。光標停在名字上，詞條就浮在旁邊；
  `gd` 直接跳到寫它的那一行去改。側欄的百科頁和浮框**同一時刻只出現一個**。
  一份 `wiki.md` 可以 `include` 別的檔，所以一個系列共用一套設定是一句話的事。

  A wiki for the book you are writing. Names in `.yumete/wiki.md` are handed to
  the segmenter and marked in the prose; standing on one floats its entry beside
  the caret, `gd` opens the file it is written in, and the sidebar's 百科 page
  and the float never both appear at once.

- **竪排的表格轉九十度（只讀）。** 從前一張 markdown 表在竪排頁面上就是一縱縱散落
  的 `|` 和 `-`。現在它**順時針轉九十度**：表的第一行成了最右那一縱往下讀，列成了
  橫着的帶，牆與交叉跟着轉。要改它就把光標放上去按 `t t`——表格視圖會把頁面翻成
  橫排來編輯。百科浮框裏的表格同樣轉，裝不下就截斷畫「…」。

  A markdown table on a vertical page is turned a quarter turn clockwise and
  locked read-only; `t t` opens the editable view, which turns the page flat.

- **vim 鍵位預設（#428、#429）。** `[keys] preset = "vim"`，或者當場 `:keymap vim`。
  它是**翻譯**，不是第二套編輯器：只翻那些「按下去會改錯字」的鍵。`d c y > <` 是真
  的操作符，等一個動作（`dw de d$ dG df, dt, di( >>`）；計數寫在哪兒都行
  （`3dw`、`d3w`、`2d3w` 是六個詞）；`x s D C Y S % * ; , ZZ ZQ C-r` 都在。
  Warning: **`J`/`K` 仍然是半頁翻動**，合併行是 `gJ`——這一條是定的的，不隨 vim。

  `[keys.normal]` 自己也長大了：右邊可以是一串鍵、一個**動作的名字**
  （`x = "delete_selection"`，`:keymap actions` 列出全部 80 個），或者一條 `:命令`。

- **`空格 f` 挑選器重做。** 居中的大面板，左邊列表右邊預覽；一進去就在列表層，
  `jk` 走、`/` 纔開始搜；行首是檔名、後面灰色的路徑；命中的字母金色；最近開過的
  排前面，散文排在代碼前面。

- **改動條（#55/#298）。** 行號和正文之間本來就空着的那一格，現在用底色說這一行
  跟 git 裏的那一份比起來怎麼樣：**綠＝新添、藍＝改過**；**刪掉**的那一種不塗滿
  一格，只在缺口下面那一行的頭上畫一條朱色細綫——那一行還在，是它上面少了東西。
  竪排時號碼帶底下自己多一列，剪口改畫在右半格。出廠開着，`:view-diff off` 關掉；
  不在 git 裏、没動過、機器上没有 git，都是一筆不畫。算在開檔與存檔那一刻（一趟
  4–11 毫秒），打字的時候一個子行程都不生。

  The blank cell between the line number and the writing now says what git thinks
  of that line: green added, blue changed, and a thin 朱 edge where lines were
  cut out — a deletion has no line of its own to colour. `:view-diff off`.

- **`:view-code`——圍欄裏的代碼按它自己的語法上色**，tree-sitter，**九種語言**：
  Python、JavaScript、JSON、YAML、TOML、HTML、CSS，以及 **Rust 與 Go**（2026-09-19
  添的，有人拿它寫這兩種）。`.py` `.rs` `.go` 這些檔整個也上色，Tab 打的是空格。
  兩種語法一共 1.28 MB（13.41 → 14.69 MB），量過纔加。

- **讓開。** Normal 模式下系統輸入法自己退開，回 Insert 再回來——用的是輸入法自己的
  掛起協議（0.2 毫秒），不是切換輸入源（那條路三次壞一次）。

- **`:view-margin never|dense|loose|always`** 取代 `:view-dense`；
  **`:sidebar-left`/`:sidebar-right`** 開關側欄，**`:panel-left`/`:panel-right`**
  管面板擺哪邊。

- **五對十色**：橙、粉、青、黃、綠入列，朱又是紅的了。

- **`gJ` 合併的是選區，`g3J` 終於會數數**；`gj`/`gk` 走文件的行（和 helix 一致），
  竪排下 `gh gj gk gl` 跟着 `hjkl` 一起轉。

- **一條註釋蓋住幾行，就是這幾行的註釋**（#288）——畫出來、描邊、導出都照這個算。

- 零碎：不帶檔名開 `yumete` 是一張白紙，`-c` 接着上次；`:open` 不帶參數就是挑選器；
  命令列從頭到尾是 ASCII；竪書的行號兩個一格；Linux 自己找得到截圖工具。

### 鍵位變了 · Keys that changed

- **`空格 e` 刪了**，鍵位省下來。開關側欄用 `:sidebar-left`/`:sidebar-right`。
- 竪排下 `gh gj gk gl` 跟着頁面轉，和 `hjkl` 一致。

### 浮框 · The floating panels

從前螢幕上有八個地方各畫各的框：浮框、鍵表、命令選單、問句、挑選器和它的預覽、
候選欄的兩個。現在是**同一個**（`chrome`），於是規矩也只有一份：

- **同一時刻只畫一個**，先後是 `:` 選單 ＞ 挑選器 ＞ 半按下的鍵 ＞ 註釋/詞條。
  輸入命令的時候百科窗口自然就消失了。
- **多大**：橫排寬不超過 2/3、高不超過 1/3；竪排轉置（寬 1/3、高 2/3），這樣不打破
  行文。站在光標不在的那個角。
- **底色離紙五檔**（第 85 檔），框裏的文字**不再自帶底色**——下面是什麼顏色就是什麼。
- 名字往右挪一格，和框裏的內容左邊對齊。

### 修好的 · Fixed

- **反引號裏的 `%%` 會把後面半本書變成註釋**（2026-09-19 報）。病根不是
  「反引號裏的 `%%` 不認」，而是**反引號的配對算錯了相位**：一個代碼段由幾個反引號開
  就要幾個關，而這裏取的是「下一個反引號」，於是 ``` ``%%`` ``` 被當成一對**空**代碼段，
  掃描回到 `%%` 上、開了一條註釋。這個檔自己的手冊第 394 行就是這個形狀，從那裏一路灰
  到 477 行。同一個錯在四處：畫面、跨行判斷、導出、Typst。
  Warning: **導出會因此靜靜刪掉正文**——屏幕上整章還在，`:export` 交出去的少幾段。百科也中：
  三條詞條的 wiki 只讀出一條；正文裏一行普通的 `[yumete] x.md` 被假註釋吞進去之後，
  還真的被當成指令去讀了那個檔。
- **`gf` 停在百科詞條名上說「這一行没寫文件名」**——那句話對這一行是真的，對光標底下
  那個詞是假的。詞條名指着一個文件，現在 `gf` 也跟着走（`gd` 照舊）。
- **側欄的百科頁把表格當散文折行了**，每行的尾巴落到下一行的頭底下。現在和浮框一樣
  畫成表格，裝不下就截斷。
- **`:export html`/`:export typst` 從前會把一條没閉合的 `<!--` 底下的整篇稿子吞掉**，
  一聲不吭——屏幕上還是整章，交出去的只有那一段之前的幾行。跨行是註釋本來的規矩，而
  「没人閉合」那一種現在退回它自己那一行為止。
- **vim 預設裏 `.` 重複的是展開出來的最後一個鍵**，而且那個鍵又被當成別名展開了一次：
  `x.` 吃掉整行，`dd.` 只刪一個字。現在 `.` 記的是**你按的那個鍵**。
- **`f` 之後再按 `x`，剪掉的是 `f` 選中的一整段**（`x` 自己的展開裏那個 `;` 被當成
  「重複查找」了）。别名展開裏的 `;` 現在一律是「收起選區」。
- **一條自引用的 `[keys.normal]`（`Q = "dwQ"`）會讓編輯器崩掉**——不是報錯，是 abort，
  没存的東西跟着走。
- **`s` 從前什麽也不改**：它寫作 `;c`，而 `c` 後來成了操作符，於是按 `shello` 得到的是
  一個空行。
- **`dge` 刪掉整個文件**（vim 的 `ge` 是「上一個詞的詞尾」，這裏的 `ge` 是「文件末尾」）。
- **竪排下 `:render off`/`:table off` 照樣把表格的 `|` 畫成框線**——那個模式的全部承諾
  就是原樣顯示文件。圍欄裏當例子寫的表格同樣被轉。
- 竪排表格裏，格子內的 `-` 和 `+` 被畫成了框線（`UTF-8` → `U T F │ 8`）。
- 浮框在矮終端上只剩一個「…」；截斷標記按一格算寬，而 `ambiguous_width = "wide"` 下它是
  兩格，於是每個被截的格子都長出兩格、最後一欄被擠出框外。
- 腳註、`%%註釋%%`、`:write` 的確認框都跟着百科長出了一個全角空格的縮進。
- 動作找不到東西時，操作符照樣剪掉一個字（`df,` 在没有逗號的行上說「這一行上没有
  「,」」，然後刪掉一個字；`d0` 在第一列、`di(` 在括號外、`ciw` 都一樣）。

- 挑選器從前一按 `jk` 就在狀態列裏打字，`Esc` 直接退出編輯器。
- 浮框折行時**每行末尾的一個漢字被吃掉**（「執掌法會加冠之」，没有「禮。」）——
  折行的預算没有先扣掉框線和留白。這個錯比 2/3 那條規矩還老。
- 竪排下一張已經對齊過的表格，表頭和表身對不上，而且光標一動就變：表格按「屏幕上
  那幾行」量寬，而竪排「一屏幾行」被當成了終端的高度——竪排一行是一縱、橫着排開，
  一屏的行數是擺得下幾縱。
- 竪排表格的隔行底色在每格文字寫完的地方就斷掉：補空是虛字，而虛字從前一律畫在
  頁面底色上，不接下面那一層。
- `2d3w` 從前刪 23 個詞（兩個計數被拼在了一起，不是相乘）。
- `yyp` 從前貼低一行；`wD` 從前刪掉整行。

## 0.1.0 · 2026-09-15

頭一版。底下幾節裏寫着「變了」的，說的是**做的過程中變的**——前面没有上一版
可比。之所以留着，是因為它們多半在說「為什麼是現在這樣而不是你以為的那樣」，
而那正是一個從 Helix 過來的人會問的。

The first release. The sections below that say 「變了」 mean *changed while it
was being made* — there is no previous version to have changed from. They are
kept because most of them answer 「why is it this way and not the way you
expected」, which is the question somebody arriving from Helix will have.

### 命令變了 · Commands that changed

- **命令表摺成了一棵樹：41 個名字，從前是 61 個**（#283）。同一件事的幾個名字從前
  各佔一格，`:wrap` `:dense` `:bands` `:sentence` `:hanging` `:numbers`
  `:typewriter` `:focus` `:meter` `:hud` `:preview` 全是版面，卻在命令列表裏散着
  排。現在它們歸到七個父親底下：

  | 父親 | 底下有 |
  | --- | --- |
  | `:view` | `wrap` `dense` `bands` `sentence` `hanging` `numbers` `typewriter` `focus` `meter` `punct` `hud` `preview` |
  | `:check` | 原有的幾項 ＋ `merge` |
  | `:table` | 原有的幾項 ＋ `jump` `find` |
  | `:count` | `progress` `target`（不帶詞還是數字數） |
  | `:write` | `all` `as` |
  | `:buffer` | `list` `next` `previous` `close` |
  | `:theme` | 原有的調色盤 ＋ `system` `dark` `light`（`:appearance` 改叫 `:theme`） |

  **葉子的名字不變**，所以 `:dense` 現在寫作 `:view-dense`——多打一個詞，換來的是
  補全列表短了三分之一，而且看得出哪幾件事是同一類。七個名字順帶改了，因為歸了類
  之後舊名字不再說得清自己是什麼：

  | 從前 | 現在 |
  | --- | --- |
  | `:note` | `:view-punct` |
  | `:conflicts` | `:check-merge` |
  | `:row` | `:table-jump` |
  | `:search` | `:table-find` |
  | `:bclose` | `:buffer-close` |
  | `:wa` | `:write-all` |
  | `:saveas` | `:write-as` |

  **打了舊名字不會只挨一句「没有這條命令」**：`:dense` 答的是「没有 `:dense`，
  你要找的是 `:view-dense`」，`:prog` 答 `:count-progress`，`:punct` 兩處都有就
  兩處都說。

### 補全面板 · The completion panel

- **名字跟在代號後面，灰的**（#291）。`:yume-scheme` 列的是前端找到的方案，而 yume 裝進去
  的方案是按槽位取名的——`custom.6947b838`、`custom.cc2d1290`，一列十六進制看不出誰是誰。
  現在每一行後面跟着它自己的名字：

  ```
  scheme custom.6947b838   冰雪清韻
  scheme custom.cc2d1290   天碼
  scheme lingming          靈明
  ```

  **代號仍然是打進去的那個**（名字會變、會撞，槽位不會），名字只管讓你認出是哪一個。
  **而且搜得到**：打 `:yume-scheme ` 之後點一下 Shift 切中文，打「冰雪」就只剩那一條——
  「冰雪」既不是 `custom.6947b838` 的前綴，也根本不在裏面。

  只有「名字本身是代號」的那種行才有備注。`on`/`off` 旁邊再寫一次「on」是噪音，而且高亮
  那一行的說明本來就在底下那條。欄位窄到放不下的時候**先丟備注**——它是解釋，不是你要打
  的東西。

### 輸入法 · The input method

- **輸入法有三個狀態了，`:yume on|abc|off` 進，輕點 Shift 切中英**（#290）。從前只有兩
  個，而且 `:yume off`、`C-Space`、輕點 Shift **三個入口做的是同一件事**。現在：

  | 狀態 | 怎麼進去 | 底下那行 |
  | --- | --- | --- |
  | 中文 | `:yume on`/輕點 Shift（從 ABC） | `[靈明]` |
  | ABC | 輕點 Shift/`:yume abc` | `[ABC]` |
  | 關 | `:yume off` | 什麼都不寫 |

  「ABC」和「關」在鍵盤上看着一樣，**差別是 yume 還在不在**——而這個差別是實的：報得出
  「單獨按下的那一個 Shift」的終端開關，同時會讓**系統輸入法組不了字**（#271 就是這麼來
  的）。所以那個開關現在**只在 yume 接管着鍵盤的時候推上去**，一交還就撤掉。兩件事都
  要，而它們要的是同一個開關。

- **輕點 Shift 從 09-05 起就不靈了，到 09-08 纔發現。**（#290）修 #271 的時候撤掉的正是
  「上報裸修飾鍵」那一個開關——協議裏只有它管這件事。單測是綠的：`ShiftTap` 一直没錯，
  錯在**終端從來没被要求送那個事件**。

- **`C-Space` 不再是輸入法的開關，也没有別的鍵接手。** macOS 把 `C-Space` 花掉兩次
  （Spotlight、切換輸入源），在那臺機器上它根本到不了終端；接手的 `Shift+空格` 同一天
  又退了回來，因為它在多數輸入法裏是全/半角，而 yume 「關」着的時候鍵盤正在系統那個
  輸入法手上——最要緊的那個方向（關→開）恰恰按不動。「空格快捷鍵太寶貴了…
  我建議還是做成 command。」外面那個開關一天按不了一次，值不起一個鍵；裏面那個（輕點
  Shift）本來就不佔鍵位。

### 鍵位變了 · Keys that changed

- **小寫刪，大寫剪：`d` 不再吃掉剪貼板。** Helix 的 `d` 會順手把删掉的東西存進
  寄存器，而寄存器只有一個——複製一段，路上删掉一個礙事的頓號，那一段就没了。
  現在四個鍵一條規矩：**`d` 删、`D` 剪切、`c` 改、`C` 剪切後改**，只有大寫的那兩個
  碰剪貼板。`D` 和 `C` 在 Helix 裏本來就空着，所以没有擠掉任何既有的鍵；
  `A-d`/`A-c`（Helix 那對「删而不動寄存器」）**退場**，換完之後它們就是 `d`/`c`
  的長寫法。表格裏也一樣：`d` 清空這一格、`D` 連帶放進寄存器——填表正是這條規矩
  最值錢的地方。

- **竪排的 `j`/`k` 走得過段尾了。** 從前 `j` 走到一段的最後一個字就停住，下一縱
  要靠别的鍵纔過得去。横排的 `h`/`l` 早就跨得過行尾（「一行不是一堵牆」），
  竪排那一對卻還在用「不越出本行」的那個函數。哪一對沿着字走，哪一對就跨得過去。

- **表格三種看法是 `t o` `t b` `t f`，詳情欄還是 `t i`。** 表格有三種看法了
  （#275、#283）：`t o` 源碼、`t b` 基本、`t f` 全。中間那一種曾經借走 `i` 一天，
  詳情欄一度改叫 `t I`；借的還了，**詳情欄叫 `t i`**（information），從前是 `空格 d`。
  `t t` 是把整個窗口讓給表格，`t q` 把窗口還回去。

- **`t` 整個給了表格。** 源碼模式下 `t` 本來是「走到下一個某字母的前面」——
  漢字没有字母，這個鍵在中文稿子上等於空着。現在它在哪個模式下都是表格：
  `t t` 進表格，`t q` 出來，`t f` 對齊，`t ]` `t [` 走到下一張/上一張表。
  `f` `F` 照舊，till（`t` `T` 的那一半）**退場**，不留別名。

- **`Enter` 和 `*` 在 Normal 模式下退場。** `Enter` 太容易誤按——在 Normal 裏多按
  一下，頁面就跳走了。它們做的事現在是：
  - **`g/`** 找選中的那段（或光標下的詞）在整份稿子裏的下一處，跳過去；
  - **`g?`** 同一個問題，答案畫在另一個工作區，你不動；
  - **`t/`** `t?` 表格裏一欄一欄地找，同一對意思。
- **數字和動作的位置定下來了**：序列裏是「命令＋選擇＋動作」——`g3d`、`g2-5d`、
  `g30g`、`t20,20g`、`t1a2d8as`、`t2-10?`；單鍵前面的數字還是次數（`3w`、`5j`）。
- **排幾欄是 `t1a2d8as`。** `a`/`d` 各記下一欄（順排/倒排），最後那個 `s` 纔動手，
  所以打到一半不會自己排起來——`t1s2S8s` 那種寫法做不到，因為 `t1s` 本身就是一條完整
  的命令。一欄的 `t1s`/`t1S` 照舊。
- **`30G`**（或 `g30g`）去第 30 行；`G` 去最後一行。
- **`3gd`/`g3d`** 在表格裏改成「在第 3 欄裏找」，`g2-5d` 是第 2–5 欄。

### 新的 · New

- **分詞著色多了兩種畫法，而且換了出廠值。** 從前只有底色（`tint`）和字色（`ink`）。
  字色隔一個詞把墨調暗一階，問題是**暗的那幾個詞讀起來像強調**——量出來兩支墨差
  1.38:1。現在出廠是**色相**（`:word-show 色相`/`color`）：隔一個詞換成一支淡藍，
  **亮度幾乎不動**（深色頁 1.007:1，淺色頁 1.047:1），分得出來卻没有一個詞比鄰居響。
  用的是藍↔黃這個軸而不是紅↔綠（紅綠色盲約佔男性 8%，而這個記號的全部價值就是
  分得出來）；已經上了色的段落——標題的金、連結的藍——**一點不碰**。
  Warning: 淺色頁那支藍比深色頁的濃：墨越暗，眼睛分辨色相的本事越差。

  第四種是**線**（`:word-show 線`/`line`）：字的墨、紙的色一點不動，只在詞底下
  畫一道淡線。横排是整個詞下面一條、詞與詞之間斷開；**竪排不提供**——竪排一格只有
  一條下横線，而 Insert 的光標就是那一條。

- **`yumete --lang=en`，以及 `:language`（短名 `:lang`）。** 編輯器自己說話的語言
  從前只能改配置再重開。`zh` 繁體/`zhs` 简体/`en` English，命令當場換，**回話已經
  是新語言**——一個讀不懂繁體的人打了 `:language en`，如果確認那句仍是繁體，他就
  不知道成没成。

- **搜索認大小寫的方式變了：模式裏没有大寫就不分**（#301）。從前 `/todo` 找不到
  `TODO`，只有 `:s` 有一個手寫的 `i` 旗標。現在是 smart case，和 Helix 一樣：
  没有大寫就不分大小寫，**打出一個大寫就是在說「這個要照字面找」**。稿子是漢字，
  漢字没有大小寫，所以絕大多數搜索白拿這一條；而 `TODO`、`ISBN`、人名這種要照字面
  找的，本來就帶着大寫。一次性反過來寫 `(?-i)`，一直反過來寫
  `[editor] smart_case = false`。

- **光標旁邊那個牌子出廠是 `full` 了**（#284）。從前出廠是 `basic`——一顆藥丸，一個字
  都不蓋，自己去找頁面上的空白，理由是「出廠那一檔在最壞情況下要和 `off` 一樣不損失
  東西」。現在是 `full`：一塊帶框的面板，釘在光標正下方，蓋住那裏的正文。**牌子先得
  一眼看得見**，而被蓋住的那幾個字，光標挪一下就露出來。不想被蓋，`:view-hud basic`
  一句話回去。

- **一存之下檔案翻了幾倍，`:w` 先問一句**（#295）。一個鍵可以把一份稿子變成三份那麼大：
  `t F` 對齊一張表，最寬那一格是一整段，於是每一行都補到那麼寬——這份 `development.md`
  就一鍵從 425,694 字節變成過 2,945,642（#292，那一次已經修了）。修掉的是那一次；稿子和
  磁盤之間最後一道門是存檔。現在 `:w` 遇到**又翻倍、又多出 256 KB 以上**的時候停下來，
  在螢幕中央開一扇「安全核驗」：正文說的是數字——「這一存會把《第一章.md》從 25 KB 變成
  1.1 MB，44.1 倍」——不是「幅度較大」，因為形容詞正好是你没法覆核的那一半。三個答案：
  `y` 照存、`d` 看改了什麼（就是 `:diff`，**這一存不做**）、`n` 不存（`Esc` 同義）。
  **兩個條件缺一不可**：只看翻倍，一份 3 KB 草稿寫成 7 KB 就會被攔，那是一個早上的活；
  只看多 256 KB，一本長篇加一章就會被攔。新檔案第一次存**永遠不問**。問題開着的時候
  鍵盤全歸它，不是那三個鍵的一個都漏不到底下的稿子上。今天只裝在 `:write` 上。

- **你自己裝進 yume 的方案，`:yume-scheme` 裏也有了**（#169 的另一半）。yume 重構之後方案
  分兩處放：出廠那幾個是 `schemes/<名字>.toml`，使用者自己裝的各佔一個槽位
  （`…/Yume/installed/<八位十六進制>/`，裏面是 `custom.ytab` 碼表、`custom.yzg` 字根、
  `custom.ycdv` 拆分、`custom.yscm` 設置）。從前只掃前面那一半，於是裝好的冰雪清韻與 天碼**一個都列不出來**。現在兩處都掃：名字取自 `custom.yscm`，代號是 `custom.<八位>`，
  碼長與選重鍵照那份設置辦（不猜），拆分注解走那個方案自己的 `custom.ycdv`。實測：從前 5 個方案，現在 7 個——`custom.6947b838 冰雪清韻`、`custom.cc2d1290 天碼`，打 `shu`
  各自出「似乎」「酸」，注解畫得出「西一厶夊 · Sx-Hv-Uv-Dv」。Windows 的 `data/custom/` 與
  方案管理之前的裸 `custom/` 也認，同一格只算一次。

- **`t a`：全窗表格裏，太寬的格子折到自己那一欄的下面幾行**（#283）。2026-09-07：「把所有超长的单元格都在单元格下方的空行中 soft wrap。」一個字都不藏、也
  不用左右捲：一行有多高看它最高的那一格要幾行，行號只畫在起頭那一行，下面幾行是同一
  行的續行。`t w` 和 `t a` 是同一件事的兩個開關，**永遠不會同時亮**，而且**兩個都是離開，
  不是換一種藏法**（2026-09-08）：在摺起裏按 `t a` 換成折行，在折行裏按 `t w`
  是**全部攤開**，各自再按一次也回到「攤平」。要從折行換到摺起，攤平了再按 `t w`。
  （没有做成 `t w` 三檔循環：那會讓同一個鍵在正文裏是開關、在窗裏是循環。）正文頁面上按 `t a` 會說要先
  `t t`——那裏的行是共用的折行層算的，它没有懸垂縮進——**設定照樣記下**。

- **全窗表格是一扇窗，走不出去了**（#283）。`gg`、`G`、`g30g`、`:120`、搜索在窗裏一律
  夾在表內並說一句，滾輪滾到頭就停；出去的路只有 `t q`（交回窗口）、`t o`/`t b`/`t f`
  （換一種看法）和 `t ]`/`t [`（下一張表）。從前它是漏的：`G` 一按光標跳進底下那一章，
  窗裏没有表可畫，窗口就**自己**交回給正文——全窗表格會在没人要求的時候結束。堵上之後
  窗裏的行號改成**這張表自己的條號**（第 1 條、第 2 條…），狀態欄的「第 N 行」和 `t1g`、
  `t20,20g` 數的都是它：窗裏每一個數字都指同一件事。

- **`:view-hud off｜basic｜full`：光標旁邊那個牌子，三檔**（#284）。打了一半的命令在光標旁
  邊有一份，一直是一根細線連過去。現在它是一顆**藥丸**（默認 `basic`：金字暗底，角指
  回光標，**一個字都不蓋**——自己去找頁面上最近的空白），要更醒目就 `:view-hud full`：一塊
  **帶框的面板**釘在光標正下方，位置固定，**蓋住那裏的正文**。要清淨就 `:view-hud off`，狀
  態欄右端那一份還在。
  外框和「蓋字」是同一個決定：帶框的面板要的是光標附近一塊三行高的空地，一頁稿子上没
  有這種東西，所以要框就得蓋；而字一旦畫在跟正文同一張紙上，没有框就没有東西說明哪幾
  個字不是你寫的。默認不是 `full`，因爲 Normal 之下這個牌子寫的正是**你打的那個數**，
  釘在光標下面蓋掉的正是 `3`、`2t`、`d3l` 要數的那幾個字。
  `full` 會避開 `空格` 選單、`:` 選單、挑選器和表格側欄；候選框比它大，兩個都要光標下
  面那一格的時候，候選框贏。`:render` 不寫這一項——那四項說的是「檔案怎麼畫」，這一項
  說的是「編輯器怎麼跟你說話」。

- **`gx`：跟着連結走**（#285）。光標下面那個 `[文字](目標)` 或 `[[第三章]]`——**Ctrl
  點一下**也一樣。網址交給系統的瀏覽器；本書的另一篇**在這個窗口裏打開**，成一個緩衝
  區；`#雪` 這種就跳到那個標題（先開那一篇，再跳）。光標在連結的哪一段都算數，包括
  所見即所得 藏起來的那個目標——看不見的那一截，不能要求讀者站上去。
  `[[第三章]]` 是**篇名**不是檔名，後綴是這本書的事；相對路徑照連結所在的那個目錄算。
  **只有 `http` 和 `https` 交給系統**：稿子是會從郵件裏來的檔案，而 `open` 會啓動任何
  一個聲稱認得某個協議的程序，所以 `mailto:` 和別的協議一律說出來、不執行，絕對路徑
  （`/etc/…`）同樣不跟。交給系統的那一步不經過 shell——網址是作爲一個參數遞過去的。


- **`t w`：太寬的格摺起來，`t i`：摺起來的那一格在詳情欄裏讀全**（#283）。稿子裏的表
  格常有一欄是一整段話，它一寬，後面每一欄都被擠出屏幕外——`t w` 把超過 32 格的那一
  截收起來，斷口畫一個 `>`。**用的是半角 `>` 不是 `…`**：Unicode 給的每一種省略號都
  是東亞「模糊寬度」，編輯器算一格終端算兩格，那一行往後每一欄就差一格，而且偏偏差
  在摺起來的那幾行上。光標所在的那一格永遠不摺，所以摺着照樣改字。**只在 `t f`（全）
  底下摺**——「基本」那一級的規矩是不藏、不摺、不替換，按了它會直說要 `t f`，不會自
  己把級別調上去。要讀全那一格就開 `t i`（詳情欄）。

- **詳情欄在 markdown 表格裏也開得起來了**（#283）。從前 `t i` 問的是
  「這個**檔案**是不是一張表」，於是 `.md` 裏的每一次都被當成腳注問題轉走，一欄一欄
  列出來的那個面板只有開 `.csv` 纔見得到。現在問的是「光標**站在**哪裏」。順帶：一行
  的欄位是按表格自己的分欄算的（從前拿 `|` 硬切，兩頭各多一個空格子，於是面板整體答
  偏一欄），而且**一份文件裏的第二張表按它自己的欄名算**——從前拿的是第一張表的欄
  名，`t y` 在第二張表裏報的是第一張表的欄，而且報得理直氣壯。

- **`:convert`：簡繁，交給 opencc**（#241）。`:convert s t` 整份轉繁，`:convert t s`
  轉回來，不帶參數就列出七個代號和每一個能去哪裏。**這件事 yumete 自己不做**：发 在
  头发 裏是 髮、在 发现 裏是 發，一張字表答不了，要詞典加分詞，而 OpenCC 已經認真做
  了十五年——自己再寫一個只會寫出一個更差的，而稿子要信它。没裝就說一句怎麼裝，一個
  字都不動；macOS 上 `:convert-opencc install` 直接替你裝，別的系統只把命令印出來
  （那要 sudo，全屏編輯器不是該問密碼的地方）。opencc 自己的五個之外多兩個：**`c`
  大陸通規繁體**和 **`g` 古籍通規繁體**——OpenCC 的繁體是港臺字形（爲 説 裏），大陸
  出版社排繁體書用的是通規（説 内 吴），差的是字形不是用詞，幾十個字一個換一個，所
  以它是一張表（抄自 GujiCC）。從 `c` 出發就把那張表倒着走一遍回到 opencc 認得的字
  形再交給它，`:convert c tw` 是這麼走的；通規把 蝨 併進虱、嶽 併進岳的那幾個字倒不
  回去，原樣留着不猜。帶 `p` 的那幾個配置連詞彙一起換（内存 → 記憶體），會改字數也
  回不去，所以要明說 `force`。**反悔按 `u`**，一次轉換是一步撤銷——別拿反方向當撤
  銷，繞一圈回來的不是你原來那份稿子。

- **`:check-charset`：排版社没有的那個字**（#240）。找出不在**任何**字集裏的字——通
  用規範、臺灣、香港、古籍四個都没有的那些。它可怕在不在你這邊出錯：你的字體有它，
  屏幕上一切正常，排版社的没有，三個星期後它變成一個豆腐塊，而且每一次印刷都這樣。
  資料早就在編輯器裏了——`:yume-scheme` 載的那份拆分表帶着每個字的字集。**一個字一
  行，不是一處一行**：一個帶生僻字的人名出現四百次是**一個**決定，四百行只會把另外
  那三個字埋掉，所以給的是第一次出現的地方、全文多少處，加上它的 Unicode 區塊——區
  塊纔是「字體會不會有它」的答案。

- **`:check-punct`：那個没有收尾的「**（#238）。三樣東西：中文裏的半角 `,` `.`
  `!` `?`（輸入法晚切一下就有一個）、該是 `……` 的 `...`、以及**開了口没收尾的
  「」『』（）《》〈〉【】**。第三樣纔是它存在的理由——少一個 `」`，它那一行看不出
  任何問題，而從那裏往後整章的引號意思全反了，校對的人盯着出事那一頁什麼也看不出
  來，因為那一頁是對的。只在**中文旁邊**纔算數：`3.14`、`1,000`、`README.md`、
  整句英文裏的半角標點全都對，`` `代碼` `` 和圍起來的整塊一概不看。跨段的引文也不
  會被冤枉：每段重開一個「、最後一段纔收的排法是對的。

- **`:view-sentence`：一句一縱地校對，文件不動**（#237）。手冊從前教的是
  `:%s/。/。\n/g`——拿改文件當看法用，撤銷少按一次就寫進去了。現在竪排開
  `:view-sentence`，每個句號、問號、嘆號、省略號之後就另起一縱，`:view-sentence off` 回去，
  稿子一個字節都没動。長句照常換行（只是下一句一定另起），句末的引號跟着句號走：
  `「你回來了。」` 是一句。斷的就是 `(` `)` 跳的那條界——縱頭正是按 `)` 會停的地方。

- **着重號：竪排的 `*強調*` 點在字旁邊**（#236）。漢字不會斜——中文的強調從來是每個字
  旁邊點一個點，竪排點在右邊。所以竪排時 `*這樣*` 直接畫成着重號，不用新語法：`*字*`
  本來就是 `<em>`，而 `<em>` 在中文裏的樣子**就是**着重號。點畫在注音/旁置句讀/稿紙
  刻度那一欄，排最後——那一格有注音或者掛着標點就歸它們。那一格是排版時**買下來的**，
  和注音一樣按需要留，所以密排也點得出來，没有強調的段落一格都不多花。`**粗**` 不點：
  那是字重，兩樣都點半頁都是點。

- **`:diff`：改了什麼，按詞比**（#235）。中文的一段就是一行，所以所有按行比的工具在
  中文稿子上都等於没說——挪一個「的」，`git diff` 把整段抹掉再畫回來。這一條按**詞**
  比，用的是編輯器自己的分詞：`ch01.txt:2: 那年冬天，雪下得[-很早-]{+極早+}。`，
  `gf` 跳過去。不帶參數是跟磁盤上那一份比（「這一坐下來我改了什麼」），帶路徑就是跟
  昨天那一稿比。

- **`:ruby-auto`：整份稿子按詞注音**（#234）。一個字一個字注是注不完的。這一條把選中
  的那一段——没有選區就是整份——按詞走一遍，讀音從宇夢的讀音表按**整個詞**查：了 在
  為了 裏是 `le`，在 了解 裏是 `liǎo`，一個字一個字查的工具必然錯一半（Word 的「拼音
  指南」就是這麼錯的）。已經注過的原樣留着，你手改過的讀音不會被蓋掉；注了幾個詞狀態
  欄會說，不要就 `u`，一步全退。同一個拼法只差聲調的（為 `wéi`/`wèi`、難、好、教、中）
  讀音表本身不帶調，分不出來，取常用的那一個。真正好用的是 **`:ruby-auto rare`**：每
  個字都有讀音的小說是課本，只在真正生僻的那幾個字上有讀音的小說纔讀得完，所以它只注
  **四套現行字集（大陸通規、通規繁、臺灣、香港）都没收**的字。寫出來的是這份檔案本來的那種方言（`.typ` 出 Typst，別的出 HTML），逐字一組，竪
  排那一欄早就替它讓好了位置。

- **`:check-usage`：一本書裏兩個寫法**（#233）。「裏」四百次、「裡」三次，這不是三個
  錯字——兩個都是規範的漢字——這是一份還没定下來的稿子，而没有任何工具會說話：Word 查
  的是病句，Grammarly 是英文的，拼寫檢查器按空格切詞，一整章在它眼裏是一個詞。
  所以這一條**不問字典，問這份稿子**：同一組的兩個寫法都在這裏寫過才算數，寫得多的
  那個就是它想要的那個。結果是一個 `檔名:行號:` 的緩衝區，`gf` 跳過去改。自帶六十來
  組（裏/裡、為/爲、臺/台、著/着、甚麼/什麼、身分/身份……）；這本書自己的名字寫在
  `[editor] usage_groups`，一行一組——阿嬌和阿姣任何異體字表都不會有，而它恰恰是一年
  下來最會走樣的那一個。

- **從 Excel 直接 ⌘V 貼進表格**（#226）。Excel、Numbers、LibreOffice、瀏覽器裏的表格
  往剪貼板上放的都是製表符分隔的行，而終端把它整批送進來的那一條路從前是被拒的——
  格子裏不能有 Tab，所以一個表格編輯器最該收下的那一種粘貼，恰恰是它唯一不收的。
  現在它和 `p`、`空格 p` 走同一條路：從光標所在的那一格往右往下填，`|` 表格不夠寬就
  自己長欄，CSV 貼不下就直說。順手修掉一個原本就在的錯：貼到表尾之後的新行從前寫在
  檔案最末（空行的後面），兩行貼進「字,說明 / 木,樹」會變成「甲,乙 / 丙 / ,」。

- **表格有三種看法，`t` 那一組鍵切換**（#275）。整頁的表格視圖不是另一種東西，它只是
  一張表剛好從檔案的頭鋪到尾——所以稿子中間的一張表也能有同一件事：

  - **正文**（`t q`）——`|` 就是一個字符，鍵是正文的鍵。
  - **表格操作**（`t i`）——逗號、跳格、`|` 一個都不藏，但 `Tab`、`t o`、`t s`、`gd`
    全是格子的意思，而且**表格那幾行不再折行**：一行就是一行，數得清第幾欄。
  - **真表格顯示**（`t t`）——畫成格線，也就是 `.csv` 一開就是的那個樣子。

  三種之間直接切，`t i` 在真表格顯示裏是回到中間那一種，不是回正文。

  管到哪幾行，看檔案自己說了什麼：`.csv` `.tsv` `.md`、或者旁邊有 schema 的，是**整個
  檔案**的狀態——在兩張表中間的段落上按也算數，每一張表一起變，光標走開了也還是表格；
  `.txt`、`.yaml`、貼進稿子的一段跳格分欄，只管**光標底下這一段**，走出去就回正文。
  `|` 表格自己每一行都寫明了它是什麼，所以它走第一條，哪怕坐在一份 `.txt` 裏；猜出來
  的那一段纔走第二條——猜的東西不該在讀者走開之後還留在畫面上。

- **`::`：忘了命令叫什麼，就說它是做什麼的**（#224）。空的 `:` 行上再按一次 `:`，
  那一行就從「命令叫什麼」變成「命令做什麼」：`::竖排` 找到 `:layout vertical`，
  `::排序` 找到 `:table-sort`，`::lyt` 找到 `:layout`。

  這一行**開着輸入法**（單按 Shift 切中文，跟 `/` 一樣），因為它本來就是給中文問句用
  的。說明本來就寫了繁、簡、英三份，**三份一起找，只顯示你在用的那一份**——繁體版上
  打「竖排」也找得到。打不全也行：字母順序對上就算（`tbsort` → `table sort`），手滑
  成 `laoyut` 也還在。

  **`⇥` 不執行任何東西**，它把整條命令寫回 `:` 那一行，你自己按 Enter。所以 Enter 跑
  的永遠是你看得見的那一行，不是它猜的東西——`:q!` 是不能撤銷的。`↑` `↓` 挑，退格退空
  了回 `:`，`Esc` 回正文。

  每條命令還可以在 `messages.toml` 裏寫一行 `find = "直排 縱書 tategaki columns"`：
  搜得到，但不顯示。說明可以寫得短，而「同一件事的另外四種說法」照樣找得着。

- **文中的一段也可以是表格**（#216）。整個檔案不是表，裏面那幾行是：一張碼表貼進了章
  節，`dict.yaml` 的正文在 `---` 前言底下，LaTeX 的 `tabular`。把光標放進那幾行按
  `:table`，它就是格子；出來的時候檔案一個字節都没動過。

  站在哪個分隔符上就按哪個分（一行裏跳格和逗號都有的時候，這就是你說「這一個」的辦
  法）；選中幾行也行；都没說就按跳格、逗號、分號、`&` 的順序試。往上下走到不含那個分
  隔符的行為止——空行是一個界，`## 第三章` 也是一個界。進去之前先對一遍欄數，對不齊就
  不進去：寧可說不，也不要在別人的稿子上畫一張歪的格子。

  **它只讀不改寫**：走格、`t g`、`t /` `t ?`、`t y` `t p` 照常（`t p` 只寫到區塊最後
  一行），會重排整行的那些一律不做。真要整理它，`:table-pipe` 或 `:table-csv` 把它變
  成表格。

- **版本號說得出「我跑的是哪一份」。** `yumete --version` 現在答
  `0.1.0-dev.20260905110744+bbc1485.dirty`——版本、編的時間、編自哪個提交，以及那時候
  工作區有没有没提交的改動。同一行也印在每一張圖的最下面（`--shot`、`--html`、`:shot`
  都是），畫在頁面外面，所以一張貼進報告的圖自己說得出它是哪一版畫的。

- **編輯器說的每一句話都可以自己改了**（#151）。`crates/yumete-core/messages.toml`
  一條消息一段：上面一行 `#` 說明它在什麼時候、什麼條件下出現，`key` 是那個條件的
  英文名（`readonly.refused`、`reload.refused-dirty`），下面 `zht` `zhs` `en` 三行
  是話本身。**改哪一行都立刻生效，不必動代碼。**

  從前中文句子本身就是鍵，所以在這個檔裏改中文是**没有用的**——螢幕讀的是代碼裏那
  一份；而每改一個字，配的英文就悄悄失效。現在會變的是話，不變的是鍵。

  `[editor] language` 也多了一檔：`"zh"`（繁體，預設）、`"zhs"`（简体）、`"en"`。
  简体那一份是機器轉的，等着一條一條讀過去——简体不只是換字，有時候是換詞。

- **`:readonly`——鎖住一份不許改**（#213）。`:readonly on` 之後這一份就是只讀的，
  狀態欄上掛着 `[只讀]`；Insert 模式連進都不進去，`d`、`o`、`p` 一概不動它，`u` 也不
  行——往回也是動。`:readonly off` 解開。`yumete -R 檔案`（`--readonly`）鎖住**整個
  這一次**，包括後來 `:open` 打開的。

  **磁盤說只讀的檔案，現在開的時候就知道了。** 以前 `chmod 444` 的檔案照樣讓你打，
  一直打到 `:w` 纔說不行——那時候一下午已經過去了。

- **`:reload`——檔案在外面被改了，把它讀回來**（#214）。`:reload` 重讀；你這裏有没存
  的改動它會攔下來，`:reload!` 纔是「丟掉我的」。`:reload-auto on` 讓它自己讀：檔案
  在外面變了、而你這裏乾淨，就直接讀進來；**你這裏有改動的時候它不動手**，只提醒一
  次——合併不是編輯器該替你做的決定。

  `:e!` 和 `:o!` **退場**，不留別名也不留提示。`open!` 讀起來像「打開，但是更用力」，
  而它真做的事是把你這一下午扔掉。

- **候選框可以收起來了：`:yume-panel bare`**（#211）——首選**直接寫在句子裏**，光標
  停在它末尾，已打的編碼在光標下面那一行。一張候選框都不畫。要挑的時候 `Tab` 召出
  完整的候選框，管這一個詞，詞上了屏它就跟着走。

  九成的按鍵都是取首選，為了它蓋掉九行稿子並不划算——而宇夢自己的輸入法面板已經有一
  張完整的候選框了，寫小說的這張紙上不需要第二張。畫進正文的那幾個字**不在檔案裏**，
  但它們**在頁面上**：光標、`j`、滑鼠、折行、禁則算的是同一頁，所以後面的字不會被擠
  到看不見的地方去。配置檔是 `[panel] display`；`/` 搜索照舊有候選框——它在狀態欄上
  組字，那裏没有正文可以畫。

- **每一張 `|` 表格，在頁面上都是齊的**（#212）——不只是光標所在的那一張，也**不動檔案**。
  `t f` 把表格排齊、寫進原文，那是給 GitHub 和別的編輯器看的，對；可是所見即所得把
  `` ` `` 和 `**` 藏起來之後，每一行少掉的格數都不一樣，**同一份原文不可能在兩邊同時是
  齊的**。所以齊不齊這件事改在頁面上算：每一幀量一次，補出來的空格是虛擬文字（#210），
  一個字節都不會進到檔案裏。

  量的是兩根 `|` 之間**整格的寬度**（不是去掉空格之後的內容），所以你自己敲的空格照舊
  算數；每一行都對欄寬有一票，`|---|` 那一行也算——虛擬文字只能加，不能減。`---` 是畫
  出來的，補的是 `-`；`:---:` 的冒號一個都不會被蓋掉。`:render off` 之下不補——那時候
  頁面就是檔案；直排也不補。

- **Windows 上能用了**（#219）——本來也能編出 `.exe`，但那個 `.exe` 上有四件事是錯的，
  而且編譯器一個字都不會說：設定與資料落在**跟着工作目錄跑**的相對路徑上、
  「寫入按身份認」在没有 inode 的地方悄悄失效、`:sh` 和 `:!` 去找 `/bin/sh`、
  一個字幾格問不出來（於是 `——` 一行差十格）。現在：
  - 設定和資料都在 `%APPDATA%\yumete`——**同一個目錄**，`config.toml` 在根上，
    `data\` 和 `schemes\` 在旁邊，跟宇浩自己的 `%APPDATA%\Yume\` 一個形狀。
    `XDG_CONFIG_HOME`/`XDG_DATA_HOME` 在**哪個平台上都仍然優先**。
  - 同一個檔案認得出來了（`GetFileInformationByHandle`：卷序號＋檔案索引）。
  - `%ComSpec%`/`cmd.exe` 加 `/C`；`~` 在配置裏和在命令行裏是同一個家。
  - `ambiguous_width = "auto"` 那邊走的是控制台 API 而不是回覆，比 Unix 那條還準。
  - **會去找宇浩自己裝的碼表了**——`%APPDATA%\Yume\data\compiled` 那一套，
    覆蓋層在前。已經在打卿雲的機器不必再編一次。碼表攤平在一個資料夾裏也認。
  - `[ime] data_dirs` ——資料在哪，自己說了算，哪個平台都能寫。
  - `scripts/build.sh` 就是 Windows 的構建腳本，用 Git Bash 跑。
    不另寫一份 PowerShell：那份檔案清單必須跟 `data_manifest` 一致，
    抄第二份就是第二個會忘記更新的地方。
  - 「碼表没有裝」現在會把**該放進哪個目錄**寫出來。

- **`:yume-commit delayed|unique|fluency`**（#209）——**上屏方式**：碼打完了什麼時候
  上屏。`delayed` 延遲（頂字，出廠）、`unique` 唯一（也可以寫 `auto`）、`fluency` 整句。
  三個名字是 yume 自己的，合成也在 yume 的核心裏，所以這裏選的那一個在輸入法自己的面板
  裏是同一件事。換方案不會丟；拼音没有碼表可以逐段查，永遠是整句，命令會直接說出來。
  配置檔是 `[ime] commit`，不寫就交給輸入法按方案定。
  **`:yume c` 現在不明確了**——`chaifen` 和 `commit` 都以 `c` 起頭，寫 `ch` 或 `co`。
- **`:word`**（#202）——`words` 和 `segment`本來是同一個問題的兩個名字：
  詞在哪裏斷。現在一條命令：`:word segment on|off`、`:word-show`、
  `:word-list reload|edit|global`、`:word-level less|more|full`。
  `level` 兩本詞典都管得着——內置那本調門檻，宇浩的語言模型調每個詞的獎勵
  （+2.0 / 0 / −1.5 nats，量出來的）。設定裏的 `segmentation_threshold` 換成
  `word_level`（寫了舊的會被指出來，不是悄悄忽略）。
- **十套皮膚**（#203）——藍曬、琥珀、莫高、莫蘭迪、夜螢、明度階、陶窯、靛橘，
  加上原有的墨香和黑白。命令不能打中文，所以名字是英文（`ink`、`bw`、`cyan`…），
  拼音是別名（`moxiang`、`heibai`），中文名寫在註釋裏。每一套就是八個色號。
- **`--shot --html`**（#204）——同一幀，帶顏色，給要**看**主題的審查用。
- **側欄可以翻頁**（#205）——`J` `K` 一次十二行，`g` `G` 到頭到尾。
  大綱也學會了把**目錄**扔掉：底下不到三行正文的標題、和上一條重名的標題，
  都是目錄行不是章節——資治通鑑 862 → 295，紅樓夢 240 → 121。

- **`:help`**（#167）——鍵和命令，開成一份可以讀、可以搜的檔案，四節：
  `chinese`、`vertical`、`table`、`commands`。內容是編輯器自己報上來的，
  所以不會和實際的鍵位脫節。
- **`:tutor`**（#154）——一課。把課文抄成**你自己的一個檔案**，邊改邊學；
  `u` 是第一課，所以裏面每一個會破壞東西的鍵都可以放心按。
- **打了什麼看得見**（#193）——右下角（vi 的 `showcmd`）、光標旁邊的 HUD，
  以及按下 `g`、`t`、`m`、`空格` 之後彈出的鍵位面板。
- **`:view-typewriter`**（#166）——打字機模式：正在寫的那一行停在畫面中間，紙往上走。
- **`:view-dense off` 也給橫排了**（#181）——行與行之間留一行。竪排裏它是縱與縱之間。
- **`:markdown`**（#198）——`footnote`（號碼自己找空的，文末的註一併開好，
  光標停在註裏）、`footnote inline`、`table 3x4`。
- **`[language.…]` 設定**（#197）——每種檔案自己說要跑什麼：
  `:view-preview`、`:format`、`:run <名字>`。`tinymist` 不再寫死在程序裏。
  項目自己的設定也可以定，因為安全靠的是**怎麼跑**：不經過 shell，
  佔位符整個當成一個參數，寫壞了在載入時就指出是哪個檔案的哪一條。
- **表格**：表頭上面一行**欄號**（#184）、`t20-20g` **跳到某一格**（#185）、
  `:table-sort 1 a 2 d` **多欄排序**（#183，`t1a2d8as` 是鍵盤上的同一件事）、
  詳情欄**列出每一欄**並帶欄號（#186）、詳情欄可開可關可調寬、跟着光標捲動（#187）。
- **預覽伺服器是活的**（#192）——地址記得住（再按 `:view-preview` 是報地址、
  重開瀏覽器，不是重新編譯整本書）、狀態列有 `[preview]` 標記、
  上次崩潰留下的伺服器下次啟動時會被認領並停掉。

- **`yumete -n` 從空白開始**（#267）。不帶檔名的 `yumete` 照舊接着上次——那是說好的
  ——但從前没有辦法說「這次不要」。`-n`（`--new`）跳過那一步，開一個空 buffer。

- **`t H`：第一行是欄名，還是跟別的行一樣是資料**（#217）。一張碼表没有表頭，第一行
  就是第一條碼；而 markdown 表有表頭。從前只能猜，猜錯了整張表往上錯一行。`t H` 一按
  就換（`:table-header on`/`off` 是同一件事），欄名没有的時候按 `1` `2` `3` 叫。
  markdown 表與文中的一段不歸它管——那兩種的表頭是分隔線說了算的。

- **markdown 表格有自己的底色了**（#270）。代碼塊、引文、`:::` 塊本來就有一層淡底，
  只有表格没有，於是章節裏的一張表看起來像「碰巧有幾根豎線的散文」。現在同一層底色，
  一眼看得出哪幾行屬於這張表。`:render off` 之下照舊什麼都不畫。

- **`:` 命令面板有邊框和名字了**（#273）。它和快捷鍵提示面板開在同一個角上、隔一個
  按鍵，從前一個有圈一個没有。現在同一圈同一個圓角（`[panel] rounded`），左上角寫
  「命令」；`空格 f` 那幾個選擇器同理，名字從頁腳搬到了框上。

- **`/` 一按就先寫上次找的那個**（#274）。灰色的，`Enter` 就是再找一次它，直接打字
  就是找新的。`Enter` 本來就是這個行為，只是從前不說。

- **`t e`：這張表的規格開在另一半**（#218）。整份檔案是一張表的時候，`t e`（或
  `:table-schema`）把說明它的那份 `.toml` 開在另一個工作區——没有的話，先在資料旁邊
  的 `.yumete/tables/` 裏寫一份出來。**寫出來的那份說的就是眼下看到的樣子**：分隔符
  是它猜到的那個，`t H` 說過的「第一行是資料」也在裏面，欄名照首行。所以開了它讀回
  去，一格都不會變；接下來改的每一項，改的都是眼前看得見的東西。鍵還在表格這一半，
  `空格 w` 過去改。

- **`:table-new 3 4`：寫一張空表，直接就能打**（#276）。三行四欄——**首行是欄名**，
  下面那條 `| --- |` 是標點不是一行，所以「三行」數的是你看得見的三行。上下各留一個
  空行（`|` 行黏在段落上，Markdown 就不認它是表格了），光標停在第一個欄名裏、已經是
  編輯模式，⇥ 走下一格。不寫數字是 3×3。
  **舊的 `:markdown table 3x4` 退場，不留別名**：那個拼法是「欄 × 行」而且行不算表頭，
  跟這裏正好反着；一件事只留一個拼法。

### 這一輪修好的 · Fixed, the fourth night

- **`:diff` 現在是紅刪綠增，不再讓人數括號。** 從前那份清單寫成 wdiff 的記法
  （`[-很早-]{+極早+}`），中文裏符號密度太高，「有些難懂」。現在去掉的那一段畫成
  **紅底**、加上的畫成**綠底**，四個記號從頁面上撤下來——文件裏還是那四個記號，
  複製走、用 `/` 搜都看得到，它們只是不上屏幕。`⏎`（換行加了或少了）照畫，也帶顏色：
  看不見的變動正是最需要畫出來的那一種。

- **自動認詞裝上的詞活不過一個按鍵。** 每個掃描線程送**兩次**——答案，以及線程結束時
  補的那條空的。主迴圈一輪收一條，於是那條空的在下一個按鍵到達，把剛裝進去的兩百個詞
  全清了。`yume.md` 裏的「宇夢」掃多少遍都不著色，就是這一條。

- **淺色頁上找不到光標。** 光標是終端自己畫的，顏色來自讀者的終端配置，它不知道頁面
  翻成了淺色——深色配置下就是一個白方塊落在米色紙上。現在頁面把自己的墨和紙都告訴
  終端（OSC 10/11/12），所以光標看得見，**光標底下那個字也看得見**（終端算那個字
  用的是它自己的背景色，不是格子的）。退出時三個都還原。

- **状態欄的座標說全了，而且說的是中文。** 横排是「行 23, 列 11, 字 6」——列是半角
  格數，字是字符數，中文頁面上這兩個不一樣；竪排是「縱 23, 橫 11, 字 6」，就是同樣
  三個數轉了個身（縱＝横排的行，橫＝横排的列，用縱橫是爲了不和行列混淆）。從前橫排
  那一句是寫死的英文 `Ln 1, Col 1`，`--lang` 也換不掉。窄屏上「字」先讓位，好讓
  光標那個字的碼位讀得出來。

- **`/` 的提示行寫「搜索:」了**（`?` 是「倒搜:」，英文 `search:`/`rsearch:`），
  照 Helix 的樣子——一個孤零零的 `/` 說的話配不上它佔的那一行。

- **正文頁上的表格不再自己彈出詳情欄。** `t f` 從前會彈，而那塊面板佔掉五分之一的
  寬度，一出現，表格上下的段落**當場重排**——往下滾過一張表，整頁跳一下。現在
  `t o`/`t b`/`t f` 一律不自己開，要看按 `t i`；只有 `t t`（窗口整個交給表）還自己
  開，那裏没有正文要顧。

- **表格狀態欄上的「· 字」去掉了。** 它和下面一行的 `T` 說的是同一件事。`T` 現在寫
  「按格移動」/「按字移動」——按下去會變成哪樣，它自己說。

- **提示行右端有了落款。** `宇夢編輯器`（英文 `Yumete`），用行號那一檔的淡色，
  擠不出兩格空隙就不畫——它讓位給提示，不是反過來。

### 再修好的 · Fixed, the third night

- **`h` `l` 過不了行尾。**（2026-09-08：「无法通过左右 h l 按键从一行末尾到另一行
  開頭。表格、正文都不行。」）一行不是一堵牆：`l` 走出一行的末尾就是下一行的開頭，`h`
  照樣走得回來，左右方向鍵（包括插入模式裏的）跟着。行內那一對還在，量一行有多長、一
  格到哪裏爲止用的是它——但**讀者按的鍵不是量尺**。表格行上 `h` `l` 照舊走格子。

- **正文裏的 `d` 刪不掉換行，說的是「格與格之間的分隔符刪不掉」。** 一份 `.md` 只要裏
  面有一張表，打開時就會替它掛上一份表格視圖，好讓那幾欄一開頁就是齊的；而「什麼不許
  剪」那一半的閘只問了「這份視圖在不在」，於是**整本書每一段的行尾**都被當成格與格之
  間。現在它問的是這一刀有没有真的伸進格子裏——**格子只管它自己佔的那幾行**，跟鍵位那
  一半（`table_here()`）和插入那一半本來就守的是同一條法。

- **摺起來的表格，一按 `i` 整張表右移一格。**（#283）攤開那一格不撐寬自己那一欄，是靠
  告訴排版「這一行真正藏起來的是哪幾段」；可算寬度的時候**没有把摺痕那個記號算進去**，
  而摺痕是佔一格的。於是光標那一格明明没摺、明明在別的欄，隔壁那些摺着的行還是各多出
  一個空格——一按 `i`，牆就整片挪。現在記號是**按頁面真的畫了幾個**來算的。

### 又修好的 · Fixed, the second night

- **摺起來的表格，光標一動就卡。**（#283）2026-09-07：「不是说撑开的时候卡，而是
  不撑开的单元格也卡。」量出來是每按一鍵 **15.4 毫秒**，而且**哪一欄都一樣**——在兩個字
  寬的 `#` 欄裏走，跟在兩百格的備註欄裏走，一樣慢。根子不在攤開，在**光標進了排版的快
  取鑰匙**：只要摺疊開着，動一下光標就把整張表的排版丟掉重算（286 行：8 毫秒量隱藏、3
  毫秒算摺痕、3.4 毫秒排欄寬）。摺疊之前這個坑填過一次，摺疊落地時又踩了回去。
  現在**走過去不再攤開**——要讀全文開 `t i`（詳情欄會折行），要改字按 `i`，那一格纔攤開
  ——於是排版**與光標無關**，一份算好一直用，走一步只要 2.6 毫秒（同一張表在「基本」下
  是 1.9 毫秒，也就是說摺疊本身幾乎不要錢了）。攤開的那一格也不再把整欄撐寬：它從自己
  那道牆往右頂出去，別的行一格不動，牆和兩邊的空格照畫，邊界看得見。

- **`t1g` 跑到整份稿子的第一行去了。**（#283）「markdown 表格中按 t1g，会跑到整
  个文档的第一行而不是表格的第一行。」它拿的是**檔案**的行數去夾，於是一個表格的鍵能
  把光標帶到三屏以外的段落裏。現在夾在**這張表**裏：正文中數字仍是行號槽裏那個數（`t238g`
  就是第 238 行），小於表首或大於表尾就落在表的第一條/最後一條；全窗表格裏行號槽畫的是
  這張表自己的條號，`t1g` 就是第一條。

- **裝了 yume 的 Mac，`:yume-installed` 一個方案都找不到。**（#169）「我安装了 yume 并且有五个方案，但是 :yume-installed 没有办法检测到他们。」找碼表的那份清單只有
  Windows 一支和 XDG 一支，**macOS 掉進了 XDG 那一支**——而 `~/.local/share/yume/` 不是
  Mac 上任何東西的家。macOS 的 yume 是一個輸入法 App（`~/Library/Input Methods/Yume.app`
  或 `/Library/…`），編出來的碼表與使用者裝的方案在 `~/Library/Application Support/Yume/`。
  這五個地方按 yume 自己的順序加進去了（重編過的覆蓋目錄最前，App 內置的最後），bundle
  裏的 `Contents/Resources` 就當一個普通資料目錄遞進去——它本來就是 `data/` 加 `schemes/`
  的擺法。實測：從前 0 個方案、靈明不可用；現在 5 個方案、可用。

- **「畫成表格」（`t b`）現在你叫它摺它就摺。**（#283）2026-09-07：「虽然 tb 在默认
  状态下不折叠，但能不能在按下 tw 之后折叠？」能。「基本不藏、不摺、不替換」那條法管的是
  **那一級自己會不會動手**，不是「你能不能叫它動手」——`t w` 是你按的，而且它一個字都不
  往級別裏寫，鏈條没斷。摺要有東西可以拿來量，而基本這一級和「完整」一樣把欄排齊了，所以
  量得了。真正没得摺的只有**源碼**（照原樣畫，没有一欄是排齊的），`t w` 在那裏改口說
  「先 tb 或 tf」，不再說「先 tf」。**你按過的那一次算數**：在基本裏攤開了，走到完整還是
  攤開的；没按過就照那個地方的規矩——完整摺、基本不摺、全窗照它自己那個寬度。

- **全窗表格（`t t`）裏，長格子的後半截讀不到——一個字都讀不到。**（#283）2026-09-07：「tw 功能无法在 tt 模式下使用，导致所有的长单元格都是保持折叠状态且没有
  折叠符号，光标进入该单元格后不会自动展开……进入 insert 模式后，也无法导航到被折叠的
  部分。」三件事湊在一起就是「永遠讀不到」：全窗那張格子有它自己的 32 格上限，寫死在
  渲染器裏，`t w` 按下去只答一句拒絕；切斷的地方不畫記號，所以連「後面還有」都不
  知道；而光標站進去也不展開，Insert 也走不過去。現在三件都改了：**`t w` 在全窗裏跟
  在 `t f` 裏一樣算數**（全窗不是一個「級」，它是另一個問題，所以那句拒絕在這裏
  没有意義），攤開之後每一欄畫到它自己那麼寬、最寬一個窗口；**切斷的地方立一個 `>`**，
  和正文裏摺起來用的是同一個記號；**光標所在的那一格拿窗口寬來量**，摺着也整格畫出來
  ——正文裏「站着的那一格永遠不摺」的同一條規矩，搬到格線上。

- **詳情欄（`t i`）把太長的欄位切在自己的邊上。**（#283）「信息面板也没有换行
  功能来显示这个单元格的全部信息。」摺起來的那一格，本來就是叫人來這裏讀全的——面板
  自己再切一次，那就哪裏都讀不到了。現在欄位值**折行**，用的是頁面自己那套折行規矩
  （禁則照樣管），續行縮在欄位值那一格起；面板捲動也改成按**畫出來的行**數，所以光標
  所在的那一欄連同它折出來的每一行都留在面板上，不會只露出第一行。

- **格線最右那一欄，尺子和名字比它的內容早停一欄。**（#283）欄號那一行和欄名那一行
  問的是「整欄放得下嗎」，內容那幾行問的是「這一欄的起點還在窗裏嗎」——兩個問題，於是
  最後那一欄常常**內容畫得好好的，頭上既没有名字也没有號**。從前很少撞見，32 格上限
  把大多數欄壓進了窗裏；`t w` 攤開之後它成了常態，而中招的正是讀者剛剛叫它攤開的那一
  欄。現在三行同一個停法。欄號仍舊右對齊到欄尾，欄尾出了窗就貼着窗邊畫——號碼落在窗
  外，等於没有號碼。

- **摺疊記號 `>` 改成金的、加粗的，不再讀成你自己打的那個 `>`。**（#283）「折叠标志要不要加个下划线背景色什么的突出一下避免用户当作它是个普通的 `>`。」記號
  本身換不掉——Unicode 的省略號（`…`、`⋯`、`‥`）全是東亞**歧義寬度**，而表格正是編輯器
  的寬度和終端機的寬度必須逐格對上的地方：一個記號兩種量法，它後面每一欄都會錯一格。
  所以分別做在**墨色**上。從前正文頁上它是「批注」那一級的灰，格線上是**傢俱**那一級的
  灰（行號、格線、邊框），兩處都比它緊挨着的那行字還淡；整頁本來就是一串灰，灰的 `>` 就是你打的 `>`。現在兩處同用**金**加**粗**——金在這套配色裏的意思正是「這不是正文」。
  用墨色而不是底色：這一頁上的**底色是讀者的筆**（選中、朱批的高亮、光標那一條），
  摺疊記號是編輯器說的話，不該借讀者的筆來說。

- **小抄整條左邊框不見了，背後的字從那條縫裏長出來。**（#286）漢字佔兩格，
  終端機從第一格畫起；第二格讀回來是空的，可它**不是空位**，是別人的身體。面板
  的左邊界是拿自己的寬度算的（`視窗寬 − 面板寬`），跟漢字的邊界毫無關係，所以
  **大約一半的視窗寬度**下它正好落在某個字的右半格上——那一整欄的 `╭`、`│`、`╰`
  程式都寫了，可是渲染器**跳過寬字蓋住的格子**，一個都送不出去。`Clear` 救不了，
  肇事的那個字起點在面板**外面**。修法是定下的，也最直接：**把闖禍的那個漢字整個
  抹成空白**，那一格就空出來給邊框。漢字没法只遮一半——要麼整個在，要麼整個不在。
  按 `t` 的表格小抄、空白鍵主選單、`:` 命令選單、查找選單、檔案挑選器、側欄，
  六處走同一支 `clear_wide_left_edge`；HUD 那份「往左讓一格」的特例（#284）
  **刪掉了**，它其實也是把那個字整個蓋掉，只是順手挪了面板。70 到 110 格逐格驗過。

- **`t f` 摺起來的長格，後面還拖着一大片空白。**（#283）摺的是格子裏的**字**，
  而欄寬量的是**兩根豎槓之間**——已經在檔案裏排整齊的表（`:table-rules` 排過的、本專案
  文檔裏的每一張），每一格都拿空格填到了整欄那麼寬，於是短格照樣投 43 格的票：`>`
  停在字斷掉的地方，後面十四格空白一直排到豎槓，摺了等於没摺。現在檔案自己那份空格
  **跟着尾巴一起下頁**（走 `hidden_on_line` 那一條，寬度、折行、鼠標讀的是同一張單
  子），`>` 之後只剩一到兩格。兩條界限：**只讓到上限爲止**——放得下的表照舊一格不動，
  對齊也原樣；還有，光標**站在哪段空白上，那段就露出來**，不是整格露出來（整格的空格
  有一欄那麼寬，走一步 `l` 整欄就會鼓一下）。豎線那一行的橫槓也算空白（那是畫，不是
  字，本來就會重畫），留一根，冒號一個不動。

- **竪排根本没有那個牌子。**（#284）打了一半的命令在光標旁邊那一份，橫排上有，
  **竪排上一次都没出現過**——它找空白的辦法是「本行最後一個有字的格子之後」，那只有
  在從左往右寫的頁面上纔是空白處；竪排從右往左填，於是只要那一橫上還有任何一個字，
  這個位置就頂到右邊緣，所有候選都放不下。現在找的是**連續的空白段**，兩個方向同一個
  答案，順帶還能找到兩縱短句之間的那個縫。角也跟着改：空白在光標左邊的時候，角掛在牌
  子的右端指回來——指向反方向的角比没有角更糟。

- **`t w` 從來没有出現在任何一張 `t` 的菜單上。** 摺格子按得動、手冊上寫着、
  在哪裏都能按，可按下 `t` 之後彈出來的那張「後面能接什麼」的單子，四種情形
  一種都没列它。現在它排在 `t b`/`t f` 旁邊——它自己的源碼註釋早就說了該在那裏。

- **手冊裏還有十處寫着 `t n` 和 `t a`。** 表格操作是 `t b`、畫成表格是 `t f`，
  2026-09-06 就定了，同一頁下面那張鍵位表也早已改對——偏偏章首那張「四種看法」的表
  没動，底下四段正文也没動，而那正是讀者第一眼看的地方。

- **`:word-show` 的兩種畫法，菜單上終於有了。** 分詞著色一直有底色和字色兩種
  （`:word-show tint`/`ink`，中文寫法 `底色`/`字色`），跑得動、手冊上寫着，
  可命令表裏 `show` 後面只宣告了 `on｜off`——**菜單問「後面能接什麼」，答的是兩個，
  實際收四個**。一個能用而没人找得到的詞，等於只有寫它的人自己有。

- **配置檔裏 `[theme] name = "黑白"` 從前只換了名字。** 主題名認 `bw`、`heibai`，
  **不認漢字**，於是那一行落進「認不得就當自定義主題名」那一支：顏色還是墨香，
  頁面卻自稱黑白。十套主題的漢字名現在都認（`墨香`、`黑白`、`藍曬`、`琥珀`、
  `莫高`、`莫蘭迪`、`夜螢`、`明度階`、`陶窯`、`靛橘`，簡體同認）。
  命令行那一頭照舊只認拉丁字母——`:` 這一行本來就把輸入法擋在外面。

- **手冊裏的主題名跟菜單對齊了。** 手冊教的是 `:theme moxiang`/`heibai`，
  而 `:theme` 按 ⇥ 列出來的是 `ink`/`bw`——同一套墨兩個拼法，其中一個菜單裏
  找不到。手冊改成菜單認的那一個，拼音仍舊收。

- **`:` 的菜單認得它自己印出來的簡寫了**。`:table` 的菜單把每個詞的最短寫法
  印在括號裏——`off (of)`、`rules (r)`——命令名自己也一樣，`:tab` 就是 `:table`。
  可是打 `:tab` 再按空格，菜單整個空掉：**跑得動的寫法，菜單不認**。（`:tab rules`
  一直是能跑的。）現在菜單走的是解析器那一支：命令名、子命令、`!`，同一條規矩，
  同一個地方寫着。

- **`:view-hanging off` 從前是把標點旁置打開**。菜單上寫着 `on｜off`、提示行也
  印着，可解析那一頭根本没讀那個詞——`:view-hanging` 不論後面跟什麼都只是「反過來」，
  所以連按兩次 `:view-hanging off` 纔看得出來：第一次開，第二次關。`:yume-chaifen off`
  是同一個形狀。現在十一條給「開｜關」的命令走同一支讀法，菜單印的簡寫（`of`）
  也一樣認得；光寫 `:view-hanging`、`:view-dense`、`:readonly` 這種不帶詞的，意思照舊不變。

- **選檔案的那個框打得了中文了**。`空格 f` 找檔案、`空格 b` 換文件，開出來的
  那張清單從前只認得鍵盤直接打得出來的字母——中文稿子的檔名是《第三章》，能打的
  只有 `.md` 那三個字。現在它跟 `/` 搜索一樣：輸入法在裏面照常跑，候選面板就掛在
  查詢那一行下面。（篩選那一段本來就會算中文，是字根本没送進去。）

- **鎖住的稿子，markdown 表格鍵不再謊報成功**。`:readonly on` 之後在表格裏按
  `t r`，狀態欄說「加了一行」而表格一動不動——文字本來就是安全的（鎖住的稿子誰也
  搬不動），丟的只是實話。同一個 `t` 選單的 `.csv` 那一半一直是好好拒絕的，`.md`
  這一半不是。現在加行、刪行、加欄、刪欄、挪行、挪欄、對齊、排序、貼表，九件事
  走的是同一扇門，那扇門會說「只讀」。

- **`:rec!` 說没這個命令**。`:recover` 有，`:recover!` 有，`:rec` 有，偏偏
  `:rec!` `:recov!` `:recove!` 都說不認得——縮寫和驚嘆號各自都對，湊到一起就不對。
  （認得驚嘆號的那張表和寫出驚嘆號的那張表是兩張，`recover` 只進了一張。現在是
  一張。）

- **`:export` 問錯了東西**。它的提示寫着 `<檔名>`，而它真正先讀的是格式，於是
  照提示打 `:export 第三章.md` 得到的是「没有『第三章.md』這種格式」。現在提示按
  順序來：先 `html`/`typst`/`csv`/`tsv`，再檔名。順帶，那四個格式名從前是整個
  編輯器裏**唯一**在 `::` 裏搜不到的四個詞——你得先知道它們才找得到它們。

- **`:help chinese` 教了一條會報錯的命令**。它寫着 `:segment on`，而分詞早就併進
  `:word` 了，照着打得到「没有『segment』這個命令」。改成 `:word-show on`；README
  裏那一句也一樣。

- **一份文件裏第二張表的寬度**（#283）。編輯器記的是你**進去的那一張**表有幾欄，走到
  另一張寬窄不同的表上，凡是要數欄的都還在數上一張：`o` 開出來的新行寬度不對；`3gd`
  被夾到窄表的兩欄，去第二欄找，**還把第二欄的名字寫進答案裏**——錯得有名有姓，最難
  不信；`:!sort` 這類把整段交給外部命令再收回來的，每一行都被判「寬度不對」拒收；
  `:table-check` 更是把整份文件從頭讀到尾，每一段散文都算一行寬度不對。現在這四處問
  的都是光標腳下這張表，`:table-check` 只查你站着的那一張，分隔行（`|---|`）既不查也
  不算進行數。

- **詳情欄擺錯了邊，於是只露得出兩格**（#283）。面板是掛右邊還是鋪底下，從前看的是
  「表格有没有佔滿窗口」——所以稿子裏的表格拿到的是**腳注**那條四行高的底欄：五欄的
  行只看得見兩欄，拆分表二十八欄的行也只看得見兩欄，而且頁面上没有任何地方說還有下
  文。現在看的是**面板裏裝的是什麼**：註是一段短話，鋪底下對；一行表格是個高東西，
  寫在哪裏都是高東西，掛右邊。

- **用空格或 Tab 隔開的表格，詳情欄是空的**（#283）。那種表格（碼表、`dict.yaml` 那
  一類）的欄是猜出來的，而面板去拿欄名時把它的第一行當 markdown 表頭、照 `|` 切——切
  出一欄，於是什麼都列不出來。只有 `|` 表格纔需要回頭讀表頭。

- **系統輸入法在 Insert 模式下打不了字**（#271）。上屏出來的全是空格——那個空格是上屏
  鍵本身。啟動時開的 kitty 鍵盤協議裏有一項 `REPORT_ALL_KEYS_AS_ESCAPE_CODES`：開了
  之後文字鍵不再當文字送，改成 `CSI 鍵;修飾;文字 u`，而**文字在第三個參數裏**，
  crossterm 0.28 解析完就丟掉。ASCII 不痛不癢（鍵就是文字），系統輸入法上屏一句中文
  就只剩那一下空格。那一項撤掉了；⇧ 單擊切換中英要的另外三項照舊。

- **`t` 的提示面板列的是搬走了的鍵，而且從不列進出的路**（#272）。面板上有 `s` `S`
  `o` `O` 這些「整個檔案是一張表」纔有的鍵，而 markdown 表底下按了没反應；`t t`
  `t q`（進表格/出表格）和 `t f`（對齊）一條都不在上面。現在按你站在哪種表分開列，
  進出的那兩個鍵永遠在第一行。

- **裝了卻没用上的數據檔會說話了**（#220）。`load_data_file` 從前只答一個 `bool`，
  於是「檔案不在」和「檔案在，而核心不收」是同一個答案——而核心其實一直有理由可給。
  `.ydiv` 的魔數 2026-09-04 從 `YDV20260828` 換成 `YDV20260904`，舊的數據目錄從那天
  起**一聲不響地**丟掉全部拆分注解：檔案都在，注解没了，哪裏都不說為什麼。現在
  `:yume` 會把話說完：「`data/chaifen.ydiv` 核心不認：bad division magic（期望
  YDV20260904，檔頭是 YDV20260828）」。**没裝的檔不算**——一半的清單本來就是可選的，
  真列出來反而把要緊的那一行埋了。

  順帶兩件：**同一個檔不再裝兩遍**（出廠清單的兩半在讀音表上是重疊的，那是 13 MB
  解析兩次換來同一張表），以及**字根表壞了不再連累拆分表**——一條清單項是兩個檔，
  第二個没讀成，第一個照樣進引擎：拆分・讀音・字集都在它上面，只有編碼在字根表上。

- **`:view-wrap off` 之下頁面會跟着光標往右走了**（#221）。從前不折行的長段落只畫得出
  螢幕那麼寬的開頭一截：`gl` 走到行尾，光標出了右邊界，它落在的那些字**一次都没有
  畫出來過**。現在窗口跟着光標橫向移動——一次只挪它差的那一格，不是整屏跳，所以沿
  着一行長句一個字一個字走的時候頁面不會從眼底下抽走。行號欄不動（它是家具不是正
  文），被切在中間的漢字畫成空白而不是半個字，滑鼠點擊也照同一個數算。豎排與表格
  本來就是兩軸的，不受影響。

- **`:view-wrap off` 在竪排下會說「這一項只管橫排」了。** 一縱斷在窗高上，開關折行竪排根本
  没有東西可關；從前它照收不誤，回一句「長段落跑出右邊」——竪排没有那條右邊。
  （`:view-wrap 40` 兩邊都算數：橫排是行寬，竪排是一縱四十字，那個没變。）

- **`t f` 對齊寬表格。** 本來有一道 32 格的上限：比它寬的格子照樣整格寫出來，
  但**別的行就不再補到它那麼寬**，於是那一欄的右豎線各自為政——手冊裏那張表
  第二欄有 60/76/100/115/134 格五種寬度，右邊看着就是一排參差的 `|`。
  上限去掉了：一欄補到自己最寬那一格為止，豎線永遠齊，代價是寬表格會超出頁面，
  往右捲就是。
  （算的仍舊是**原始碼**的寬度，所以 GitHub、別的編輯器、`less` 看見的都是齊的；
  所見即所得把 `` ` `` 和 `**` 藏起來之後螢幕上還差幾格，那一半歸 #212。）

- **分詞的底色和 `==高亮==` 分不出來**（#208）——兩個都是朱，一個洗到 78%，
  一個 91%，相差 1.23:1，等於没有分別。現在詞的底色是階梯上一格中性的灰
  （WORD 962），高亮是金、洗到一個對比度目標為止。階梯安靜的那一頭也跟着重排：
  SELECTION 700、HEAD 815，是搜出來的——莫蘭迪（對比最低的那一套）選中之後
  正文仍然有 4.5:1。
- **HUD 挑有地方的那一行**（#207）——光標在最後一行時它本來無處可去；
  現在先看下面一行，没有就看上面一行，和命令面板一樣。

- **没裝宇浩資料的機器上，`w` `b` `e` 在繁體上一個字一個字挪**——**編進二進制的
  那份**後備詞表只有簡體，抬頭、已經、時候、什麼都不在裏面。裝了資料的機器用的是
  宇浩自己的語言模型（`lang.ywl`，繁簡混合，一百多萬條），它一直都認繁體——
  現在有一個對着真資料跑的測試把這件事釘住。後備詞表也補齊了兩種字，
  外加小說真正在用的敘述語（說道、笑道、卻說、只見、姑娘、丫頭……，
  按九部語料的實際詞頻換算）。
- **`)` `}` 會多吃下一句的第一個字**——往前走的動作要停在下一個東西**前面**一個字，
  `w` 一直是這樣，這兩個不是，所以 `)d` 悄悄改壞了下一句。
- **`1G` 去了最後一行**；**`3gd` 收下了那個 3 然後不用**。
- **按字走的時候 `t` 按不出來**——課文正是在那裏叫你按 `t/`；
  **`t S` 把分隔檔正着排**，跟按鍵反着來；`t` 的選單和提示補上了 `/ ? g s S`。
- **什麼都没做就什麼都不說**：暫存器空的 `p`、`R`、没錄過的 `Q`。
  退場的 `Enter` 和 `*` 也會說現在該按哪個——按它的人不是從 vi 來的，是從上週來的。
- **`C-Space` 根本没接**。課文第一件事就是叫你按它，`:help` 也寫着，
  而它一路掉到編輯器裏，没有人綁過。
- **純文字的小說没有大綱**——資治通鑑七百卷，一個 `#` 都没有。
  現在「第四百一十二卷」這種行也算標題（只在找不到 markup 標題時才找），
  `:toc` 開的是大綱欄，不是把七百條擠進狀態列。
- **排版**：長數字不再兩個兩個湊——「2026」變成「20」「26」是兩個數字，
  現在一格一個字往下排；同一行的第二個注音不再被丟掉；
  詞的注音**居中**對着詞（JLREQ §3.3.6），橫排竪排都是。
- **一個字幾格，兩處說法不一**：`yumete-cjk` 預設是寬，`main.rs` 的 auto 落到窄。
- **預覽伺服器**：不是 tinymist 的認不出來（現在記下程序名）；
  pid 檔不再跟着 symlink 走；Markdown 的 `:view-preview` 第二次不再失敗。
- **`--shot`**：把一幀畫成文字印出來就退出。`:shot` 要窗口、要桌面、要人看；
  這個在没有窗口的機器上也能用——寫報告、做審查、留一張「當時長這樣」。

### 修好的 · Fixed

- **排序之後表格不再變回原文。** `t1s` 排完，畫面直接回到源碼視圖——排序改的是
  **文字**，而它從前是把整份文件都忘掉重問一次「這是不是表格」，一份旁邊没有 schema
  的 `.csv` 於是丟掉了讀者親手給的答案。現在只忘掉跟文字有關的那幾份快取。

- **滾輪一格走多遠可以自己定了**（#222）。`[editor] wheel_step`（出廠 3），或者隨時
  `:wheel 1`；`:wheel` 單獨用是報現在是幾。橫排數行，竪排數縱。

- **鼠標快速滾動不再把終端卡死**（#268）。從前一個滾輪刻度畫一幀，而觸控板一次滑動
  送幾百個刻度：拿資治通鑑量過，3000 個刻度是 3000 幀、**59.5 MB** 的轉義序列。編輯器
  每一幀都答得很快，慢的是終端——從讀者那一側看就是整個卡住，只能關掉分頁。現在一次
  滑動只讀一次、只畫一幀，同樣 3000 個刻度是 **1.1 MB**。中途按下的鍵不會被吞掉。

- **打字提示條就近顯示**（#269）。從前的規矩是「下一行，放不下就上一行，第一個放得下
  的就是它」——它只問「有没有位置」，不問「那個位置有多遠」。於是空行上它跑到下一行的
  最右端，離光標半個屏幕；句子長了反而回到光標旁邊。現在是**就近**：光標這一行優先，
  然後下一行、上一行、下兩行、上兩行，按離光標多遠挑。角上那個符號跟着落點走
  （`─` 同一行、`╰` 在下、`╭` 在上）。它照舊不會蓋住任何字。

- **表格裏點擊落錯格**（#196）——點擊解析只有「散文」和「竪排」兩個分支，
  没有表格分支，於是偏掉左邊每一欄補的空白，看起來像亂跳。
- **一個字幾格，問終端**（#200）——`ambiguous_width = "auto"`：開機時印一個 `—`
  出去，問光標停在第幾格。算錯的後果不是難看：一行有十個 `——`，光標就飄十格。
- **`j`/`k` 用的是畫出來的欄位**——所見即所得開着時，每有一個 `**` 就偏一格；
  關掉折行還會停在一個根本没畫的星號上。
- **禁則處理問「讀者看到的字」**，橫排竪排都是；一次退一個**看得見**的字。
- **跳轉一律落在中間**（#182）——往前找和往後找落點一樣。
- **`Esc` 關掉的是預覽窗，不是這次搜索**（#201）——關了以後 `n` 走下一處，窗自己回來。
- **寫入按身份認，不按拼法認**——`:export` 不會因為路徑寫法不同而蓋掉正在編輯的稿子；
  `:w <路徑>` 是抄一份（`:write-as` 才搬家）；只讀檔案不會被靜默覆蓋。
- **表格的格數不變**這件事不再問 `:table` 開了没——`gJ`、`:replace`、`:s`、
  `:ruby-format`、注音寫入都認。
- **看表格不再重排它**——進表格模式不動檔案，`t t` 才是「對齊一下」。
- **`.` 重複的是剛才那一次改動**，不是更早的某一次。
- 竪排一段一幀只排一次（50 萬字單段的一幀從 16.9 秒到 17 微秒）；
  `block_of` 從 6.9 µs 降到 9 ns。

---

## 0.1.0 之前 · Before 0.1.0

`docs/development.md` §5.2 是完整的功能表，§「What four reviews of the code
found」以下記着每一輪審查發現了什麼、怎麼修的。
