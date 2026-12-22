//! The trades table: `nsh_base::data_table` with the app's columns, cells and look.

use std::{collections::BTreeSet, rc::Rc};

use nsh_base::{
    DataTableCell, DataTableClasses, DataTableColumn, DataTableContextMenu, DataTablePress, DataTableRows,
    DataTableSort, DataTableSortDirection, button, data_table,
    data_table::{DataTableAlign, DataTableApi},
    theme,
};
use nsh_core::{Checked, prelude::*};

use super::{
    chips::{Tone, chip, chip_width, pnl_text},
    icons::{Icon, icon},
    menu::{self, MenuAction},
    parts::empty_state,
    theme::{self as tokens, medium_width, mono_width, semibold_width},
};

/// The texts of one table row, as shown.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct TradeCells {
    /// The selection box: `1` or `0`, a bar, and what screen readers call it (`0|Chọn lệnh EURUSD 20/11 22:44`).
    pub(crate) select: String,
    pub(crate) time: String,
    pub(crate) symbol: String,
    pub(crate) side: String,
    pub(crate) lot: String,
    pub(crate) hold: String,
    pub(crate) net: String,
    pub(crate) r: String,
    pub(crate) setup: String,
    pub(crate) journal: String,
}

/// What the table is ordered by: a column's key and whether it runs upward.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TableSort {
    pub(crate) key: SharedString,
    pub(crate) ascending: bool,
}

/// What the journal column says of a trade the trader wrote about.
pub(crate) fn journaled() -> String {
    t!("ui.table.journaled")
}

/// …and of one they did not: the trade is stored all the same (an MT5 sync saves it at once), and
/// "Chưa ghi" read as "not saved yet", a dash as "not synced".
pub(crate) fn not_journaled() -> String {
    t!("ui.table.not_journaled")
}

const ROW_HEIGHT: f32 = 44.0;
const HEADER_HEIGHT: f32 = 40.0;

/// Whether a column's title has a sort button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sortable {
    Yes,
    No,
}

/// One column: key, title, width, whether it sorts, and how it aligns.
fn column(key: &str, title: &str, width: f32, sortable: Sortable, align: DataTableAlign) -> DataTableColumn {
    let mut column = DataTableColumn::default();
    column.key = key.to_owned().into();
    column.title = Some(title.to_owned().into());
    column.width = Some(px(width));
    column.sortable = sortable == Sortable::Yes;
    column.align = align;
    column.movable = Some(false);
    column
}

/// The width of a sort button at the end of a title (`nsh_base`'s), which a right-aligned title gives
/// up and a right-aligned cell must give up too, so that a figure stands under its title.
const SORT_BUTTON: f32 = 20.0;

/// The width of the column of selection boxes.
const SELECT_WIDTH: f32 = 44.0;

/// The least the setup column gets; it grows into what the others leave.
const SETUP_MIN: f32 = 96.0;

/// Which columns a table has: the trades page has them all, the overview's list the design's seven.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    Full,
    Recent,
}

/// The columns of the overview's list, by their keys.
const RECENT_COLUMNS: [&str; 7] = ["time", "symbol", "side", "lot", "net", "r", "setup"];

/// What a column takes, in points.
#[derive(Debug, Clone, Copy)]
struct ColumnWidth {
    /// With what it holds and the least padding.
    close: f32,
    /// With the width [`columns`] gives it, or more when it holds more.
    wide: f32,
}

/// The side padding of a cell (`px-3`), both sides.
const CELL_PADDING: f32 = 24.0;
/// The least of it, in a table too narrow for more.
const CLOSE_PADDING: f32 = 16.0;
/// The side padding of the button a symbol is (`px-1`), both sides.
const SYMBOL_PADDING: f32 = 8.0;
/// The box of the first column of the trades page, one side of it.
const TICK_BOX: f32 = 18.0;
/// What stands between a title and its sort button (`gap-1`).
const SORT_GAP: f32 = 4.0;
/// The border of the table (`border`), both sides.
const TABLE_BORDER: f32 = 2.0;
/// The size of a cell's text (`text-sm`), and of a title, a time and a chip (`text-xs`).
const CELL_SIZE: f32 = 14.0;
const TITLE_SIZE: f32 = 12.0;
/// What a glyph of a figure takes in the table's mono font (`JetBrains Mono` at 14 pt is 8.4 wide), with room.
const FIGURE_GLYPH: f32 = 8.8;
/// What a glyph of a title takes (12 pt, medium), with room.
const TITLE_GLYPH: f32 = 7.0;

/// The width a right-aligned figure column needs: its padding, the room of the sort button its title
/// has (a figure stands under its title's text, so it gives up the same), and `figure` glyphs of the
/// longest figure an ordinary trade has, or its `title`, whichever is wider: `Lot` holds `12.50`, `R` holds
/// `+12.5R`, the hold time `123g 30p`. [`fitted`] gives more to a column that shows more.
fn figure_column(title: &str, figure: usize, sorting: Sortable) -> f32 {
    let sort = if sorting == Sortable::Yes { SORT_BUTTON } else { 0.0 };
    let glyphs = |count: usize, glyph: f32| f32::from(u16::try_from(count).unwrap_or(u16::MAX)) * glyph;
    let widest = glyphs(figure, FIGURE_GLYPH).max(glyphs(title.chars().count(), TITLE_GLYPH) + 4.0);
    (CELL_PADDING + sort + widest).ceil()
}

/// All the columns there are, with the widths an ordinary trade needs. The room left over is shared by
/// [`grow_share`], so that the rows reach the right edge of the card (the setup chip is cut with an ellipsis
/// when it is narrow).
fn columns(sorting: Sortable) -> Vec<DataTableColumn> {
    use DataTableAlign::{End, Start};
    use Sortable::No;
    let (closed_at, side, hold, journal) =
        (t!("ui.table.closed_at"), t!("ui.table.side"), t!("ui.table.hold"), t!("ui.table.journal"));
    let mut list = vec![
        column("select", "", SELECT_WIDTH, No, Start),
        column("time", &closed_at, 108.0, sorting, Start),
        column("symbol", "Symbol", 104.0, sorting, Start),
        column("side", &side, 68.0, No, Start),
        column("lot", "Lot", figure_column("Lot", 5, sorting), sorting, End),
        column("hold", &hold, figure_column(&hold, 8, sorting), sorting, End),
        column("net", "Net", figure_column("Net", 11, sorting), sorting, End),
        column("r", "R", figure_column("R", 6, sorting), sorting, End),
        column("setup", "Setup", SETUP_MIN, No, Start),
        column("journal", &journal, 88.0, No, Start),
    ];
    for column in &mut list {
        column.grow = grow_share(column.key.as_ref());
    }
    list
}

/// The width of the widest thing a column holds: a cell of `rows`, or its title with its sort button. The setup
/// column asks for its title only, as its chips are cut with an ellipsis.
fn content_width(column: &DataTableColumn, rows: &[TradeCells]) -> f32 {
    let widest = |text_of: fn(&TradeCells) -> &str, width_of: fn(&str) -> f32| {
        // Each text once: a long list says the same few symbols and sides again and again.
        let texts: BTreeSet<&str> = rows.iter().map(text_of).collect();
        texts.into_iter().map(width_of).fold(0.0, f32::max)
    };
    let figure = |text: &str| mono_width(text, CELL_SIZE);
    let held = match column.key.as_ref() {
        "select" => TICK_BOX,
        "time" => widest(|row| &row.time, |text| mono_width(text, TITLE_SIZE)),
        "symbol" => widest(|row| &row.symbol, |text| semibold_width(text, CELL_SIZE) + SYMBOL_PADDING),
        "side" => widest(|row| &row.side, chip_width),
        "lot" => widest(|row| &row.lot, figure),
        "hold" => widest(|row| &row.hold, figure),
        "net" => widest(|row| &row.net, figure),
        "r" => widest(|row| &row.r, figure),
        // Drawn in regular weight, a little narrower.
        "journal" => widest(|row| &row.journal, |text| medium_width(text, CELL_SIZE)),
        _ => 0.0,
    };
    let title = medium_width(column.title.as_deref().unwrap_or_default(), TITLE_SIZE);
    if !column.sortable {
        return title.max(held).ceil();
    }
    // A right-aligned figure stands under its title's text, so it gives up the room of the sort button too.
    let beside = if column.align == DataTableAlign::End { SORT_BUTTON } else { 0.0 };
    (title + SORT_GAP + SORT_BUTTON).max(held + beside).ceil()
}

/// The columns `list` over `rows`, in a table that leaves them `room` points (`None` before the first layout).
/// They start from the widths they come with, or more where a row holds more; NSH's own `auto_fit` measures in
/// the table's font, not in that of the cells, and only once. A table too narrow for that, as in the window the
/// app opens with, takes from each by the same share what it has beyond its content and up to a third of its
/// padding, so that none runs out of the card; the setup column keeps its chips as wide as they were while the
/// others can give way.
fn fitted(mut list: Vec<DataTableColumn>, rows: &[TradeCells], room: Option<f32>) -> Vec<DataTableColumn> {
    let is_setup = |column: &DataTableColumn| column.key.as_ref() == "setup";
    let widths: Vec<ColumnWidth> = list
        .iter()
        .map(|column| {
            let (given, content) = (column.width.map_or(0.0, |width| width.0), content_width(column, rows));
            if is_setup(column) {
                ColumnWidth { close: given - CELL_PADDING + CLOSE_PADDING, wide: given }
            } else {
                ColumnWidth { close: content + CLOSE_PADDING, wide: given.max(content + CELL_PADDING) }
            }
        })
        .collect();
    let close: f32 = widths.iter().map(|width| width.close).sum();
    let wide: f32 = widths.iter().map(|width| width.wide).sum();
    let share = room.map_or(1.0, |room| ((room - close) / (wide - close)).clamp(0.0, 1.0));
    let padding = CLOSE_PADDING + (CELL_PADDING - CLOSE_PADDING) * share;
    let given = |width: &ColumnWidth| (width.close + (width.wide - width.close) * share).floor();
    // What the others leave the setup column: less than its share only when they hold more than there is room for.
    let others: f32 = list.iter().zip(&widths).filter(|(column, _)| !is_setup(column)).map(|(_, w)| given(w)).sum();
    let left = room.unwrap_or(wide) - others;
    for (column, width) in list.iter_mut().zip(&widths) {
        let mut given = given(width);
        if is_setup(column) {
            given = given.min(left).max(content_width(column, rows) + CLOSE_PADDING);
        }
        column.width = Some(px(given));
        column.min_width = column.width;
        // Tenths of a point, rounded down: a cell never loses more to its padding than it was given for it.
        let side = SharedString::from(format!("px-[{:.1}px]", (padding * 5.0).floor() / 10.0));
        column.cell_class = Some(side.clone());
        column.header_class = Some(side);
    }
    list
}

/// The columns of the overview's table over `rows`, in a card that leaves them `room` points.
fn recent_columns(rows: &[TradeCells], room: Option<f32>) -> Vec<DataTableColumn> {
    let mut list = columns(Sortable::No);
    list.retain(|column| RECENT_COLUMNS.contains(&column.key.as_ref()));
    fitted(list, rows, room)
}

/// How much of the room the columns leave free each takes (`grow`, a weight): spread over the roomy
/// columns as the design spreads it, so that no one column is a gap. A figure column keeps its
/// right alignment, so what it grows by is space on its left. The select, side and journal columns
/// keep their width.
fn grow_share(key: &str) -> Option<f32> {
    match key {
        "time" | "symbol" | "hold" | "net" => Some(1.0),
        "lot" | "r" => Some(0.5),
        "setup" => Some(1.5),
        _ => None,
    }
}

fn rows_of(cells: &[TradeCells]) -> DataTableRows {
    let texts = |pick: fn(&TradeCells) -> &str| cells.iter().map(pick).collect::<Vec<_>>();
    DataTableRows::new(cells.len())
        .texts("select", texts(|c| &c.select))
        .texts("time", texts(|c| &c.time))
        .texts("symbol", texts(|c| &c.symbol))
        .texts("side", texts(|c| &c.side))
        .texts("lot", texts(|c| &c.lot))
        .texts("hold", texts(|c| &c.hold))
        .texts("net", texts(|c| &c.net))
        .texts("r", texts(|c| &c.r))
        .texts("setup", texts(|c| &c.setup))
        .texts("journal", texts(|c| &c.journal))
}

/// The look of a ticked or empty box, with the name and state screen readers read. It is not a control
/// of its own: a press on it is a press on the row, at the column of the boxes, which the table hears.
fn tick_box(label: String, state: Checked) -> impl IntoElement {
    let on = state == Checked::True;
    view()
        .role(AccessibilityRole::Checkbox)
        .label(label)
        .accessibility_state(AccessibilityState { checked: Some(state), ..AccessibilityState::default() })
        .cursor_pointer()
        .size(px(TICK_BOX))
        .items_center()
        .justify_center()
        .rounded(px(5.0))
        .border_1()
        .border_color(move || if on { theme().primary } else { theme().input })
        .bg(move || if on { theme().primary } else { theme().card })
        .child(icon(Icon::Check, 14.0).text_color(move || theme().primary_foreground).opacity(if on {
            1.0_f32
        } else {
            0.0_f32
        }))
}

/// Draws one cell from its column and text: the text is everything the cell shows, so a
/// cell is made again exactly when what it shows changes.
fn cell(cell: &DataTableCell, sorting: Sortable, on_open: impl Fn(usize) + Copy + 'static) -> AnyElement {
    // A right-aligned figure ends where its title's text ends: before the title's sort button.
    let end_gap = if sorting == Sortable::Yes { SORT_BUTTON } else { 0.0 };
    let shown = cell.text.clone();
    let key = cell.key.as_str();
    let row = usize::try_from(cell.row).unwrap_or(usize::MAX);
    match key {
        // Only the look of a box: a press on it reaches the table's row press, which toggles the row.
        "select" => {
            let (flag, label) = shown.split_once('|').unwrap_or(("0", ""));
            let on = flag == "1";
            tick_box(label.to_owned(), if on { Checked::True } else { Checked::False }).into_element()
        }
        "time" => text(shown)
            .font_family(tokens::mono)
            .tabular_nums()
            .text_xs()
            .text_color(move || theme().muted_foreground)
            .into_element(),
        "symbol" => button()
            .cursor_pointer()
            .on_press(move || on_open(row))
            .accessibility_label(t!("ui.table.open_journal", trade = shown))
            .px_1()
            .rounded(px(4.0))
            .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
            .child(text(shown).font_weight(FontWeight::SEMIBOLD).number_of_lines(1))
            .into_element(),
        "side" => {
            let tone = if shown.as_ref() == "Buy" { Tone::Profit } else { Tone::Loss };
            chip(shown, tone).into_element()
        }
        "lot" | "hold" => text(shown)
            .font_family(tokens::mono)
            .tabular_nums()
            .number_of_lines(1)
            .text_right()
            .pr(px(end_gap))
            .into_element(),
        "net" | "r" => {
            let figure = shown.to_string();
            pnl_text(move || figure.clone()).text_right().pr(px(end_gap)).into_element()
        }
        "setup" if !shown.is_empty() => chip(shown, Tone::Neutral).into_element(),
        "journal" => {
            let written = !shown.is_empty() && shown.as_ref() != not_journaled();
            text(shown)
                .text_sm()
                .text_color(move || if written { theme().primary } else { theme().muted_foreground })
                .into_element()
        }
        _ => text(shown).into_element(),
    }
}

/// How a table is ordered: what it is ordered by now, and what a click on a title asks for.
pub(crate) struct Sorting {
    current: Rc<dyn Fn() -> Option<TableSort>>,
    change: Rc<dyn Fn(Option<TableSort>)>,
}

impl Sorting {
    pub(crate) fn new(
        current: impl Fn() -> Option<TableSort> + 'static,
        change: impl Fn(Option<TableSort>) + 'static,
    ) -> Self {
        Self { current: Rc::new(current), change: Rc::new(change) }
    }
}

/// The trades table. `rows` are read again when they change, in the order `sorting` says;
/// `on_open` hears the position in `rows` of a row the trader pressed; `on_select` hears the
/// position of a row whose box was pressed, and whether Shift was held; `menu_of` gives what a right
/// click on a row offers; `empty` gives the title and hint shown when there are no rows.
pub(crate) fn trades_table(
    rows: impl Fn() -> Vec<TradeCells> + Copy + 'static,
    sorting: Sorting,
    on_open: impl Fn(usize) + Copy + 'static,
    on_select: impl Fn(usize, bool) + Copy + 'static,
    menu_of: impl Fn(usize) -> Vec<MenuAction> + Copy + 'static,
    empty: impl Fn() -> (String, String) + Copy + 'static,
) -> impl IntoElement {
    build(rows, Some(sorting), Shape::Full, (on_open, on_select, menu_of), empty)
}

/// The same table for a short, fixed list (the latest trades): titles do not sort.
pub(crate) fn recent_trades(
    rows: impl Fn() -> Vec<TradeCells> + Copy + 'static,
    on_open: impl Fn(usize) + Copy + 'static,
    menu_of: impl Fn(usize) -> Vec<MenuAction> + Copy + 'static,
    empty: impl Fn() -> (String, String) + Copy + 'static,
) -> impl IntoElement {
    build(rows, None, Shape::Recent, (on_open, |_, _| {}, menu_of), empty)
}

/// The look of the table's parts. The hand shows over the rows' cells, which all open (or tick) on
/// a press, and over the sort buttons; not over the titles, below the last row or over the empty
/// slot. The hit layer over the rows shows the cursor of the cell under the pointer, the cell's
/// padding included (longbridge/nsh#4971, NSH 0.9), so the cell's own class sets it.
fn classes() -> DataTableClasses {
    let mut classes = DataTableClasses::default();
    classes.root = Some("rounded-lg border border-border bg-card".into());
    classes.header = Some("border-b border-border bg-secondary/50".into());
    classes.sort_indicator = Some("cursor-pointer".into());
    classes.header_cell = Some("px-3 text-xs font-medium text-muted-foreground".into());
    classes.header_content = Some("gap-1".into());
    classes.sort_ascending =
        Some("text-muted-foreground opacity-60 selected:text-foreground selected:opacity-100".into());
    classes.sort_descending =
        Some("text-muted-foreground opacity-60 selected:text-foreground selected:opacity-100".into());
    classes.row = Some("border-b border-border".into());
    classes.row_hover = Some("bg-accent/50".into());
    classes.row_selected = Some("bg-accent".into());
    // The row a right click opened a menu for, while the menu shows.
    classes.row_active = Some("bg-accent".into());
    classes.cell = Some("px-3 text-sm cursor-pointer".into());
    classes.fixed_edge = Some("bg-border".into());
    classes
}

fn build(
    rows: impl Fn() -> Vec<TradeCells> + Copy + 'static,
    sorting: Option<Sorting>,
    shape: Shape,
    (on_open, on_select, menu_of): (
        impl Fn(usize) + Copy + 'static,
        impl Fn(usize, bool) + Copy + 'static,
        impl Fn(usize) -> Vec<MenuAction> + Copy + 'static,
    ),
    empty: impl Fn() -> (String, String) + Copy + 'static,
) -> impl IntoElement {
    let table = component_ref::<nsh_base::DataTable>();
    let (current, change, sortable) = match sorting {
        Some(Sorting { current, change }) => (Some(current), Some(change), Sortable::Yes),
        None => (None, None, Sortable::No),
    };
    // Read once for the cells, their classes and the widths of the columns.
    let rows = computed(rows);
    // The room of the columns: that of the table inside its border.
    let room = signal(None::<f32>);
    let columns = computed(move || {
        rows.with(|rows| match shape {
            Shape::Full => fitted(columns(sortable), rows, room.get()),
            Shape::Recent => recent_columns(rows, room.get()),
        })
    });
    let measure = move |bounds: &Bounds<Points>| {
        let width = bounds.size.width.0 - TABLE_BORDER;
        // Hidden, it has no width, which is no reason to lay the columns out again.
        if width > 0.0 {
            room.set(Some(width));
        }
    };
    view().flex_1().min_w(px(0.0)).on_layout(measure).child(
        data_table()
            .flex_1()
            .component_ref(&table)
            .accessibility_label(t!("ui.table.label"))
            .columns(move || columns.get())
            .data(move || rows.with(|rows| rows_of(rows)))
            .row_height(px(ROW_HEIGHT))
            .header_height(px(HEADER_HEIGHT))
            .column_selectable(false)
            .movable_columns(false)
            .classes(classes())
            .sort(move || {
                current.as_ref().and_then(|current| current()).map(|s| {
                    let mut sort = DataTableSort::default();
                    sort.key = s.key;
                    sort.direction = if s.ascending {
                        DataTableSortDirection::Ascending
                    } else {
                        DataTableSortDirection::Descending
                    };
                    sort
                })
            })
            .on_sort_change(move |next: &Option<DataTableSort>| {
                if let Some(change) = &change {
                    change(next.as_ref().map(|s| TableSort {
                        key: s.key.clone(),
                        ascending: s.direction == DataTableSortDirection::Ascending,
                    }));
                }
            })
            // The rows the trader ticked are lit, as the design lights them.
            .row_classes(move || {
                let class = |cells: &TradeCells| if cells.select.starts_with('1') { "bg-accent" } else { "" };
                rows.with(|rows| rows.iter().map(|cells| SharedString::from(class(cells))).collect::<Vec<_>>())
            })
            .on_row_press(move |press: &DataTablePress| {
                if let Ok(row) = usize::try_from(press.row) {
                    // The first column of the full table holds the boxes: a press there selects, a press
                    // anywhere else on the row opens it.
                    if shape == Shape::Full && press.column == Some(0) {
                        on_select(row, press.shift);
                    } else {
                        on_open(row);
                    }
                }
            })
            .on_context_menu(move |asked: &DataTableContextMenu| {
                let Some(row) = asked.row.and_then(|row| usize::try_from(row).ok()) else { return };
                menu::open(Point { x: asked.x, y: asked.y }, menu_of(row), move || {
                    if let Some(table) = table.api::<DataTableApi>() {
                        table.clear_menu_target();
                    }
                });
            })
            // Enter on the row the keyboard selected opens it, as a press on it does.
            .on_row_activate(move |row: &u32| {
                if let Ok(row) = usize::try_from(*row) {
                    on_open(row);
                }
            })
            .render_cell(move |c: &DataTableCell| cell(c, sortable, on_open))
            .empty(empty_state(move || empty().0, move || empty().1)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Lang, with_text};

    /// The room of the columns in the default window, and from a small laptop's on.
    const DEFAULT_ROOM: f32 = 578.0;
    const LAPTOP_ROOM: f32 = 642.0;
    /// The room of those of the trades page in the default window.
    const PAGE_ROOM: f32 = 978.0;

    fn row(symbol: &str, lot: &str, net: &str, r: &str) -> TradeCells {
        TradeCells {
            time: "20/11 22:44".into(),
            symbol: symbol.into(),
            side: "Sell".into(),
            lot: lot.into(),
            hold: "1g 18p".into(),
            net: net.into(),
            r: r.into(),
            setup: "London breakout".into(),
            journal: "Done".into(),
            ..TradeCells::default()
        }
    }

    fn widths_of(columns: &[DataTableColumn]) -> Vec<f32> {
        columns.iter().map(|column| column.width.map_or(0.0, |width| width.0)).collect()
    }

    fn widths(row: TradeCells, room: f32) -> Vec<f32> {
        with_text(Lang::Vi, move || widths_of(&recent_columns(&[row], Some(room))))
    }

    /// The widths on the trades page, in the language whose titles are longer.
    fn page_widths(row: TradeCells) -> Vec<f32> {
        with_text(Lang::Vi, move || widths_of(&fitted(columns(Sortable::Yes), &[row], Some(PAGE_ROOM))))
    }

    #[test]
    fn ordinary_trades_keep_the_widths_of_the_design_where_the_card_has_room() {
        let given = widths(row("XAUUSD", "0.50", "+$1,135.00", "+2.1R"), LAPTOP_ROOM);
        assert_eq!(given, [108.0, 104.0, 68.0, 68.0, 121.0, 77.0, 96.0]);
    }

    #[test]
    fn the_columns_never_ask_for_more_than_the_card_of_the_default_window_has() {
        for (lot, net, r) in [("0.50", "+$1,135.00", "+2.1R"), ("100.00", "\u{2212}$399,703.50", "\u{2212}12.5R")] {
            let given = widths(row("XAUUSDm", lot, net, r), DEFAULT_ROOM);
            assert!(given.iter().sum::<f32>() <= DEFAULT_ROOM, "{net}: {given:?}");
        }
    }

    #[test]
    fn the_trades_page_keeps_its_widths_for_ordinary_trades_in_the_default_window() {
        let given = page_widths(row("XAUUSD", "12.50", "+$12,345.67", "+12.5R"));
        assert_eq!(given, [44.0, 108.0, 104.0, 68.0, 88.0, 139.0, 141.0, 97.0, 96.0, 88.0]);
    }

    #[test]
    fn the_trades_page_makes_room_for_large_figures_without_running_out_of_the_default_window() {
        let given = page_widths(row("XAUUSDm", "100.00", "\u{2212}$1,399,703.50", "\u{2212}12.5R"));
        assert!(given.iter().sum::<f32>() <= PAGE_ROOM, "{given:?}");
        // The glyphs of the figure, the sort button its title has and the least padding.
        assert!(given[4] >= 6.0 * 8.4 + 20.0 + 16.0, "the lot: {given:?}");
        assert!(given[6] >= 14.0 * 8.4 + 20.0 + 16.0, "the amount: {given:?}");
    }
}
