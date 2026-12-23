---
name: tradelens-lessons
description: >-
  Lessons from bugs already fixed in TradeLens: NSH pitfalls (dialogs, owners, theme colours,
  text inputs, key bindings), typing lost when data is read again, headless tests that flake on
  CI, migrations, imports, checking on the real app, and the git/PR workflow. Load this before
  building or changing any screen, component or test in `app/`, before writing a migration or an
  import in `crates/core`, and before checking a change on the real app or pushing to a PR, even
  when the task looks small.
---

# Lessons from fixed bugs

Every item below is a bug that really happened here, with the rule that avoids it and how to check.
Read the relevant section before writing code. When you fix a bug whose lesson is not here yet, add
an item in the same shape: **Rule**, **Why** (the bug), **Check**.

## 1. NSH pitfalls

### 1.1 Never `dialog()`; use `ui::modal` or `confirm_then`
- **Rule:**
  - In-window dialogs (plan, share…) use `ui::modal`: `Modal::new(id, title, body, on_dismiss)`, then `modal::open` / `modal::close`. `modal::host()` is already mounted in `shell.rs`.
  - Confirming a destructive action uses `controls::confirm_then(owner, title, description, confirm_label, then)`, which is a system alert.
- **Why:** on Windows the native window layer of `dialog()` is broken. Confirmations auto-accepted, and modals showed only the dark scrim with no content.
- **Check:** `app/tests/no_native_dialog.rs` forbids `dialog()`.

### 1.2 Work that outlives a button runs under an owner that is not rebuilt
- **Rule:** a confirmation, background task or callback that runs after a press must run under the root owner or another stable one, not under the owner of a card or button that can be rebuilt. Take `Owner::current()` at the page root or parent component and pass it down, as `confirm_then` does.
- **Why:** "Đăng xuất OneDrive" did nothing. The cloud card rebuilt when the sign-in state changed, which cancelled the confirmation task running under its owner. `gallery` likewise runs `on_change` under the gallery's owner.
- **Check:** a test that presses the button, makes its container rebuild, then answers the question. See `a_question_outlives_the_button_that_asked_it` in `ui/controls.rs`.
- **Also:** a button inside a row of an `each` that removes its own row ends its own owner. The save it starts must run under the list's owner (`owner.run(|| on_change(list))`, as `gallery` and `checklist_editor` do). Why: the trash button of the checklist took the item off the screen, but the save's task died with the row; the item came back on the next visit. A harness whose `on_change` only sets a signal never shows it: check through the page and the database (`a_removed_checklist_item_stays_removed_on_the_next_visit`).
- **Also:** the page's own save callbacks (`PropertyEdits` of a page: `on_layout`, `on_def`) wrap their `write.run` in the page's `Owner::current()`, as `journal_form` does, so a caller running under a row or popover owner cannot lose the save. The day journal's `form_card` did not: with the delete question asked under the popover's owner, the first edit removed the row, and the deletion never reached the database. Check: `a_property_of_the_day_deleted_from_its_menu_stays_deleted_on_the_next_visit` (`app/tests/journal_screens.rs`).

### 1.3 Pass theme colours as a function or closure, never as a value
- **Rule:**
  - Write `.text_color(tokens::loss)`, `.bg(move || variant.fill())`, `.border_color(move || edge(&day))`.
  - Never `.text_color(tokens::loss())` or `.bg(theme().card)` in a builder.
  - When the colour depends on data, capture the data and pick the colour inside the closure.
- **Why:** reading `theme()` while building makes any `dynamic`, list or calendar holding the element track the theme, so switching the colour mode rebuilds the whole block. Within the same update the old component (a button, say) is also disposed before it is drawn, and NSH logs `a prop read or written after its owner was disposed` on the `nsh-engine` thread.
- **Check:**
  - `rg -n -e '\.(bg|text_color|border_color|outline_color)\([a-z_:.]+\([^)|]*\)(\.[a-z_]+)?\)' app/src` must print nothing. It found the 30 sites fixed in 130f355 and 10b731c.
  - Regression tests: `a_button_does_not_tie_the_dynamic_holding_it_to_the_theme` and `an_error_line_does_not_tie_the_dynamic_holding_it_to_the_theme`.

### 1.4 "Add" fields use `add_field`; fields that edit a value use `commit_field`
- **Rule:** a field typed into to add an item (checklist, reason, question, option) is `controls::add_field`. Enter adds, empties the field and keeps the focus; leaving the field adds too. Don't build a `text_field` next to an "Add" button.
- **Why:**
  - NSH's `text_input` defaults to `SubmitBehavior::BlurAndSubmit`, so Enter drops the focus. The checklist field also had no `on_submit`, so Enter did nothing at all.
  - A `commit_field` over an always-empty value keeps the text it just added, then adds it again when the field is left.
- **Check:** a test that types, presses Enter, types again with `press_key` without clicking the field, presses Enter, then leaves the field; each item must be added exactly once.

### 1.5 Keys that must work while typing need `When::Always`
- **Rule:** register a key that must fire with the focus in a text input (Escape closing a modal…) with `on_key_with(.., KeyOptions { when: When::Always, .. })`.
- **Why:** with `When::Auto`, NSH skips a binding for a key the focused input uses, so Escape did not close the modal.

### 1.6 Press targets only from `ui/controls`
- **Rule:** use `action`, `action_when`, `icon_action`, `link` and their siblings, with `Variant::Destructive` for deletes.
- **Why:**
  - Hand-made press targets lacked `cursor_pointer`; the user reported no hand cursor on hover.
  - One agent removed `Variant::Destructive` while another was using it.
- **Check:** before removing or changing a `pub(crate)` item in `ui/`, `rg` its uses on the integration branch.
- **Also, in a `data_table`:** the cells lie under the table's hit layer. Since NSH 0.9 (longbridge/nsh#4971, #4978) that layer shows the cursor of the innermost view under the pointer in a custom cell, up to the cell itself; rows and sort buttons keep the arrow by NSH's design. For a hand over a whole pressable row, put `cursor-pointer` in `DataTableClasses::cell` (the cell's padding counts too) and `cursor-pointer` in `sort_indicator` for the chevrons (`ui::table::classes`); never on `root`, which put the hand below the last row and over the empty slot and needed toggling when the table emptied (the 0.8 workaround). Why: the user saw no hand over the rows, the Symbol button, the boxes or the sort chevrons of Lệnh on 0.8. Check: on the real app, hover a row (padding included), a Symbol, a box and a chevron (hand), then a title, the room below the last row and an empty filter result (arrow).

### 1.7 A copied image goes through `files::copy_png` on Windows
- **Rule:** to put a picture on the clipboard, call `ui::files::copy_png` (in `blocking`) on Windows; `set_clipboard_image` is for the other platforms only.
- **Why:** NSH 0.7 on Windows writes only the registered `PNG` clipboard format. "Sao chép ảnh" said it had copied, yet pasting into Paint, Zalo or Telegram gave nothing: they read the bitmap (`CF_DIB`/`CF_DIBV5`). `arboard` writes the bitmap and the PNG together.
- **Check:** after pressing the button in the real app, `[System.Windows.Forms.Clipboard]::GetDataObject().GetFormats()` in PowerShell lists `Bitmap` and `DeviceIndependentBitmap`, and Ctrl+V in Paint shows the card.

- **Also:** each `#[cfg(target_os = ...)]` branch must pass clippy on its own. The local gate only compiles the Windows one; the non-Windows `put_on_clipboard` took an `Arc` by value it did not consume and CI failed on Linux and macOS (`needless_pass_by_value`). Give both branches the same borrowed signature and read the other branch line by line before pushing.

### 1.8 A wrapping row centres its lines with `content_center`
- **Rule:** a row with `flex_wrap()` and a fixed or minimum height also gets `.content_center()`; `items_center` alone centres items inside a line, not the lines inside the row.
- **Why:** the Phân tích tables (`ui/breakdown.rs`) packed each symbol and its figures against the rule above, with the empty part of the 40 pt row below them; the user read it as a broken symbol column.

### 1.9 Focus a field the press rebuilt through an `ElementRef`, a frame later
- **Rule:** to give the keyboard to a field of a form that a button rebuilds (a blank form for "Ghi lệnh bỏ lỡ"), point an `element_ref()` taken at the page root at the input (`controls::text_field_ref`), and in the press `spawn` a task that awaits `next_frame()` and calls `focus()`.
- **Why:** pressing "Ghi lệnh bỏ lỡ" on a form that was already blank rebuilt an identical form, so nothing seemed to happen. `auto_focus(true)` on the rebuilt input did not take the focus from the button that was pressed.

### 1.10 An editor is made again only when what it is changes
- **Rule:** a `dynamic` that builds a value editor from a row (`properties.rs`, the property list) keys on what the editor *is* (the field, its kind, its name) through a `computed`, not on the whole row. Data the editor shows that its own handlers change (a select's options) is read live inside it (`Slot::options`). A handler that changes the row reads what it needs first and writes through the list, not through state of the editor it may replace.
- **Why:** adding an option in a "Chọn nhiều" property changed its definition, the whole row was read again, and the editor (with its add field) was made again under its own Enter handler: the field lost the focus and the handler went on with the old, disposed slot.

### 1.11 A file path handed to the OS is built with `Attachment::file_in`, never `join(&a.path)`
- **Rule:** the stored `Attachment.path` is `images/<hash>.png` with `/`. Turn it into a file path with `attachment.file_in(store)`, which joins segment by segment. In tests, compare paths sent to the platform with `as_os_str()`, not `==`.
- **Why:** "Hiện trong thư mục" in the image viewer failed with "An attempt was made to reference a token that does not exist". `dir.join("images/x.png")` gave `…\attachments\images/x.png`; NSH's Windows `reveal` calls `ILCreateFromPathW`, which returns null on a mixed path, and the error read was a stale `GetLastError` (1008). `ShellExecuteW` (open) accepts it, so only reveal broke. The test passed because `Path`'s `==` reads `\` and `/` alike on Windows.
- **Check:** `rg -n 'join\(&?\w+\.path\)' app/src crates` prints nothing; `a_picture_can_be_opened_with_another_program_and_shown_in_its_folder` fails on Windows if a `join(&item.path)` comes back.
- **Also, in tests:** an expected path is built segment by segment (`files.join("terminals").join(name).join("terminal64.exe")`), never `files.join(r"terminals\name\terminal64.exe")`. Off Windows a `\` is part of a file name, not a separator, so the test passed on the developer's Windows and failed on the Linux and macOS CI (`every_account_kept_is_offered_once_with_its_server_as_stored`). Check: `rg -n 'join\(r"[^"]*\\\\' app/src crates` and look at each one an assertion compares.

### 1.12 A curve's axes fit what the trader looks at: values by `value_axis`, points one trade apart
- **Rule:** a curve's y scale gets its domain and its labels from `ui::chart::value_axis` (round ends around the values, not anchored at zero for a balance), passed to the plot's `y_scale`, the axis's `tick_values` and the grid's `y`. Points go one trade apart (`chart::TRADE_SPACING`), never by time. A point that is no state of the trading (the empty balance before an account's first deposit) is left out of the curve in `metrics::equity_curve`, not hidden by the chart.
- **Why:** on a $1,000,000 demo account funded inside the 30-day period, the curve started at the $0 before the deposit; the balance line sat flat at the top of a $0–$1,400,000 axis and the few thousand dollars it moved were invisible. Points spread by time put every trade of the last two days at the right edge, so the drawdown was one vertical drop there.
- **Check:** `a_balance_near_a_million_fills_the_plot_instead_of_starting_at_zero` (`ui/chart.rs`) and `an_account_funded_in_the_period_starts_at_its_deposit_not_at_zero` (`crates/core/tests/metrics.rs`).

### 1.13 A question is asked from the press, before anything is awaited
- **Rule:** call `confirm_then` (or `confirm`) synchronously in the press handler. What the question says comes from data the page already read (put it in the page's `query`), never from a `Store::read` or a `blocking` awaited first.
- **Why:** "Xoá tài khoản" first read how many notes would move (`Db::account_deletion`) and asked in the read's answer; in the headless harness the alert never reached `on_dialog` and nothing was deleted (not checked on the real app). Asking after an `await` of `blocking` inside one task failed the same way; asking at once from the press works. Note that `form_editor`'s "what would be lost" question asks from a `Store::read` answer too.
- **Check:** `an_account_is_deleted_with_its_trades_after_saying_yes` asserts the question's text in `on_dialog`; a handler that asserts must not run against a placeholder question, or its panic looks like "no dialog".

### 1.14 A big one-line figure shrinks to fit: `shrink_to_fit` with `number_of_lines(1)`
- **Rule:** a large money figure on one line in a box that narrows with the window (a stat tile, a bar's value) gets `.shrink_to_fit(parts::FIGURE_MIN_SCALE)` after `.number_of_lines(1)`. `whitespace_nowrap()` does not help: NSH ignores it on a text with `number_of_lines` (`no_wrap: max_lines == 0 && …`), and without the clamp the text only runs past its box. Don't put a word joiner in the figure either: tests find figures by their text (`+$80.00`).
- **Why:** the line breaker may break after the sign of `-$19,954.51` (and of `+$…`: `-`/`+` then `$`). With `number_of_lines(1)` the line kept was the sign alone: in a narrower window the Net P/L and Max drawdown tiles of Tổng quan showed just "-".
- **Check:** on the real app, narrow the window to about 1370 px wide (tiles about 160 px) and read the negative figures of Tổng quan: whole, slightly smaller.
- **Also:** this holds for every one-line figure, not only the tiles: write a money or R figure with `chips::pnl_text` / `chips::figure_text` (both shrink), or add the clamp yourself. Why: a $399,703.50 day showed `+` alone in its Lịch cell, in the week's total and in the day's trade list, on a machine whose cells were a little narrower; the tiles had been fixed, the calendar's figures had not. Check: `rg -n -A3 'tabular_nums\(\)' app/src | rg -B3 'number_of_lines\(1\)'` and each hit has `shrink_to_fit` (or is a short figure such as a lot or a time); then a day of six figures on the real app.
- **Also:** the clamp needs a width to shrink to. A figure placed with `items_end()` in a fixed-width column (the day's trade list in Lịch, the Net column of `breakdown`) is sized to its content, so the text got only its first piece and `shrink_to_fit` kept the sign, smaller. Let the figure span its column and align it with `.text_right()`. Check: the day's trade list of a $399,703.50 day on the real app reads `+$399,703.50`.
- **Also:** the same goes for a figure centred by its box (`items_center()`): drop the `items_center()`, so that the text spans the box, and centre it with `.text_center()`. Why: `+399,704` ran over both borders of its day in the small month of Tổng quan, with `shrink_to_fit` set and doing nothing. Check: `a_day_of_six_figures_stays_in_its_cell_of_the_small_month` (`app/tests/layout_in_both_languages.rs`), which asks for the width a glyph really takes (7.2 points at 12 pt): the harness's own is narrower, and there the figure fitted.

### 1.15 NSH items do not shrink: say `flex_shrink(1.0)` where `min_w(0)` should take effect
- **Rule:** NSH's default `flex_shrink` is 0 (as React Native's), unlike CSS. An item meant to narrow below its content (a chip, a text that ends in an ellipsis) needs `.flex_shrink(1.0)` as well as `.min_w(px(0.0))`, on the frame and on the text inside. A first column of a `mini_table` that holds a press target gets a minimum width (`Column::width`), never `min_w(0)` with `flex_1`. Set it on that table only, and size the other columns to what they hold, so the table still fits beside the form at the design's width: a minimum for every table pushed Playbook's "Hạng setup" out of its card and the Lệnh bỏ lỡ form under the tables at 1440 px.
- **Why:** the reason chip of Lệnh bỏ lỡ ("Chần chừ, chờ xác nhận quá lâu") ran over the "Nếu đã vào" column though `chip` had `min_w(0)`. At about 1400 px the first column of `mini_table` (flex 1, basis 0, min 0) shrank to nothing; the time button that opens a missed trade for editing ran under the Symbol cell, which took its presses ("không chọn lại để sửa được"). Where the window was narrower, the form opened under the tables, out of sight: picking a row now `reveal`s the form.
- **Check:** `a_missed_trade_is_recorded_with_its_reason` presses the time of the row and waits for "Sửa lệnh bỏ lỡ"; a press on a covered target fails with "is covered: a press there reaches …".
- **Also:** `reveal` a small element (the form's first field), not a container taller than the window: with `ScrollAlignment::Nearest` a tall form is scrolled to even when it already shows, and the page left the tiles behind on every row picked.

### 1.16 A header control whose text changes keeps one width
- **Rule:** a control in a page header whose text follows a choice (the period's date trigger: `Tuần 49 · 30–06/12` / `Tháng 11/2026`) gets a minimum width that fits its longest text (`PERIOD_TRIGGER_WIDTH` in `review.rs`; `date_trigger` returns a `View` so callers can size it).
- **Why:** "Bấm nhanh Tuần/Tháng thì view bị nhảy". The header is right-aligned: the shorter month title moved the Tuần/Tháng switch about 20 px, so the next quick press landed beside it. Headless tests do not see it; only the real app did.
- **Check:** on the real app, press Tuần, Tháng, Tuần quickly at the same point: each press switches.

### 1.17 Text in a data table's `.empty()` slot sets its own colour
- **Rule:** an element handed to a table's `.empty(...)` (and any text in `ui::parts::empty_state`) gives every text an explicit `text_color` from the theme. Don't rely on the colour the page sets above it.
- **Why:** on Lệnh, a filter that matched nothing showed "Không có lệnh nào khớp bộ lọc" in black on the dark theme, barely visible (user's screenshot, 0.3.4). The hint under it had `muted_foreground` and read fine; the title had no colour and inherited one. The table puts its empty slot in an overlay and places it again each time the rows run out; on Tổng quan, where the slot shows from the start, the inherited ink was right, so the bad case seems to be the slot placed again after rows were shown.
- **Check:** `a_filter_that_matches_nothing_says_so_in_the_ink_of_the_dark_theme` (`app/tests/trades.rs`) reads the title's colour with `span_style` against the dark `foreground` token. It passes without the fix too (headless resolves the inherited ink), so check on the real app: dark theme, Lệnh, type a search that matches nothing.

### 1.18 What the trader does to leave a page goes through `nav::leave`
- **Rule:** a press that takes the trader from a page they may have typed in to another one calls `nav::leave(move || nav::…)` (or `nav::open(route)` for a sidebar row), never `nav::go` / `nav::show_trade` directly. A page that keeps edits in signals says what happens to them while it is built: `leaving::save_first` when it can save by itself, `leaving::ask_when` for a form that may be incomplete. Only the page's own save, cancel and delete go on with the raw functions.
- **Why:** the sidebar called `nav::go`, so a journal, the answers of a review or a half-typed trade were gone at the next press of a row, without a word; only the page's own "‹ Lệnh" saved.
- **Check:** `rg -n 'nav::(go|show_trade|show_journal_day)\(' app/src` and look at each caller: can something be typed on that page? `app/tests/navigation.rs` covers each kind.

### 1.19 A shortcut is listed in Settings together with a test that presses it
- **Rule:** a line of `SHORTCUTS` (`pages/settings.rs`) and its handler (`shell.rs`, or the page) come in one change, with a test pressing the key in `app/tests/navigation.rs`. The page's shortcuts do nothing while something covers the page (`shell::page_is_covered`).
- **Why:** three of the six shortcuts Settings listed since v0.1 (J / K, Ctrl+1…5, Ctrl+Shift+S) had never been wired.

### 1.20 A `data_table` hears the right click itself
- **Rule:** the menu of a row is opened from the table's `on_context_menu` with `ui::menu::open`, not by wrapping the table in `nsh_base::context_menu()`.
- **Why:** the table's hit layer takes the click and reports the row; nothing around it hears it.

### 1.21 The theme's font tokens are lists of families
- **Rule:** compare the first family of `theme().font_mono` / `span_style().font_family` (`name().split(',').next()`), not the whole value.
- **Why:** since NSH 0.10.1 a token keeps the whole CSS list of `theme.json` (`JetBrains Mono, ui-monospace, monospace`) and the platform falls back through it; 0.10.0 kept the first name only. Three tests comparing the name failed though the figures were drawn the same.

### 1.22 A page in two columns fits the window the app opens with
- **Rule:** the page is about 979 points wide in the default 1280 window: the main column's minimum, the 24 of the gap and the side
  column's width stay below that (520 + 24 + 400). A line beside a button takes `flex_1().min_w(px(0.0))` so it wraps in its card.
- **Why:** with a minimum of 560 the side cards of Tổng kết and Nguồn dữ liệu dropped under the main ones in the window every
  trader first sees; it showed only on the real app. Once the column was narrower, the hint beside "Đăng nhập" ran out of the card.
- **Check:** `the_side_cards_stand_beside_the_main_ones_in_the_default_window` (`app/tests/form_layout.rs`), which also refuses a text
  that ends past its card.

- **Also:** a column starts from a width of its own, never from the size of what it holds: `ui::layout::columns` (short cards beside the
  main ones) or `columns_beside_table` (a breakdown table beside them), or `.flex_1().min_w(..)` with a side one of a fixed `.w(..)`. An
  item with `flex_grow` and `min_w` alone has no basis: the line breaks by the longest text inside, so where the side cards stand depends
  on the language. Why: "1/1 lệnh thắng" in the seven cells of a week pushed the side cards of Lịch P/L under the calendar at 1440 in
  Vietnamese, while "1/1 won" left them beside it; Phân tích had them beside at 1536 in Vietnamese and under in English, and Đăng nhập &
  sync under at every width. Check: `app/tests/layout_in_both_languages.rs` measures both languages at four widths; add a page there when
  a text of one language moved something. After narrowing a side column, look at its longest row too (`XAUUSD` became `XAUU…`).
- **Also:** after narrowing a main column, look at each row that ends in a link or a button, and at the page with the range "Tất cả".
  Why: "View trades" ran out of its card until the text beside it took `.flex_1().min_w(px(0.0))`, and the hours of a whole day over the
  heatmap read "2…" on the real app, while the headless engine, whose digits are narrower than Inter's, found them whole. Check: a test of
  such a label asks for the room the real font needs (`assert_hours_fit`), not only for a text that is whole.

### 1.23 A drop-down list measures its own titles
- **Rule:** the width of a `select`'s list comes from `width_of_titles` (`ui/controls.rs`), which measures the titles with
  `theme::medium_width`. Never leave it to the list, and never to `flex_auto` on the rows.
- **Why:** NSH makes the rows as they scroll into view, so they give the list no width, `w(auto())` or not (longbridge/nsh#7287; 0.7.2 and
  0.10.1 alike): with "Cao" chosen, the list was as wide as that button and "Mặc định của model" broke into four lines. An example of a
  desktop popup sets `Os::Windows` and `windowed_root`: the harness is a 390 pt phone by default, where the list is a sheet and looks right.
- **Check:** the thinking-level test of `app/tests/assistant_screens.rs` opens the list and wants its longest title on one line.

### 1.24 A label and a name in one table row are two columns
- **Rule:** a chip beside a name gets a column of its own, as wide as `chips::chip_width` of the longest label shown, and the name's column
  is the one that `grows`. A name that opens something is `controls::cell_button`, whose text stands at the cell's edge. Text that has no
  room for a column goes under the name in muted `text_xs`; never wrap the chip above the name.
- **Why:** "Lệnh nổi bật" put the chip and a padded button in one cell. In the default window the name ran over the Setup column; wrapped,
  the chip stood above it with the name pushed in by the button's padding. The user reported both.
- **Check:** `the_standout_trades_of_a_review_stand_clear_of_the_columns_beside_them` (`app/tests/form_layout.rs`).

### 1.25 A `data_table` gets columns that fit what they hold and the table's room
- **Rule:** a table takes its widths from what the rows hold and from the room `on_layout` reports (`fitted` in `ui/table.rs`, used
  by the overview's list and the trades page), not from fixed widths or `auto_fit`. A figure's width is its glyphs in `JetBrains Mono`
  (`theme::mono_width`), a symbol's is measured in its own weight (`theme::semibold_width`).
- **Why:** NSH's table only shares out room that is left; columns that ask for more than the card has run out of it. "Lệnh gần đây" asked
  for 642 points and had 578 in the default window, so Setup read "Setu". `auto_fit` measures in the table's own font (`system-ui`), not
  the cells', and only once: `XAUUSDm` read "XAUUS…" and a lot of `100.00` "100.…" at 1366 too, on the real app only. The trades page
  kept `auto_fit` and did the same: a lot of `100.00` was cut, and `+$399,703.50` was drawn smaller than the amounts around it.
  Widening Lot and Net alone is not enough: "Thời gian giữ" leaves the ten columns next to no room to spare at 1280 in Vietnamese.
- **Check:** `the_recent_trades_of_the_overview_show_every_column_and_every_figure_whole` and
  `the_trades_page_shows_every_column_and_every_large_figure_whole` (`app/tests/layout_in_both_languages.rs`); on the real app,
  trades of six figures with a suffixed symbol at 1280.

## 2. Typing lost when data is read again

- **Rule:**
  - `Store::snapshot` is a `SignalEquals::Never` signal: every database re-read announces a change, even when nothing changed. Read the part you need through `computed(...)` (a memo compared with `==`), and build elements inside `untracked`, so the field being typed in is not rebuilt.
  - Keep drafts in a local signal. A form loaded from the database takes new data only while it is not `dirty`. `commit_field` follows the read value only while the user hasn't written over it.
- **Why:** the R field in manual entry, the day journal while it autosaves, renaming checklist items and renaming options in the form editor all lost keystrokes whenever a re-read landed between keys. The same bug made tests flaky on CI.
- **Check:** add a case to `app/tests/typing_survives_reloads.rs` using `type_through_reloads`, which types in pieces and forces a re-read between them.

### 2.1 A rule about stored data is checked inside the write, not only on the snapshot
- **Rule:** a check that depends on what is stored (a name already in use, say) runs again inside the `writer().run` closure, against `db`. The check on `store.snapshot_now()` before it is only quick feedback. Return the user's message as an inner `Result` (`Ok(Err(message))`) and `flatten()` it in `done`, so it is shown as written rather than as "Không ghi được dữ liệu: …".
- **Why:** Playbook's Save checked for a duplicate name only against the snapshot. When Save was pressed before the list had been read (a loaded machine), the snapshot was empty and a second "breakout" was stored next to "Breakout". `a_second_playbook_cannot_take_a_name_in_use` failed under load on the quality gate.
- **Check:** a test that stores the conflicting row through `fixture.db()` after the page has read its list (the screen doesn't see it), then saves through the form. See `a_name_stored_after_the_list_was_read_is_still_refused`.

### 2.2 A question to the database is a `Store::read`, never a `Writer::run`
- **Rule:** a read that only informs a decision (how many values a type change would lose) goes through `store().read(op, done)`. `Writer::run` calls `data_changed()` whenever its closure succeeds, so every page reads again for nothing, and in the middle of a flow (a confirmation waiting for its answer).
- **Why:** the form editor asked "what would be lost" through `writer().run`; the changing-a-type test failed twice under load in full runs (the stored values never followed the new type) and not once in 40 runs alone. The extra re-read is the suspect; the test now also chooses the kind again until it is stored.
- **Check:** `rg -n "writer\(\)|write\.run" app/src` and look at each closure: does it store anything?

### 2.3 A detail built from a stored row follows the row; a form opens from the row as it is stored when pressed
- **Rule:**
  - A `when(cond, || untracked(|| build(current.get())))` builds its branch again only when `cond` flips, not when what it read changes. For a detail of a stored row, use `dynamic` over a `computed` of the row (a memo is compared with `==`, so a re-read that changed nothing builds nothing), and leave out of that memo what a child follows on its own (a gallery's pictures), so adding a picture does not close its viewer.
  - A button that opens a form or writes a change reads the row when it is pressed (`current.get_untracked()`), never a clone made when the row was built.
- **Why:** on Playbook, Sửa then Lưu left the old name and description on screen, and the next Sửa opened the form with the previous data. The detail was built once inside `when(current.is_some, untracked(..))`; the save closed the form before the snapshot was read again, so it was built from the old row and never again, and "Sửa" held a clone of that old row.
- **Check:** `an_edited_playbook_shows_its_new_data_at_once_and_opens_from_it` edits twice without leaving the page and asserts the detail, the form's fields and the database each time. Reverting `detail` to the `when` form makes it fail.

### 2.4 Switching what a page shows keeps the old content until the new one is read
- **Rule:** a part built from a `query_with` whose input the trader switches (a period, a month, an account) never goes back to a loading line between reads. Keep the last value read in a signal (`shown`), set it only when the read for the asked input arrives, and build the form once over it; the form lays another review into the same boxes (reset its drafts when *which* review it holds changes, follow re-reads only while not dirty) and rebuilds its rows only when what they are changes (the questions, not their count). Show the loading line only before the first read, a failed read under the content, and disable saving while the asked input is not read yet. A list built from the snapshot goes through a `computed` of the rows it shows.
- **Why:** on Tổng kết, pressing Tuần/Tháng quickly made the page jump. Each switch dropped the "Câu hỏi tổng kết" form for "Đang tải…" while the next review and template were read, then built it again: the card collapsed to one line and back, and everything under it (Lệnh nổi bật) moved up and down.
- **Check:** `switching_week_and_month_quickly_keeps_the_review_form_on_screen` (`app/tests/review_screens.rs`) watches every batch with `Headless::observe`: no "Đang tải…" text is set and the form's save button is never removed.

- **Also:** this holds for every card with something to press, not only for forms. Why: "Hàng chờ xem lại" was a `dynamic` over
  `store.snapshot()`, so each read made its buttons again, even when the queue had not changed; a press under way on "Mở" was lost and
  `the_review_queue_lists_the_trades_that_need_a_look` failed on a loaded gate (the tests of one binary share the revision, so another
  test's write makes this page read again). Check: `reading_the_data_again_leaves_the_buttons_of_the_review_queue_in_place`
  (`app/tests/review_screens.rs`) compares the button's node id before and after a read.

### 2.5 A default taken from the data follows the data until the trader picks
- **Rule:** a form's default that comes from the snapshot (the account a new trade goes to) is a `computed` over `store.snapshot()`, and an `effect` sets the field to it while the trader has not chosen; the field's own `on_change` marks it chosen. Never read it once from `snapshot_now()` while the page is built: the page can be built before the first read.
- **Why:** "Thêm lệnh" opened before the accounts were read put the empty list's fallback, the account of hand-entered trades, in the account choice, and the trade was filed there. Found as a flaky `a_price_typed_with_five_decimals…` under a loaded quality gate.
- **Check:** `a_form_opened_before_the_accounts_are_read_files_the_trade_under_the_first_one` and `an_account_the_trader_picked_stays_when_the_accounts_are_read_again` (`app/tests/trade_editing.rs`).

### 2.6 A setting that is not read yet has no control to press
- **Rule:** settings kept in a signal that starts as `None` (`Assistant::config`) show their switch only once they are read, and the function that changes them stores nothing while they are `None`. After a restore they are `None` again until the new database is read. Settings read once need this; those read again after each write (`update.rs`, the pages' `query`) put themselves right.
- **Why:** "Bật trợ lý AI" was on screen, off, before the settings were read. A press then stored `ai.on = 1`, changed nothing on screen, and the read under way left it off: the assistant looked off and came back on at the next start. It showed as one failure of `the_shortcuts_stand_on_the_right_once_the_assistant_has_its_choices` on a loaded gate, after passing many times: a test that fails once is read, not run again.
- **Check:** `the_switch_waits_for_the_settings_and_nothing_is_stored_before_they_are_read` (`app/src/pages/assistant_settings.rs`).

## 3. Headless tests

- **Waiting:**
  - nsh-testing's `wait_for` has a fixed 5 s. Anything shown after a database read is waited for with `wait_for_within(sel, WAIT)` (`WAIT` = 30 s, in `tests/support`).
  - Conditions outside the app (database, files) are waited for with `wait_until`.
  - Never with `app.wait_until(.., |_| file_or_db_check)`: nsh-testing looks at its predicate again only when the screen changes. A file going is no change on screen, so it looked once (before the removal) and waited out its 30 s. In a test of `app/src`, loop on the condition with `app.wait(100 ms)` between looks. Why: `a_terminal_forgotten_while_it_was_made_ready_is_removed_once_ready` failed on the v0.3.3 release runner and the local gate whenever the removal ended after the one look; a retry in the app (below) could not help.
  - Never `sleep` for a guessed time.
  - Why: the CI runners are slow, so tests passed locally and failed on CI.
- **Lost presses:** a page redraws once its data is read, and a press that lands then hits a control being replaced.
  - Turn tags and options on with `common::toggle_on`, which presses again when a press is lost.
  - A day of a date-and-time field (`moment_field`: Thời gian vào/ra) is picked with `pick_day`, which closes the calendar. Since NSH 0.9 the popup stays open after a pick of a new day, for the hour and minute; a press on the picked day again closes it. Why: on the macOS runner the open popup covered "Thời gian ra" and took its press ("is covered: a press there reaches `view:…`"); on Windows the field lay outside it and the press outside closed it.
  - Before pressing, wait for a data-driven element (e.g. `role:button[Sửa]`) to appear.
  - After Escape, wait for the screen to reach a known state before pressing again.
- **An answer on screen is not the end of its turn.** In the assistant's tests, wait for "Dừng" to go (`wait_until_answered`) before asking
  again or pressing "Cuộc trò chuyện mới": both do nothing while the turn is open, which lasts a moment after the last word shows. Why:
  `a_question_that_failed_is_asked_again_as_it_was` pressed the button in that moment and failed on a loaded gate ("is disabled").
- **Keyboard:** a harness that uses `press_key` must set `config.environment.os = Os::Linux`; without it `press_key` types nothing.
- **Swallowed panics:** NSH catches panics on the `nsh-engine` thread, so the test still passes.
  - After changing UI code, run `cargo test -p nsh-app-tradelens --lib -- --nocapture --test-threads=1 2>&1 | grep -c "panicked"`. It must print 0.
  - Such a panic is a real bug to find the cause of, not teardown noise.
  - To narrow it down fast, split the harness into small probe components.
- **"invalid metadata" / "can't find crate" on Windows:** read the `note:` lines before blaming the cache.
  - `os error 1455` ("The paging file is too small") means rustc ran out of virtual memory: twelve parallel jobs each linking a test binary with full debug info.
  - The cache is fine, so deleting `target` only costs a full rebuild. Build with `CARGO_BUILD_JOBS=4 cargo test --workspace --no-run` first, then run `scripts/quality.sh`, which reuses that build.
  - Also don't run `quality.sh` in the background as a turn ends. The `Stop` hook runs it at the same time over the same `target`.
- **The OS credential store is the developer's, not the test's:** `support::Fixture` sets `cloud.credentials = memory` (`CREDENTIALS_SETTING`), so sessions and secrets stay in memory. Anything new in `app/src/cloud.rs` that keeps a token goes through `Env::token_store()` / `Env::{load,save,clear}_secret`, never `KeyringStore::new()` directly.
  - Why: after the user signed in to Google in the real app, four screen tests failed ("nobody is signed in" was false). They read the real Windows Credential Manager, and a test pressing "Đăng xuất" would have deleted the user's real token.
  - Check: `credentials_kept_in_memory_never_reach_the_operating_system_store` in `cloud.rs`; with a real sign-in on the machine, `cargo test -p nsh-app-tradelens --test cloud_screens` still passes.
- **The system clipboard is the developer's too:** `support::Fixture` sets `share.clipboard = memory` (`ui::files::CLIPBOARD_SETTING`), so "Sao chép ảnh" decodes the card but writes nothing to Windows' clipboard. Anything new that writes the clipboard reads that setting first.
  - Why: during a full quality-gate run, `a_trade_is_shared_as_a_picture_that_follows_the_privacy_choice` failed with "Không ghi được ảnh vào clipboard." because another process held the clipboard. Waiting longer (2be1cc4 raised it to `WAIT`) could not help, and every run overwrote what the developer had copied.
  - Check: `copies_stay_off_the_system_clipboard_only_when_the_setting_says_memory` in `ui/files.rs`; with Paint holding the clipboard open, `cargo test -p nsh-app-tradelens --test share_screens` still passes.
- **`Screen::shows` takes a text, `Screen::matches` a selector.** `shows("role:button[Lưu]")` looks for those very characters and is
  always false, so `!shows(selector)` passes whatever is on screen. Check: `rg -n 'shows\("(role|label|text|id):' app/tests` prints
  nothing.
- **A layout test does not depend on how long the machine's paths are:** Settings and Nguồn dữ liệu show the path of the data file, which is in the temporary folder of the machine running the test. A test that compares heights on such a page takes the path's own height out first.
  - Why: `the_settings_columns_are_balanced_…` passed on Windows, where the path wraps onto two lines, and failed on the Ubuntu runner, where `/tmp/.tmp…/tradelens.db` takes one: the right column was 16 points shorter.
  - Check: on Windows, run the test again with `TMP` and `TEMP` set to a short new folder (`C:\<name>`), which gives Linux's one line.
- **A layout is measured once every part that arrives late is on screen,** not once the first of them is: wait for each text that is read off the thread before calling `layout_nodes()`.
  - Why: the same test waited for the data file's path only; under load it measured "Về TradeLens" before the line on how the build gets its updates was there, 36 points short.
  - Check: run the test file many times at once (six copies of the test binary, four times each); one run alone passes.
- **Temp dirs:** every test database lives in a `tempfile::TempDir` through `Fixture`, so it is removed afterwards. Leaked `.tmp*` folders once filled the disk.
- **Regression tests:** before trusting a new test, revert the fix, confirm the test fails, then restore the fix.
- **"Does not happen" is asserted on state, never on a short wait that times out.** Wait for something that shows the work which would have done it has run, then assert the thing is absent.
  - Why: "an account signed out of does not connect at the next start" was `wait_until(.., 3 s)` expected to time out; a build that connected it after 4 s passed on a slow CI.
  - Check: `a_saved_account_connects_by_itself_…` keeps a second account signed in to, waits for its card to say "Đã kết nối" (the start connects the kept accounts in one go), then asserts the other has no card.

### 3.1 A loopback HTTP listener reads the whole request head, then closes gracefully
- **Rule:** a hand-made listener (the OAuth redirect in `crates/cloud/src/auth.rs`) reads until the blank line (`\r\n\r\n`), with the total time and size bounded, before it replies. After writing it calls `shutdown(Shutdown::Write)` and drains the input for a moment before the stream is dropped. Never reply after reading only the request line.
- **Why:** closing a socket that still holds unread input makes the OS send RST instead of FIN. On macOS CI the reset beat the reply, so the client got `ConnectionReset` on its first request and the sign-in test timed out; a real browser could likewise miss the "Đăng nhập thành công" page.
- **Check:** the test client sends the request line, pauses, sends the headers, pauses, and only then reads the reply (`visit` in `crates/cloud/tests/cloud/auth.rs`). Reverting the fix makes it fail every time, on Windows too.

## 4. `crates/core`: data and migrations

- **Migrations** change structure only; they never guess what old data means.
  - Example: don't infer "date-only trade" from a 00:00 time. Migration 0013 did that and was removed.
  - To mark missing data, record it at import time, like the `gaps` column (0012).
- **A trade typed by hand keeps what is known of each end by itself.** The missing price of the exit says nothing of the entry's:
  read a price with `price > 0`, the volume and the money by the `Gaps` of the deal they come from, never by the trade's union
  of gaps. Why: closing a trade without its exit price, then editing it, wrote its entry price as unknown. Check:
  `crates/core/tests/assistant.rs` and `owned_trades.rs`.
- **The number of a hand-entered trade is never given twice.** `new_tickets` (`db/manual.rs`) makes it from the time and chance,
  below every number in use and never one with a tombstone. Why: "the lowest minus one" gave a new trade the number of a deleted
  one, and two devices apart gave the same number to two trades; sync then made one trade of the halves of both. Check:
  `trades_typed_on_two_devices_apart_are_two_trades`.
- **The Notion import is dynamic:**
  - Column roles are inferred from content: no column-mapping screen, no hardcoded column names.
  - It reads the `.zip` directly (`*_all.csv`; file names with broken encoding are ignored).
  - The user rejected both of the alternatives.
- **A report's layout is judged in one place, `import/table.rs`, for every format.** The HTML and
  XLSX readers only turn a file into rows of cells, and keep every cell, hidden ones included (a
  spreadsheet has no hidden cells to drop). Newer terminal builds add a Cost column to Deals (after
  Order; hidden by the HTML stylesheet, a plain column in an XLSX) and an empty `colspan="8"` cell to
  Positions. `Layout::of` tells the deal layouts (no Fee, Fee, Fee and Cost) apart by the width of a
  deal row after its type (9, 10, 11); past 10 cells the layout whose Balance column adds up wins, since
  a spreadsheet pads rows to the sheet's width (a note typed beside a report is not a Cost column).
  Positions are found by their content and do not mind the empty block.
  - **Why:** the Cost column shifted every money column by one. In the HTML, profit was read from
    Swap (0) and the deposit from Profit: Tổng quan showed 0 wins, a $200 start and −99.9%. In the
    XLSX, the commission became the fee, the profit 0 and the balance the comment: $0.18 instead of
    $19,388.82, with no error. It was first fixed twice, by dropping hidden cells in the HTML reader and
    by the Cost layout in `table.rs`; the HTML filter was then removed so the knowledge lives once. The
    fixtures, written by an older generator, had no such cell, so every test passed.
  - **Check:** `mt5_en_hedge_hidden.html` and `mt5_en_hedge_cost.xlsx` (both `Build::HiddenCells`) are
    in `ALL` of `crates/core/tests/import.rs`; `reads_a_report_with_the_cost_column` and
    `a_note_beside_the_table_is_not_a_cost_column` in `table.rs`. A new column needs a fixture in every
    format the terminal writes, not only the one a trader sent. When a user's report reads wrong,
    compare its rows (`iconv -f UTF-16`) with the generator before trusting the fixtures.
- **R from the stop needs a stop that risked something.** A report gives only a position's last stop,
  often moved to break-even or into profit. `stop_r` (`model.rs`) gives no R for a stop on the winning
  side or nearer the entry than `STOP_AT_ENTRY` of the price. Why: an averaged entry 1e-14 from a
  break-even stop gave +51 108 265 454 R on average; a BTC stop 0.35 from the entry gave 461 R. Check:
  `the_r_of_a_trade_comes_from_a_stop_on_its_losing_side` (`crates/core/tests/trades.rs`).
- **A price nobody gave is stored as 0 and enters no calculation.** Ask `Trade::entry_known()` before reading `open_price` and
  `prices_known()` before reading both; R, the slippage, the realised R of the review and the digits of a symbol all do. Why: a
  EURUSD trade closed without its exit price counted 0 as the exit and showed −542.5R. Check: `no_r_is_read_from_a_price_that_is_not_known`
  (`crates/core/tests/owned_trades.rs`) and `a_price_that_is_not_known_is_not_measured_against_the_plan` (`journal.rs`).
- **A price gap is judged at the decimals it is shown with, never against `f64::EPSILON`.** An
  entry averaged over several deals (`trades.rs`: `entry_value / entry_volume`) carries rounding
  noise, and its average can be finer than the symbol's prices. Why: Chi tiết lệnh showed
  `+0.000 (trượt giá)` for a fill at the planned 3632.289. Check:
  `an_averaged_entry_that_shows_as_the_planned_price_is_no_slippage` (`ui/plan_vs_actual.rs`).
- **The legacy data folder** `%APPDATA%\default` is only copied (`core::legacy::adopt`), never modified or deleted.
- **The user's private data** (Notion export, real database) is for local checks only. Never commit it, and never copy its content into fixtures or docs.

## 5. Checking on the real app

The user is explicit: "kiểm tra = app thật" (check on the real app). Passing headless tests is not enough. Many UI bugs only show to the eye: the search box wrapping, narrow table columns, charts drawn wrong, empty modals.

1. **Build:** use a separate `CARGO_TARGET_DIR` per worktree, with `CARGO_PROFILE_DEV_DEBUG=0` and `CARGO_PROFILE_TEST_DEBUG=0`.
   - Full debug info filled the disk.
   - Cargo keeps the test programs of every past build: a day of small edits left 85 GB in `target/debug`, and the gate failed with
     "no space on device". After a long session, or before a full gate with less than 20 GB free, run
     `cargo clean -p nsh-app-tradelens -p tradelens-core -p tradelens-cloud -p tradelens-mt5 -p tradelens-update`: the dependencies stay
     built. The same goes for a worktree's own `target` once its branch is merged.
   - A target dir shared across worktrees served stale builds.
   - The app package is `nsh-app-tradelens`.
2. **Back up:** copy `%APPDATA%\vn.dat.tradelens` somewhere else before anything that writes data.
3. **Launch:** start the exe from the shell (`(exe &)`). computer-use's `open_application` starts yet another instance. Maximise by double-clicking the title bar.
   - **Never call `open_application` on the app**, even to bring it forward: it started a second instance on the user's real data folder while their own build was running on it. Bring the window forward with PowerShell `(New-Object -ComObject WScript.Shell).AppActivate(<pid>)`.
   - To check without touching the real data at all, start the exe with `APPDATA` pointing to a scratch folder (NSH takes the data folder from it), plus `TRADELENS_CLOUD=memory` (no real sign-in, secrets in memory) and `TRADELENS_MT5=memory` (the broker in memory; any login opens a sample account).
   - **Screen access to a dev build:** ask computer-use's `request_access` for `nsh-app-tradelens.exe` (the basename with `.exe`). `TradeLens` grants the user's installed release instead, and the dev build's window stays masked in every screenshot.
   - **While the installed TradeLens is running too,** the dev window (same title) stayed masked in computer-use screenshots even with `nsh-app-tradelens.exe` granted; clicks still reached it. Look through a PowerShell `CopyFromScreen` capture saved to the scratchpad instead, and bring the window forward by its handle (`Get-Process nsh-app-tradelens` → `MainWindowHandle`, `SetForegroundWindow`), since `AppActivate` by title may pick the installed app.
   - **To check something that keeps a key or a session across restarts,** start the copy with `TRADELENS_KEYRING=<a name of its own>`
     instead of `TRADELENS_CLOUD=memory`: it gets a drawer of its own in the OS credential store and neither sees nor changes
     the trader's real sign-ins. Never restart the copy while the trader is signing in in the browser: the page comes back to a
     port that only that run listens on.
   - **Computer use does not type into a password field** (the assistant's API key, the MT5 password). The trader types it, or the
     screen is checked headless with the setting `ai.url` pointing at a local server (`app/tests/assistant_screens.rs`).
4. **Compare with the design:** compare each screen with `docs/design/screens/<screen>.html` and `screenshots/<screen>.png` at full resolution, zooming into each region. Check hover, the cursor, the date-picker popup, the enlarged image viewer, and both light and dark modes.
   - **The cursor is read, not seen:** screenshots do not show it. Move the pointer with `SetCursorPos` and compare `GetCursorInfo`'s handle with `LoadCursor(IDC_HAND)` / `IDC_ARROW` (in a DPI-aware PowerShell script; screenshot coordinates times the screen's scale).
   - **Keep the window clear of the Claude app's overlay:** while computer use holds the screen, a topmost, click-through window of the Claude app (`Chrome_WidgetWin_1` "Claude", pid of `claude`) covers part of the right of the screen. It takes the pointer's moves but lets clicks through, so a maximised window showed no row hover and no hand over the right-hand columns of Lệnh (R, Setup, Nhật ký, the Net sort button) on NSH 0.8 and 0.9 alike, while presses there worked. Place the app's window left of it (`MoveWindow`) before judging hover or the cursor, and check what is under a point with `WindowFromPoint` when something looks dead.
5. **Restore:** close the app, rename the tested data folder to `.after-test-*`, and copy the backup back in place.
   - **Rule:** wait until `tasklist` no longer lists `nsh-app-tradelens.exe`, rename, then check that
     `vn.dat.tradelens` is gone before copying. Copy only to a path that does not exist (`[ ! -e dst ] && cp -rp backup dst`),
     then `diff -rq backup vn.dat.tradelens` must print nothing.
   - **Why:** right after `taskkill /F`, Windows still held the database files. Git Bash's `mv` fell back to copy and
     delete, and left the test session's `tradelens.db-wal` in `vn.dat.tradelens`. `cp -r backup vn.dat.tradelens`
     then copied the backup *into* that folder as a subfolder. The app opened on the test data (a fake feed, dark mode)
     while the report said the data was restored.
   - **Check:** after restoring, `ls -la vn.dat.tradelens` shows no subfolder named after the backup, and the diff is empty.

## 5.1 The MT5 connection (`crates/mt5`, `app/src/mt5.rs`)

- **An order the app gave up on is never sent later.** Each order carries a claim the link's thread and the asker race for (`Claim` in `link.rs`): not taken within `order_queue`, it is dropped and reported "chưa được gửi"; taken but unanswered, it is `Mt5Error::Uncertain` ("không rõ kết quả"), never a plain failure. Why: the thread reads orders only between polls, so an order sent while it logged in ran minutes later, and a second press closed twice the volume. Check: `an_order_given_up_while_the_link_logs_in_is_never_sent_later`.
- **Events are tagged with the link they come from.** Each start gets a new link id; what an older link of the account still says is ignored, and a new link starts only after the old one has stopped (`Link::stop_and_wait`), so two workers never drive one portable terminal. Why: a late `Refused`/`Connected` of the old link dropped or saved the wrong password.
- **A failed read is an error, never "nothing".** The worker raises when `positions_get()` returns `None`; read as "no positions", every open position came back as new at the next poll and put a plan prompt on screen.
- **The data folder is asked for on the UI thread only.** `Store::database_path()` (and `mt5::folder`, built on it) asks NSH for the data directory, which panics on a `blocking` thread ("no reactive runtime: signals are used on the engine thread"). Compute the path before `spawn`/`blocking` and move it in. Why: looking for the app's own Python and preparing a real (non-demo) sign-in both called it on a blocking thread; the panic was swallowed and the card stayed on "Đang kiểm tra…" forever. Headless tests never reach those paths (no Python, demo mode), so only the real app showed it. Check: start the real app with a scratch `APPDATA`, open Kết nối MT5, read the log for `panicked`.
- **Removing a portable copy is tried again while Windows holds a file of it** (`remove_copy_retrying`, 20 tries 500 ms apart): a terminal that has only now exited, or an antivirus, may hold a file for a moment, and one failed `remove_dir_all` was only logged. Check: `a_copy_held_for_a_moment_is_removed_once_it_is_let_go` (Windows only) holds a file with `share_mode(0)` for a second. Note: the release-runner failure first blamed on this was the test's wait (section 3), not a held file.
- **A real-app MT5 check with a scratch `APPDATA` has no broker list:** the copy finds no `%APPDATA%\MetaQuotes\…\servers.dat`, so a sign-in ends in "IPC timeout" (server not in the list). Copy the machine's largest `servers.dat` into the scratch copy's `config` folder before signing in; it is not a bug of the build under test.
- **MetaQuotes' installer writes outside any scratch folder.** `mt5setup.exe /auto` (build 6327) ignores `/path:` and installs into `C:\Program Files\MetaTrader 5`, elevates itself (UAC; no prompt at all where admins auto-approve, as on the developer's machine), opens the terminal (which writes `%APPDATA%\MetaQuotes` of the real user, not the app's scratch `APPDATA`) and opens an MQL5 registration page in the default browser. A scratch `APPDATA` does not contain it, so the app copies the installed folder into `mt5\metatrader` and removes MetaQuotes' copy with its own `uninstall.exe /auto` (`installer::run`). Why: probing `/path` twice put MT5 in Program Files on a machine that had none. Check: after a real-app check of "Cài MetaTrader 5 tự động", `C:\Program Files\MetaTrader 5\terminal64.exe` must be gone (MetaQuotes' uninstaller leaves only an empty `Config` folder); otherwise run that `uninstall.exe /auto` by hand. Move `%APPDATA%\MetaQuotes` aside if the machine had none before.
- **What a terminal reads is stored only under the account the link is for.** The link checks that the login a connect or a poll reports is the link's own (`AccountRef::has_login`, compared as numbers so `012345` is `12345`); otherwise it leaves the data out and reads the same terminal again every 2 s (`settle` in `link.rs`, up to `settle_reads`), and only then logs in again. Never drop the terminal on the first mismatch: starting MT5 again starts its sign-in again. Why: on a second machine a terminal still signing in reported login `0` on the account's server; its whole history was stored under a new account `0`, synced to every device, and every MT5 trade showed twice with the totals doubled. Check: `a_terminal_still_signing_in_is_read_again_without_being_started_again` and `a_terminal_that_keeps_reporting_another_account_is_logged_in_again`. To clean such an account, delete it on Tài khoản & kỷ luật (`Db::delete_account`): the journal, day notes and reviews written on the copy move first to the account with the same deals, the question says how many move and how many go, and each removal is logged so other devices follow and never make it again. Every synced device must run a version that knows account deletion first.
- **What moves every poll is not written every poll.** Equity is stored at most every 5 minutes and the risk measured at entry is kept (`keep_measured`); otherwise every poll wrote a sync change and bumped the revision, so every page read again every 2 s.
- **The account's terminal starts with Algo Trading on.** The worker writes `tradelens-start.ini` (`[Experts] Enabled=1`, `AllowLiveTrading=1`, `Account=0`) beside the portable copy and starts it with `/config:`; before `order_send` it checks `terminal_info().trade_allowed` and says so in Vietnamese. Why: closing or moving SL/TP failed with "10027 AutoTrading disabled by client"; a fresh copy has Algo Trading off, and changing the login turns it off again unless `Account=0`. Check: `test_algo_trading_off_is_said_before_any_order_is_sent` and, on the real app, closing part of a demo position works right after the first sign-in.
- **The account's copy carries the fullest `servers.dat` on the machine.** An installed terminal keeps the broker list it downloaded in its data folder (`%APPDATA%\MetaQuotes\Terminal\<hash>\config\servers.dat`, 666 KB on the developer's machine), not beside the program (`Config\servers.dat`, 32 KB from MetaQuotes' installer). `install::portable_copy` gives the copy the largest list among the program folder's and every data folder's, on every sign-in, and never a smaller one than the copy's own. Why: the copy of the program folder alone did not know `Exness-MT5Trial7`; the terminal opened no connection at all and logged nothing, not even after "Login" with the saved password, so the Python package's `initialize` asked "ready?" (`0x6d`) until "(-10005) IPC timeout". The path-case fix below was not the cause of that timeout. Check: on the real app, the account's terminal logs `authorized on <server>` and `Get-NetTCPConnection -OwningProcess <pid>` lists the broker; `a_copy_takes_the_server_list_an_installed_terminal_downloaded`. To see what the package does over its pipe, hook its imports (`CreateFileW`, `WriteFile`, `ReadFile`, `CryptHashData`) with ctypes, with buffers declared `c_void_p`, never `LPWSTR` (ctypes copies it and the real call writes into the copy).
- **The terminal is started and `initialize`d by one and the same absolute path, letter case kept.** `mt5.initialize(path)` finds a running terminal by the exact path it was started with. Why: the worker started it `os.path.normcase`d (lowercase); `initialize` did not find it, started a second terminal that logged "terminal process already started" and exited, and every login failed with "IPC timeout" / "(-10001) IPC send failed" while the terminal never opened a connection to the broker. Check: the account terminal's `logs\<date>.log` shows its folder in the original case and no "already started" line; `test_the_login_uses_the_same_absolute_path_as_the_start`.
- **The Terminal MT5 select lists the accounts from the app's state, never from MetaQuotes' data folders.** `look` drops every terminal under `mt5\terminals` from what `find_installs` found (`machine_installs`), and the page adds one choice per account kept (`kept_copies`: `saved && !removing`, one per copy folder compared without case), titled `login@server` as the settings keep it. Why: the account that had just signed in with "Lưu mật khẩu" was missing from the select, while another copy showed as `434572098@exness-mt5trial7`. A copy only appeared when a stray non-portable start had left a `%APPDATA%\MetaQuotes\Terminal\<hash>\origin.txt` pointing at it, here with the lowered path of the old start bug, and the select was only read when the machine was looked at. Check: `copies_found_through_metaquotes_are_not_offered_as_terminals` and `every_account_kept_is_offered_once_with_its_server_as_stored` in `app/src/mt5.rs`. A ✕ inside a select's row (`select_value_removable`) takes its own press without choosing the row, because NSH gives a press to the innermost view that listens for it: `the_cross_of_a_choice_removes_it_without_choosing_it`.
- **"Đăng xuất" only disconnects; only the select's ✕ forgets.** `Mt5::sign_out` stops the link, hides the card (`State::signed_in`) and stores `signed_out` in `mt5.accounts`, keeping the account, its password in the credential store and its portable copy; it does not connect by itself at the next start, and a sign-in clears the flag. `Mt5::forget` (the ✕) removes all three. Choosing an account kept fills its login, server and kept password (`Mt5::kept_password`: this run's in memory, else the credential store's, read on a blocking thread), so "Đăng nhập" works without retyping. Why: "Đăng xuất" called `forget`, so the account vanished from the select with its password, and choosing a kept account filled only the login and server. Check: `a_saved_account_connects_by_itself_at_the_next_start_stays_kept_when_signed_out_and_goes_with_its_cross` and `choosing_an_account_kept_fills_its_saved_password_and_signs_in_without_retyping` (`app/tests/mt5_screens.rs`). In the demo (`TRADELENS_MT5=memory`) the select shows once an account is kept, so these run headless.
  - **Forgetting an account whose terminal is being made ready** leaves the copy to `start`: once `prepare` is done and the account is no longer listed, `start` calls `remove_copy`. Why: `forget` skipped `remove_copy` while `starting` (the copy was still being written) and nothing removed it afterwards, so the portable terminal stayed on disk. Check: `a_terminal_forgotten_while_it_was_made_ready_is_removed_once_ready` (`app/src/mt5.rs`).
  - **The kept password stays a `Password` in the form** (`Filled::password: Option<Password>`, whose `Debug` hides it), and "Đăng nhập" clears it. Why: the form unwrapped it into a `String` in a `#[derive(Debug)]` struct and kept it after the sign-in.

## 6. Git, PRs, parallel agents

- **Two sessions in one checkout build in separate target folders.** Give the second one `CARGO_TARGET_DIR=target-<name>` and `CARGO_BUILD_JOBS=4`. Why: the Stop hook's `quality.sh` and another session's `cargo clippy` wrote the shared `target/` at once; rustc ran out of memory (`STATUS_STACK_BUFFER_OVERRUN`, os error 1453) and left metadata both sides then refused (E0786 "found invalid metadata files"). Check: `Get-CimInstance Win32_Process` lists one cargo per target folder.

- **Before pushing to a PR,** check that it is still open: `gh pr view <n> --json state`. It may have been merged while you worked; then open a new PR instead of pushing to a merged branch.
- **While waiting for CI to merge a PR,** don't push more commits to its branch. Commit locally and push to a new PR once it has merged.
- **To merge,** use `gh pr merge --match-head-commit <sha>` so only the commit CI checked gets merged.
- **Merge conflicts:**
  - For `Cargo.lock`, take ours, then run `cargo metadata` to regenerate it.
  - For `mod` lists or `shell.rs`, keep both sides.
- **Don't switch branches in the main checkout** (another session uses it); work in a worktree.
- **No bare `git stash`;** the stash is shared by all worktrees.

## 7. Dates and "today"

### 7.1 "Now" is on the same scale as the stored times
- **Rule:** a stored trade time is the server's wall clock when the account's server offset is known, else the trader's own wall clock (manual entry and Notion import keep what was typed). Anything that means "now" next to stored times (today, range cutoffs, the planned trade of the entry dialog, `written_at`) goes through `zone::stored_now`. Never add `server_offset_min.unwrap_or(0)` to a UTC "now", and never derive "today" from `Utc::now().date_naive()`.
- **Why:** with no offset, "today" was the UTC date. At UTC+7 the Nhật ký ngày page opened on yesterday between 00:00 and 07:00, "Hôm nay" went to yesterday and a note typed then was saved under yesterday. CI runs in UTC, so it never showed.
- **Check:** `zone::tests` assert the day for a late-UTC instant with injected offsets, so they do not depend on the machine's zone. To reproduce an integration test's failure on old code, run it between 00:00 and 07:00 at UTC+7 (or temporarily make `stored_now` ignore the local offset).

### 7.2 A test that seeds "now" puts its account on a UTC server
- **Rule:**
  - A headless test that stores trades at `now_ms()` or `Utc::now()` and then expects them on today, this week or this month calls `server_clock::on_utc(db)` (`app/tests/server_clock`) after the batch is stored. The app then reads them as UTC and shows them on the machine's clock, so they are today in any zone.
  - Expected dates in such a test come from `Local::now()`. A test with no account at all also counts on the machine's clock (`Local`); never `Utc::now().date_naive()` for a day, week or month the page computes.
  - A test seeding only 1 to 3 days back and checking the 7 or 30 day range needs nothing.
- **Why:** the overview test seeded trades at the UTC clock on an account with no server offset. Between local midnight and UTC midnight (00:00 to 07:00 at UTC+7) the page's "today" was a day later than the trades', so the discipline card read `0 / 5` instead of `2 / 5`. It passed on CI (UTC) and on a developer's machine by day. The week review tests had the opposite slip: they computed the week from UTC while the page used the machine's clock, which fails on Monday mornings at UTC+7.
- **Check:** run the screen tests between 00:00 and 07:00 at UTC+7 (or on the first hours of a Monday, or of a month), and `rg -n 'Utc::now\(\)\.date_naive' app/tests` must print nothing.

### 7.3 A trade typed by hand is never later than now; a test types days already past
- **Rule:** `build_trade` (`pages/manual_entry.rs`) refuses an entry or exit time later than `Zone::now`, which is `zone::stored_now` (§7.1), so the comparison is made on the stored scale. A screen test that picks a day for "Thời gian vào/ra" takes it from `a_past_day(n)` (the 3rd or 4th of a month already past them), never "day n of this month", and `pick_day` goes back a month ("Tháng trước") when the day is not shown.
- **Why:** a trade typed on 10/12 with the date 31/12/2026 was saved and showed as a winning day on Lịch P/L, three weeks ahead. The tests picked the 3rd and 4th of the current month, so with the check they would have failed on the 1st to 4th of every month.
- **Check:** `a_time_later_than_now_is_refused_under_its_field` and `a_trade_typed_on_the_servers_clock_is_compared_with_now_on_it` (unit tests of `manual_entry.rs`); `rg -n 'pick_day\(&mut' app/tests` and each day picked comes from `a_past_day`.

## 8. Bilingual text (NSH i18n)

### 8.1 Text goes through `t!`, and only on the engine thread
- **Rule:** every text the trader sees is a key of `app/locales/<area>.yml` read with NSH's `t!` (crates: their `tr!`, rust-i18n). `t!` reads the surface's locale, so it runs only on the engine thread while a surface exists. Text made in `blocking`/`spawn` work (a store read, an update check, a news fetch, the MT5 link) carries an enum or a code out of the thread and is made into words where it is shown (`update::Failure::text`, `news::failure_text`).
- **Why:** `t!` off the engine thread panics with "no reactive runtime"; a unit test calling a function that uses `t!` panics with "the core sets the environment before components run".
- **Check:** `app/tests/text_is_translated.rs` finds Vietnamese literals left in `app/src`; wrap unit tests that read text in `crate::i18n::with_text(Lang::Vi, || …)`.

### 8.2 `set_locale` takes effect a beat later: build after it has
- **Rule:** the window is built inside `i18n::translated`, which builds only once `locale()` is the language asked for. A harness test that mounts a component reading `t!` calls `i18n::install()` and wraps the content in `i18n::translated`.
- **Why:** NSH applies `set_locale` as an action. Building before it took effect built the whole window twice at every start, the first time in the system's language: a frame of English on an English Windows (found by counting builds with `NSH_FPS` / `RUST_LOG=tradelens::i18n=debug`).
- **Check:** `window_builds()` in `app/tests/language.rs`: one build at the start, one per change of language.

### 8.3 The `vi:` text is the old literal, byte for byte
- **Rule:** converting a string keeps its Vietnamese exactly (`…`, `·`, `ă`), since the headless tests find elements by Vietnamese text. Only `app/tests/language.rs` changes the language.
- **Check:** `cargo test -p nsh-app-tradelens` passes without touching the selectors of other test files.

### 8.4 Measuring a change on the real app
- Start the release build with `NSH_FPS=hidden RUST_LOG="nsh::fps=info,tradelens::i18n=debug"`, stderr to a file: once a second NSH logs fps, frame cost, commits, app code and core time per commit, mount items, CPU and memory.
- Copy the exe to a name of its own before launching it when another `nsh-app-tradelens.exe` runs: computer-use grants by path, and the name resolves to the other copy, whose window you must not touch.

### 8.5 A count in English chooses its plural
- **Rule:** a text with a count that can be 1 is a `.one`/`.other` pair read with `i18n::plural!(n, "area.key", n = n)` (Vietnamese writes both alike). A ratio chooses on its total ("1 / 1 trade"). A line with several counts is worded so no plural is needed: "Deals: 1 new, 0 updated".
- **Why:** the converted tables said "1 trades marked “Review later”", "1 new deals, 0 updated deals", "1 rows", "N trade(s)" on the real app.
- **Check:** `rg -n '%\{\w+\} \w+s\b|\(s\)' app/locales` and look at each English text whose count can be 1.

### 8.6 What is stored is in one language; the screen words it
- **Rule:** text the app stores (the search index's titles, the names of the accounts it makes) never depends on the language of the moment. Store it as before (Vietnamese: `Period::title_in(start, Lang::Vi)`, `MANUAL_NAME`) and word it where it is shown (`Hit::shown_title`, `Account::shown_name`), leaving what the trader typed as typed.
- **Why:** after the conversion a review written in English was indexed as "Week 47 …" (and synced), while the other titles stayed "Nhật ký ngày …", "Bỏ lỡ …"; the manual account showed "Nhập tay" in English.

### 8.7 English is longer: check every label column on the real app in English
- **Rule:** a label in a fixed column wraps (`number_of_lines(2)` in `ui/breakdown.rs`), or is bounded itself: a popover trigger (`ui/properties.rs` `name_button`) sizes by its content, so a bound on the column or the button does not reach the text; put `max_w` on the `text`.
- **Why:** "Emotion before the trade" ran under the editor beside it in the trade journal, the sessions of Phân tích read "Asian sessi…", and "Journaled" wrapped in the Trades table's 8-glyph Journal column. Headless tests found none of them.
- **Check:** start the review build in English (scratch `APPDATA`) and look at Phân tích, Lệnh, chi tiết lệnh, Tài khoản, Nguồn dữ liệu, Tổng kết.

### 8.8 A test probe never runs its job under a lock
- **Rule:** take the job out of a `Mutex` in its own statement, then run it. `if let Some(job) = JOB.lock()?.take() { job() }` keeps the guard alive for the whole block (temporaries of the scrutinee live to its end).
- **Why:** one `with_text` check that failed poisoned `JOB`, and every later unit test reading text failed with "no probe panicked while holding its job": 40 failures for one wrong English string.

## 10. The AI assistant (`core::assistant`, `cloud::ai`, `app/src/assistant.rs`)

- **What the model asks for is checked as if a stranger had typed it.** Every tool checks its arguments (levels on the right side
  of the entry, times not later than now, names the trader has) and answers a refusal in words the model can act on. Text inside a
  picture or a note can carry instructions, so nothing is destroyed on the model's word: adding and editing come with "Hoàn tác",
  deleting only puts a card on screen. Check: `a_deletion_waits_for_the_traders_yes`, `prices_and_times_that_cannot_be_are_refused`.
- **AI text is shown with `ui::prose`,** which draws no links and fetches no pictures: a picture address in an answer would send
  what the model put in it to another server. Never hand it to a Markdown component that loads images.
- **A refusal on the provider's own page never reaches the app.** OpenAI shows an organization's ban
  (`3p_delegated_access_policy_denied`) or a stale page (`login_challenge_not_found_in_session`, after changing accounts in the
  open tab) and does not redirect, so the app can only wait. Say so beside "Đang chờ…", and keep nothing of a sign-in that did not
  finish, so the next one starts clean.
- **A page that follows its newest content does it from `on_layout`,** of the `scroll()` and of the column inside it, while a
  signal says the trader has not scrolled up. A plain `scroll()` never fires `on_content_size_change` (only inputs and virtual
  lists do), and a scroll to the end one frame after the data changed runs before the new answer has its height. Why: once the
  conversation was taller than the window it stayed where it was, with the new card out of sight below. Check:
  `a_long_conversation_shows_its_last_answer_until_the_trader_scrolls_up`.
- **The chart prompt says how to tell an open trade from a closed one,** and a change to it is tried on real pictures with a real
  model. Why: a running USDJPY sell came back as stopped out at −1R, since candles left of the position box had touched the stop.
  Entry time is the first candle from the box's left edge that touches the entry; older candles do not count. No test here can see
  this: the fake service answers what it is told to.
- **What the switches in Settings promise is checked against every field sent.** "Cho AI xem số tiền" covers volumes too, and each
  new field of `book.rs` or `facts.rs` asks `ctx.share` first. What the assistant was not shown it must not overwrite either, in
  the same call that clears it included. Why: `lot` was sent with the switch off, and `clear: ["notes"]` beside `notes` replaced
  a note the model had never seen. Check: `money_and_notes_are_left_out_until_they_are_shared`.
- **A switch turned off also covers what was already said.** Every question carries the whole conversation, answers of the tools
  and pictures included, so turning a share off or choosing another service calls `Assistant::forget`: the screen keeps the
  conversation, the model starts over. Why: the amounts read while "Cho AI xem số tiền" was on went out again with each later
  question. Check: `what_is_no_longer_shared_is_not_sent_again_with_the_conversation`.
- **What a question is about is fixed when it is asked, and a late yes is checked again.** The account in view is taken once in
  `run` and passed through the rounds; a deletion card keeps what the trades were and `delete` refuses when one is no longer that.
  Why: looking at another account while the AI was thinking filed the trade there; an old card, pressed after its trade was gone,
  deleted the trade typed since under the same number. Check: `a_trade_goes_to_the_account_in_view_when_it_was_asked_for`.

- **Every list the trader can fill by hand has a tool, and the prompt's habits give way to what they say.** A new page that
  records something comes with its find, add, edit and delete in `core::assistant`, and `WORK` (`prompt.rs`) says when each list
  is meant. Why: a chart sent with "cho vào Lệnh bỏ lỡ" was still added as a trade: there was no tool for missed trades, and the
  prompt called every chart, "with or without any text", a request to add a trade. Check:
  `a_chart_of_a_missed_trade_goes_to_the_missed_trades`; the choice of the tool itself only shows with a real model.
- **What is copied from one list to the other is not taken back once the original is gone:** "Hoàn tác" would delete the only copy.
  `Before::{NoTrade, NoMissed}` remember where it came from. Check:
  `a_trade_filed_in_the_wrong_list_is_moved_with_its_note_and_images`.

- **An answer being written is shown per frame, in whole words, and only its last line changes.** `Reveal` (`assistant/reveal.rs`)
  hands out what has arrived at the pace it arrives, once per `next_frame()`; `prose_so_far` keys its lines so a finished one is never
  made again; with reduced motion the text shows at once. Why: the text was put on screen every 80 ms, in lumps of whatever had
  arrived, with every line made again, and the user saw it stutter. Check: the tests of `reveal.rs` and `prose.rs`; on the real app,
  start with `NSH_FPS=hidden RUST_LOG=nsh::fps=info`, ask for 400 words and read 60 fps with no long gaps in the log.
- **A refusal of a tool says what to do when the trader cannot tell either.** The model follows a refusal to the letter: "ask the
  trader" makes it ask. What can be stored unknown is stored so (a trade by its day, no lot), and a refusal for a duplicate says
  that what the trader has just told goes on the one already there. Why: on the real model, "con vàng bỏ lỡ hôm 21 thật ra anh có
  vô 0.1 lot, ăn tp rồi. chuyển qua lệnh giúp" first left the lot for the trader to type in, then asked when the target was hit.
  Check: with a real model, the same sentence on a trade already in the journal stores the lot without a question.

## 9. The Stop hook checks the main checkout
- The `Stop` hook runs `scripts/quality.sh` in `$CLAUDE_PROJECT_DIR`, the main checkout, not the worktree you work in. When another session has unfinished edits there, the hook fails on code that is not yours: check your own worktree with the same commands and leave the other session's files alone.
