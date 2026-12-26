//! The window: a sentence about what matters now, a low row of tiles, and one list
//! of apps with the processes inside them. Every call to the toolkit is in
//! this folder, so another toolkit would replace this folder alone. Nothing
//! here reads the computer or waits for it: the sampler's thread does, and wakes
//! the window when there is news.

mod icons;
mod order;
mod tiles;

use std::collections::HashSet;

use cpui::accesskit::Role;
use cpui::{
    Align, App, FontSpec, FontWeight, IconName, Key, Options, Response, Scrollbar, Shortcut, Sort,
    Style, TableColumn, TableRow, Theme, Ui,
};
use edel::i18n::{tr, trf};
use edel::tokens::{FILL, STRIPE};
use edel_look::{Look, colour, grown};

use crate::apps;
use crate::ending::How;
use crate::model::{Group, Machine, Process, Sample, Section, Usage};
use crate::sampler::{Ask, News, Sampler, Target};
use crate::story::Story;
use crate::view::View;
use crate::words;
use order::{COLUMNS, Column, Order, Row, Sorted};
use tiles::History;

/// Under this width the window is a phone's (ADR-004's Compact): the tiles
/// stand two by two and the list shows the one number it is sorted by.
const COMPACT: f32 = 600.0;
/// An app's icon in the list, as large as the panel's app icons.
const ICON: u32 = 24;
/// From this share of the computer a number is marked as high use.
const BUSY: f32 = 0.08;
/// No use worth a number.
const NOTHING: &str = "0";
/// Between the letters of large text, which looks loose without it.
const TIGHT: f32 = -0.4;
/// From this width the list has room for the graphics too.
const WIDE: f32 = 760.0;
/// Between a row's edge and what is in it: the toolkit's table's own.
const CELL: i32 = 12;
/// Clock ticks a second in `/proc`, the same on every Linux we run on.
const TICKS: u64 = 100;
/// The question before a force quit.
const FORCE: &str = "force";

/// Opens the window and stays until it closes.
pub fn run(app_id: &'static str) -> Result<(), String> {
    let look = Look::read();
    let (light, dark) = look.themes();
    let options = Options::new(tr("Task Manager"))
        .app_id(app_id)
        .size(980.0, 680.0)
        .min_size(360.0, 420.0)
        .themes(light, dark)
        .font(FontSpec::Name(look.tokens(false).font.clone()));
    let window = TaskManager::new(app_id, look, View::read(), None);
    let ended = cpui::run(options, window).map_err(|error| error.to_string());
    // A choice made just before closing is still on its way to the disk.
    edel::saving::finish();
    ended
}

/// A row's place in its section.
#[derive(Debug, Clone, Copy)]
struct Place {
    striped: bool,
    first: bool,
    last: bool,
}

struct TaskManager {
    app_id: &'static str,
    look: Look,
    view: View,
    /// Started with the first frame, once there is a window to wake.
    sampler: Option<Sampler>,
    sample: Sample,
    story: Option<Story>,
    stuck: Vec<String>,
    problem: Option<String>,
    past: History,
    order: Order,
    sorted: Sorted,
    /// The tile whose card is open.
    detail: Option<Column>,
    find: String,
    selected: Option<Target>,
    /// The groups whose processes are shown.
    open: HashSet<String>,
    /// The pointer is over the list, so its rows keep their places.
    held: bool,
    /// The list, to give it the keyboard.
    list: Option<Response>,
    /// What a yes to the question would end, and its name.
    forcing: Option<(Target, String)>,
}

/// What a row's keys, menu and buttons do.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Do {
    SwitchTo,
    Quit,
    ForceQuit,
    Copy,
}

impl App for TaskManager {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if self.sampler.is_none() {
            let waker = ui.waker();
            self.sampler = Some(Sampler::start(self.app_id, move || waker.wake()));
        }
        self.take_news(ui);
        let compact = ui.window_size().0 < grown(&ui.theme(), COMPACT);
        let shown = self.columns(&ui.theme(), ui.window_size().0);
        ui.column().fill().children(|ui| {
            let edge = if compact { 12 } else { 20 };
            ui.column().fill().px(edge).pt(16).pb(12).children(|ui| {
                self.head(ui, compact);
                self.tiles(ui, compact);
                if let Some(column) = self.detail {
                    let tokens = self.look.tokens(ui.theme().is_dark());
                    tiles::detail(ui, tokens, column, &self.sample.machine, &self.past);
                }
                self.list(ui, &shown, edge);
            });
            self.foot(ui, edge, compact);
        });
        let asking = self.forcing.is_some();
        self.question(ui);
        // Escape steps back: from the search first, then from a tile's card.
        if !asking && ui.take_key(Key::Escape) {
            if self.find.is_empty() {
                self.detail = None;
            } else {
                self.find.clear();
            }
        }
    }
}

impl TaskManager {
    fn new(app_id: &'static str, look: Look, view: View, sampler: Option<Sampler>) -> TaskManager {
        let sorted = Sorted::in_categories(Column::of_key(&view.order));
        TaskManager {
            app_id,
            look,
            view,
            sampler,
            sample: Sample::default(),
            story: None,
            stuck: Vec::new(),
            problem: None,
            past: History::default(),
            order: Order::default(),
            sorted,
            detail: None,
            find: String::new(),
            selected: None,
            open: HashSet::new(),
            held: false,
            list: None,
            forcing: None,
        }
    }

    fn take_news(&mut self, ui: &mut Ui<'_>) {
        let Some(sampler) = &self.sampler else {
            return;
        };
        let News {
            sample,
            stuck,
            problem,
            look,
        } = sampler.news();
        self.stuck = stuck;
        if problem.is_some() {
            self.problem = problem;
        }
        if look {
            self.look = Look::read();
            self.follow(View::read());
            edel::i18n::follow("task-manager");
            let (light, dark) = self.look.themes();
            ui.set_themes(light, dark);
            ui.set_title(tr("Task Manager"));
        }
        if let Some((sample, story)) = sample {
            self.past.add(&sample.machine);
            self.order.take(&sample.groups, self.sorted, self.held);
            (self.sample, self.story) = (sample, Some(story));
            if self
                .selected
                .as_ref()
                .is_some_and(|t| self.group(t).is_none())
            {
                self.selected = None;
            }
        }
    }

    /// Shows the list as `view` has it.
    fn follow(&mut self, view: View) {
        if view.order != self.view.order && !self.sorted.together {
            self.sort_by(Sorted::in_categories(Column::of_key(&view.order)));
        }
        self.view = view;
    }

    /// The View button and its menu.
    fn view_menu(&mut self, ui: &mut Ui<'_>) {
        let mut view = self.view.clone();
        let button = ui.button(tr("View")).outline();
        let button = button.icon_end(IconName::ChevronDown).response();
        let graphics = self.graphics_told();
        let menu = ui.dropdown_menu(&button).align(Align::End);
        let chosen = menu.children(|ui| {
            let mut chosen = false;
            ui.menu_label(tr("Category order"));
            for column in COLUMNS {
                if column == Column::Graphics && !graphics {
                    continue;
                }
                let item = ui.menu_item(tiles::title(column));
                if item.checked(view.order == column.key()).clicked() {
                    (view.order, chosen) = (column.key().into(), true);
                }
            }
            ui.menu_separator();
            let item = ui.menu_item(tr("Category totals"));
            if item.checked(view.totals).clicked() {
                (view.totals, chosen) = (!view.totals, true);
            }
            let item = ui.menu_item(tr("Tiles sort the list"));
            if item.checked(view.tiles_sort).clicked() {
                (view.tiles_sort, chosen) = (!view.tiles_sort, true);
            }
            chosen
        });
        if chosen != Some(true) {
            return;
        }
        if let Some(sampler) = &self.sampler
            && let Err(problem) = view.save(&self.view, sampler.problem())
        {
            self.problem = Some(problem);
            return;
        }
        // An order chosen is one to see, also from the one list.
        if view.order != self.view.order {
            self.sort_by(Sorted::in_categories(Column::of_key(&view.order)));
        }
        self.view = view;
    }

    /// The columns there is room for.
    fn columns(&self, theme: &Theme, width: f32) -> Vec<Column> {
        if width >= grown(theme, COMPACT) {
            let room = width >= grown(theme, WIDE) && self.graphics_told();
            let fits = |c: &Column| *c != Column::Graphics || room;
            return COLUMNS.into_iter().filter(fits).collect();
        }
        let number = match self.sorted.by {
            Column::Name => Column::Processor,
            by => by,
        };
        vec![Column::Name, number]
    }

    /// Whether a driver tells which app uses its card.
    fn graphics_told(&self) -> bool {
        (self.sample.groups.iter()).any(|g| g.usage.graphics.is_some())
    }

    /// One tile for each thing the computer has, however many of them.
    fn things(&self) -> &'static [Column] {
        match self.sample.machine.cards.is_empty() {
            true => &COLUMNS[1..5],
            false => &COLUMNS[1..],
        }
    }

    fn sort_by(&mut self, sorted: Sorted) {
        self.sorted = sorted;
        self.order.sort(&self.sample.groups, sorted);
    }

    /// The group a target is, or is in.
    fn group(&self, target: &Target) -> Option<&Group> {
        self.sample.groups.iter().find(|g| match target {
            Target::Group(key) => &g.key == key,
            Target::Process(id) => g.processes.iter().any(|p| p.id == *id),
        })
    }

    fn process(&self, target: &Target) -> Option<&Process> {
        let Target::Process(id) = target else {
            return None;
        };
        let processes = &self.group(target)?.processes;
        processes.iter().find(|p| p.id == *id)
    }

    /// The name people see for a target.
    fn name(&self, target: &Target) -> String {
        match (self.process(target), self.group(target)) {
            (Some(process), _) => apps::program(&process.identity),
            (None, Some(group)) => group.name.clone(),
            (None, None) => String::new(),
        }
    }

    /// The sentence and the search field.
    fn head(&mut self, ui: &mut Ui<'_>, compact: bool) {
        let focus_find = ui.shortcut_pressed(Shortcut::command('f'));
        for (number, column) in ('1'..).zip(self.things()) {
            if ui.shortcut_pressed(Shortcut::command(number)) {
                self.toggle_detail(*column);
            }
        }
        let size = ui.theme().font_size;
        let (title, line) = match &self.story {
            Some(story) => (story.title.clone(), story.line.clone()),
            None => (tr("Looking at what is running").into(), String::new()),
        };
        let head = if compact { ui.column() } else { ui.row() };
        let list = self.list;
        let mut down = false;
        head.w_fill().gap(12).pb(12).children(|ui| {
            ui.column().w_fill().gap(3).children(|ui| {
                ui.text(&title)
                    .text_size(size + 7.0)
                    .font_weight(FontWeight(700))
                    .letter_spacing(TIGHT)
                    .aria_role(Role::Heading)
                    .aria_label(&title)
                    .truncate();
                ui.text(line).muted().truncate();
            });
            let field = if compact {
                ui.row().w_fill()
            } else {
                let wide = grown(&ui.theme(), 300.0);
                ui.row().w(wide)
            };
            field.gap(8).children(|ui| {
                let input = ui
                    .text_input(&mut self.find)
                    .placeholder(tr("Find an app"))
                    .icon(cpui::IconName::Search)
                    .clearable()
                    .aria_label(tr("Find an app"))
                    .response();
                if focus_find {
                    ui.focus(&input);
                }
                if input.focused()
                    && let Some(list) = list
                    && ui.take_key(Key::Down)
                {
                    ui.focus(&list);
                    down = true;
                }
                self.view_menu(ui);
            });
        });
        // Down goes from the search to the first app it found.
        if down {
            let groups = &self.sample.groups;
            let rows = self.order.rows(groups, &self.open, &self.find);
            self.selected = rows.iter().find_map(|row| row.target(groups));
            self.problem = None;
        }
    }

    fn toggle_detail(&mut self, column: Column) {
        if self.detail == Some(column) {
            self.detail = None;
            return;
        }
        self.detail = Some(column);
        let told = column != Column::Graphics || self.graphics_told();
        if self.view.tiles_sort && told {
            self.sort_by(Sorted::by(column));
        }
    }

    fn tiles(&mut self, ui: &mut Ui<'_>, compact: bool) {
        let mut clicked = None;
        let things = self.things();
        let rows = match (compact, things.len()) {
            (false, all) => all,
            (true, 4) => 2,
            (true, _) => 3,
        };
        for pair in things.chunks(rows) {
            ui.row().w_fill().gap(10).pb(10).children(|ui| {
                for column in pair {
                    let on = self.detail == Some(*column);
                    if tiles::tile(ui, *column, &self.sample.machine, &self.past, on) {
                        clicked = Some(*column);
                    }
                }
            });
        }
        if let Some(column) = clicked {
            self.toggle_detail(column);
        }
    }

    fn list(&mut self, ui: &mut Ui<'_>, shown: &[Column], edge: i32) {
        let rows = self.order.rows(&self.sample.groups, &self.open, &self.find);
        if rows.is_empty() && self.story.is_some() {
            ui.column().fill().items_center().pt(40).children(|ui| {
                let find = self.find.trim();
                ui.text(trf(
                    "Nothing called \"{name}\" is running.",
                    &[("name", find)],
                ))
                .muted();
            });
            (self.held, self.list) = (false, None);
            return;
        }
        let place = |target: &Target| {
            let groups = &self.sample.groups;
            rows.iter()
                .position(|r| r.target(groups).as_ref() == Some(target))
        };
        let before = self.selected.as_ref().and_then(place);
        let mut at = before;
        let mut sort = shown
            .iter()
            .position(|c| *c == self.sorted.by)
            .map(|column| {
                // The arrow points the way the numbers go.
                let down = (self.sorted.by != Column::Name) != self.sorted.reversed;
                match down {
                    true => Sort::descending(column),
                    false => Sort::ascending(column),
                }
            });
        let old_sort = sort;
        let theme = ui.theme();
        let columns: Vec<TableColumn<'_>> = (shown.iter())
            .map(|column| {
                let table = TableColumn::new(tiles::title(*column)).sortable();
                match column_width(&theme, *column) {
                    None => table.w_fill(),
                    Some(width) => table.w(width).align(Align::End),
                }
            })
            .collect();
        let mut toggled = None;
        // Every second row of a section, whatever the order: each starts anew.
        let mut nth = 0;
        let places: Vec<Place> = (rows.iter().enumerate())
            .map(|(i, row)| {
                nth = if matches!(row, Row::Heading(..)) {
                    0
                } else {
                    nth + 1
                };
                Place {
                    striped: nth > 0 && nth % 2 == 0,
                    first: nth == 1,
                    last: !(rows.get(i + 1)).is_some_and(|r| !matches!(r, Row::Heading(..))),
                }
            })
            .collect();
        let tokens = self.look.tokens(ui.theme().is_dark()).clone();
        // The table's own frame is one line on each side.
        let width = ui.window_size().0 - edge as f32 * 2.0 - 2.0;
        let mut ground = theme;
        ground.radius = tokens.radius_window as f32;
        let card = ui.column().fill().rounded(tokens.radius_window);
        let table = card.children(|ui| {
            // The toolkit writes every title bold, draws one frame around all
            // the sections and marks rows with square corners, and cannot be
            // asked for less: its own stay unseen, and `titles` and `ground`
            // draw ours in their place.
            let mut unseen = ground;
            unseen.foreground = ground.foreground.alpha(0.0);
            unseen.muted_foreground = ground.muted_foreground.alpha(0.0);
            unseen.border = ground.border.alpha(0.0);
            (unseen.muted, unseen.accent) = (ground.background, ground.background);
            let table = ui.with_theme(unseen, |ui| {
                ui.table(&columns, rows.len())
                    .h_fill()
                    .row_height(theme.row_height)
                    // One over the last column's numbers would hide them.
                    .scrollbar(Scrollbar::Scroll)
                    .selected(&mut at)
                    .sort(&mut sort)
                    .show(|cells, i| {
                        if self.row(cells, (i, &rows, places[i]), shown, (width, &ground)) {
                            toggled = Some(rows[i]);
                        }
                    })
            });
            titles(ui, shown, self.sorted);
            table
        });
        self.list = Some(table.response());
        self.held = table.hovered().is_some();

        if table.sort_changed() {
            // The toolkit's third click unsorts; ours turns round again.
            let column = sort.or(old_sort).map_or(0, |s| s.column);
            self.sort_by(self.sorted.clicked(shown[column]));
        }
        if table.changed() || at != before {
            at = at.and_then(|at| past_headings(&rows, at, before));
            let target = at.and_then(|at| rows[at].target(&self.sample.groups));
            if target != self.selected {
                (self.selected, self.problem) = (target, None);
            }
        }
        if let Some(Row::Group(g)) = toggled {
            self.set_open(g, None);
        }
        self.keys(ui, at.map(|at| rows[at]), table.activated().is_some());
        self.menu(ui, &table.response());
    }

    /// Shows or hides a group's processes; the other way round for `None`.
    fn set_open(&mut self, group: usize, open: Option<bool>) {
        let Some(group) = self.sample.groups.get(group) else {
            return;
        };
        let now = self.open.contains(&group.key);
        if open.unwrap_or(!now) && group.processes.len() > 1 {
            self.open.insert(group.key.clone());
        } else {
            self.open.remove(&group.key);
        }
    }

    /// The keys of the list, while it has the keyboard.
    fn keys(&mut self, ui: &mut Ui<'_>, row: Option<Row>, activated: bool) {
        if !self.list.is_some_and(|list| list.focused()) && !activated {
            return;
        }
        let Some(row) = row else {
            return;
        };
        match row {
            Row::Group(g) if ui.key_pressed(Key::Right) => self.set_open(g, Some(true)),
            Row::Group(g) if ui.key_pressed(Key::Left) => self.set_open(g, Some(false)),
            Row::Process(g, _) if ui.key_pressed(Key::Left) => {
                self.set_open(g, Some(false));
                self.selected = Row::Group(g).target(&self.sample.groups);
            }
            Row::Group(g) if activated => match self.sample.groups[g].section {
                Section::Apps => self.act(ui, Do::SwitchTo),
                _ => self.set_open(g, None),
            },
            _ if ui.key_pressed(Key::Delete) => self.act(ui, Do::Quit),
            _ => {}
        }
    }

    /// What may be done with what is selected, in the buttons' order.
    fn allowed(&self, target: &Target) -> Vec<Do> {
        match (target, self.group(target).map(|g| g.section)) {
            (_, None) => Vec::new(),
            (_, Some(Section::System)) => vec![Do::Copy],
            (Target::Group(_), Some(Section::Apps)) => {
                vec![Do::SwitchTo, Do::ForceQuit, Do::Quit, Do::Copy]
            }
            _ => vec![Do::ForceQuit, Do::Quit, Do::Copy],
        }
    }

    fn act(&mut self, ui: &mut Ui<'_>, action: Do) {
        let Some(target) = self.selected.clone() else {
            return;
        };
        if !self.allowed(&target).contains(&action) {
            return;
        }
        let ask = |ask| {
            if let Some(sampler) = &self.sampler {
                sampler.ask(ask);
            }
        };
        match (action, &target) {
            (Do::SwitchTo, Target::Group(key)) => ask(Ask::SwitchTo(key.clone())),
            (Do::SwitchTo, Target::Process(_)) => {}
            (Do::Quit, _) => ask(Ask::End(target, How::Ask)),
            (Do::ForceQuit, _) => {
                self.forcing = Some((target.clone(), self.name(&target)));
                ui.open_dialog(FORCE);
            }
            (Do::Copy, _) => ui.copy_text(self.about(&target)),
        }
    }

    fn menu(&mut self, ui: &mut Ui<'_>, list: &Response) {
        let Some(target) = &self.selected else {
            return;
        };
        let allowed = self.allowed(target);
        let chosen = ui.context_menu(list).children(|ui| {
            let mut chosen = None;
            for action in [Do::SwitchTo, Do::Quit, Do::ForceQuit, Do::Copy] {
                if !allowed.contains(&action) {
                    continue;
                }
                let item = ui.menu_item(label(action));
                let item = item.when(action == Do::ForceQuit, |item| item.danger());
                if item.clicked() {
                    chosen = Some(action);
                }
            }
            chosen
        });
        if let Some(action) = chosen.flatten() {
            self.act(ui, action);
        }
    }

    /// One row, `width` wide; whether its arrow was clicked.
    fn row(
        &mut self,
        cells: &mut TableRow<'_, '_>,
        (at, rows, place): (usize, &[Row], Place),
        shown: &[Column],
        (width, theme): (f32, &Theme),
    ) -> bool {
        let row = rows[at];
        let tokens = self.look.tokens(theme.is_dark());
        let (card, radius) = (colour(tokens.card), tokens.radius_window);
        let hovered = cells.response().hovered();
        // One list has no headings, so each row says what it is, where a
        // wide window has the room.
        let mark = self.sorted.together && shown.len() > 2;
        let groups = &self.sample.groups;
        let (usage, alone) = match row {
            Row::Heading(section, count) => {
                let mine = rows[at + 1..]
                    .iter()
                    .take_while(|r| !matches!(r, Row::Heading(..)));
                let usages = mine.filter_map(|r| match r {
                    Row::Group(g) => Some(&groups[*g].usage),
                    _ => None,
                });
                let all = self.view.totals.then(|| apps::total(usages));
                let small = theme.font_size - 1.0;
                for column in shown {
                    let cell = |ui: &mut Ui<'_>| {
                        // Nearer to its own card than to the one above it.
                        let height = row_height(ui);
                        let line = ui.row().w_fill().h(height).items_end().pb(8).gap(8);
                        if *column == Column::Name {
                            line.children(|ui| {
                                let (name, count) = heading(section, count);
                                ui.text(name)
                                    .text_size(small)
                                    .font_weight(FontWeight(600))
                                    .truncate();
                                ui.text(count).text_size(small).muted();
                            });
                        } else if let Some(all) = &all {
                            line.justify_end().tabular_nums(true).children(|ui| {
                                let text = value(*column, all, &self.sample.machine);
                                let pale = if text == NOTHING { 0.5 } else { 1.0 };
                                ui.text(text)
                                    .text_size(small)
                                    .text_color(theme.muted_foreground.alpha(pale))
                                    .truncate();
                            });
                        }
                    };
                    cells.cell(|ui| ui.with_theme(*theme, cell));
                }
                return false;
            }
            Row::Group(g) => (groups[g].usage, groups[g].processes.len() < 2),
            Row::Process(g, p) => (groups[g].processes[p].usage, true),
        };
        let on = self.selected.is_some() && row.target(groups) == self.selected;
        let mut arrow = false;
        for column in shown {
            if *column != Column::Name {
                let machine = &self.sample.machine;
                let last = shown.last() == Some(column);
                cells.cell(|ui| {
                    let theme = row_theme(theme, on);
                    ui.with_theme(theme, |ui| number(ui, *column, &usage, machine, (on, last)));
                });
                continue;
            }
            cells.cell(|ui| {
                let theme = row_theme(theme, on);
                let height = row_height(ui);
                let line = ui.row().w_fill().h(height).gap(8).items_center();
                line.children(|ui| {
                    // The section's card, a row at a time.
                    let top = if place.first { radius } else { 0 };
                    let bottom = if place.last { radius } else { 0 };
                    let shades = [
                        Some(card),
                        (place.striped && !on).then(|| theme.foreground.alpha(STRIPE)),
                        (hovered && !on).then(|| theme.foreground.alpha(FILL)),
                        on.then_some(theme.accent),
                    ];
                    for shade in shades.into_iter().flatten() {
                        ground(ui, width, shade, top, bottom);
                    }
                    ui.with_theme(theme, |ui| {
                        arrow = name(
                            ui,
                            &mut self.look,
                            &self.open,
                            groups,
                            row,
                            (alone, on, mark),
                        );
                    });
                });
            });
        }
        arrow
    }

    /// The line at the bottom: what is selected, and what can be done.
    fn foot(&mut self, ui: &mut Ui<'_>, edge: i32, compact: bool) {
        let tokens = self.look.tokens(ui.theme().is_dark());
        let line = colour(tokens.line);
        let mut chosen = None;
        ui.row().w_fill().h(1).bg(line).children(|_| {});
        let foot = grown(&ui.theme(), 50.0);
        ui.row()
            .w_fill()
            .h(foot)
            .px(edge)
            .gap(8)
            .items_center()
            .children(|ui| {
                let Some(target) = &self.selected else {
                    let text = match &self.problem {
                        Some(problem) => problem.as_str(),
                        None => tr("Choose an app to see what can be done with it."),
                    };
                    ui.text(text).muted().truncate();
                    return;
                };
                ui.row().w_fill().gap(8).children(|ui| {
                    ui.text(self.name(target))
                        .font_weight(FontWeight(600))
                        .truncate();
                    let (note, alarm) = self.state(target);
                    // A narrow window has room for the name alone.
                    if compact && !alarm {
                        return;
                    }
                    let danger = ui.theme().danger;
                    let note = ui.text(note).truncate();
                    if alarm {
                        note.text_color(danger);
                    } else {
                        note.muted();
                    }
                });
                for action in self.allowed(target) {
                    let button = match action {
                        Do::Copy => continue,
                        Do::SwitchTo => ui.button(label(action)).outline(),
                        Do::Quit => ui.button(label(action)).primary(),
                        Do::ForceQuit => {
                            let mut red = ui.theme();
                            red.foreground = red.danger;
                            let press =
                                |ui: &mut Ui<'_>| ui.button(label(action)).outline().clicked();
                            if ui.with_theme(red, press) {
                                chosen = Some(action);
                            }
                            continue;
                        }
                    };
                    if button.clicked() {
                        chosen = Some(action);
                    }
                }
            });
        if let Some(action) = chosen {
            self.act(ui, action);
        }
    }

    /// What to say beside a target's name, and whether it needs attention.
    fn state(&self, target: &Target) -> (String, bool) {
        if let Some(problem) = &self.problem {
            return (problem.clone(), true);
        }
        let Some(group) = self.group(target) else {
            return (String::new(), false);
        };
        if self.stuck.contains(&group.key) {
            let text = tr("It has not quit yet. It may be asking you something.");
            return (text.to_string(), true);
        }
        if group.section == Section::System {
            return (tr("Part of Edel OS").to_string(), false);
        }
        let since = match self.process(target) {
            Some(process) => process.id.started,
            None => {
                let started = group.processes.iter().map(|p| p.id.started);
                started.min().unwrap_or_default()
            }
        };
        let seconds = self.sample.machine.uptime.saturating_sub(since / TICKS);
        let time = words::duration(seconds);
        (trf("Open for {time}", &[("time", &time)]), false)
    }

    /// What Copy puts on the clipboard: names and numbers, never a command
    /// line, which can hold a password.
    fn about(&self, target: &Target) -> String {
        let told = if self.graphics_told() { 6 } else { 5 };
        let line = |name: &str, usage: &Usage| {
            let numbers: Vec<String> = (COLUMNS[1..told].iter())
                .map(|c| {
                    format!(
                        "{} {}",
                        tiles::title(*c),
                        value(*c, usage, &self.sample.machine)
                    )
                })
                .collect();
            format!("{name}: {}\n", numbers.join(", "))
        };
        let named = |p: &Process| format!("{} ({})", apps::program(&p.identity), p.id.pid);
        if let Some(process) = self.process(target) {
            return line(&named(process), &process.usage);
        }
        let Some(group) = self.group(target) else {
            return String::new();
        };
        let mut text = line(&group.name, &group.usage);
        for process in &group.processes {
            text += &line(&format!("  {}", named(process)), &process.usage);
        }
        text
    }

    /// Asks before a force quit.
    fn question(&mut self, ui: &mut Ui<'_>) {
        let Some((target, name)) = &self.forcing else {
            return;
        };
        let yes = ui
            .alert_dialog(FORCE, trf("Force {name} to quit?", &[("name", name)]))
            .description(tr("What you have not saved in it is lost."))
            .cancel(tr("Cancel"))
            .confirm(tr("Force quit"))
            .danger()
            .confirmed();
        if yes && let Some(sampler) = &self.sampler {
            sampler.ask(Ask::End(target.clone(), How::Force));
        }
        if !ui.is_dialog_open(FORCE) {
            self.forcing = None;
        }
    }
}

/// The row a selection lands on: past a heading, the way it was going.
fn past_headings(rows: &[Row], at: usize, before: Option<usize>) -> Option<usize> {
    let real = |i: &usize| !matches!(rows[*i], Row::Heading(..));
    let up = before.is_some_and(|before| at < before);
    let next = match up {
        true => (0..=at).rev().find(real),
        false => (at..rows.len()).find(real),
    };
    next.or(before.filter(|b| *b < rows.len()))
}

fn heading(section: Section, count: usize) -> (&'static str, String) {
    match section {
        Section::Apps => (tr("Apps"), count.to_string()),
        Section::Background => (tr("In the background"), count.to_string()),
        Section::System => (tr("Edel OS"), String::new()),
    }
}

fn label(action: Do) -> &'static str {
    match action {
        Do::SwitchTo => tr("Show window"),
        Do::Quit => tr("Quit"),
        Do::ForceQuit => tr("Force quit"),
        Do::Copy => tr("Copy details"),
    }
}

fn row_height(ui: &Ui<'_>) -> f32 {
    ui.theme().row_height
}

/// The columns' titles over the toolkit's own, in its table's places: the
/// one the list is sorted by strong, with its arrow, the others quiet.
fn titles(ui: &mut Ui<'_>, shown: &[Column], sorted: Sorted) {
    let t = ui.theme();
    let over = Style::row().absolute().top(1).left(1).right(1);
    let over = over.h(t.row_height).px(CELL).gap(CELL).items_center();
    ui.container(over).children(|ui| {
        for column in shown {
            let cell = match column_width(&t, *column) {
                Some(width) => ui.row().w(width).justify_end(),
                None => ui.row().w_fill(),
            };
            cell.gap(4).items_center().children(|ui| {
                let on = *column == sorted.by;
                let title = ui.text(tiles::title(*column)).text_size(t.font_size - 1.0);
                if !on {
                    title.muted().truncate();
                    return;
                }
                title.font_weight(FontWeight(600)).truncate();
                let down = (*column != Column::Name) != sorted.reversed;
                ui.icon(if down {
                    IconName::ArrowDown
                } else {
                    IconName::ArrowUp
                })
                .size(t.font_size - 1.0);
            });
        }
    });
}

/// How wide a column of numbers is; the name takes what is left.
fn column_width(theme: &Theme, column: Column) -> Option<f32> {
    match column {
        Column::Name => None,
        Column::Network => Some(grown(theme, 100.0)),
        _ => Some(grown(theme, 88.0)),
    }
}

/// The theme inside a row: on the accent while the row is selected.
fn row_theme(theme: &Theme, on: bool) -> Theme {
    let mut theme = *theme;
    if on {
        theme.foreground = theme.accent_foreground;
        theme.muted_foreground = theme.accent_foreground.alpha(0.8);
    }
    theme
}

/// What lies under a whole row, which the toolkit's table has no way to
/// ask for: a colour of its own, its corners round at the top or the bottom.
fn ground(ui: &mut Ui<'_>, width: f32, fill: cpui::Color, top: u32, bottom: u32) {
    let height = row_height(ui);
    let under = Style::row()
        .absolute()
        .left(-CELL)
        .top(0)
        .w(width)
        .h(height);
    ui.container(under.rounded_t(top).rounded_b(bottom).bg(fill))
        .children(|_| {});
}

/// The first cell: the arrow, the icon, the name and a note; whether the
/// arrow was clicked.
fn name(
    ui: &mut Ui<'_>,
    look: &mut Look,
    open: &HashSet<String>,
    groups: &[Group],
    row: Row,
    (alone, on, mark): (bool, bool, bool),
) -> bool {
    let small = ui.theme().font_size - 1.0;
    let mut arrow = false;
    let (name, note) = match row {
        Row::Heading(..) => return false,
        Row::Group(g) => {
            let group = &groups[g];
            if alone {
                ui.row().w(12).children(|_| {});
            } else {
                let icon = match open.contains(&group.key) {
                    true => "chevron-down",
                    false => "chevron-right",
                };
                let tokens = look.tokens(ui.theme().is_dark());
                let ink = if on {
                    tokens.accent_text
                } else {
                    tokens.title_text_unfocused
                };
                let (_, press) = ui.row().py(6).children_with_response(|ui| {
                    look.icon(ui, icon, 12, ink);
                });
                arrow = press.clicked();
            }
            icons::app_icon(look, ui, group, ICON);
            let note = match (group.note.is_empty(), alone) {
                (false, _) => group.note.clone(),
                (true, true) => String::new(),
                (true, false) => {
                    let n = group.processes.len().to_string();
                    trf("{n} processes", &[("n", &n)])
                }
            };
            (group.name.clone(), note)
        }
        Row::Process(g, p) => {
            let process = &groups[g].processes[p];
            ui.row().w(ICON + 20).children(|_| {});
            let program = apps::program(&process.identity);
            let note = match process.identity.comm == program {
                true => process.id.pid.to_string(),
                false => format!("{}, {}", process.identity.comm, process.id.pid),
            };
            (program, note)
        }
    };
    // An app's name is what people look for: stronger than its numbers.
    let weight = if matches!(row, Row::Group(_)) {
        500
    } else {
        400
    };
    ui.text(name).font_weight(FontWeight(weight)).truncate();
    if !note.is_empty() {
        ui.text(note).text_size(small).muted().truncate();
    }
    if let Row::Group(g) = row
        && mark
        && groups[g].section != Section::Apps
    {
        let t = ui.theme();
        let pill = ui.row().px(7).py(1).rounded(t.radius_sm);
        pill.bg(t.foreground.alpha(FILL)).children(|ui| {
            let (section, _) = heading(groups[g].section, 0);
            ui.text(section).text_size(small - 1.0).muted();
        });
    }
    arrow
}

/// A usage in words; `NOTHING` where there is none worth a number.
fn value(column: Column, usage: &Usage, machine: &Machine) -> String {
    let nothing = || NOTHING.to_string();
    match column {
        Column::Name => String::new(),
        Column::Processor if usage.processor < 0.05 => nothing(),
        Column::Processor => words::percent(usage.processor),
        Column::Memory if usage.memory == 0 => nothing(),
        Column::Memory => words::size(usage.memory),
        Column::Disk => match usage.disk {
            Some(disk) if disk >= 500 => words::rate(disk),
            _ => nothing(),
        },
        Column::Network if machine.apps_unknown => tr("unknown").to_string(),
        Column::Network => match usage.received.saturating_add(usage.sent) {
            0..500 => nothing(),
            both if usage.about => trf("about {rate}", &[("rate", &words::rate(both))]),
            both => words::rate(both),
        },
        Column::Graphics => match usage.graphics {
            Some(used) if used >= 0.05 => words::percent(used),
            _ => nothing(),
        },
    }
}

/// How warm a cell is, 0 to 1: a share of the computer for the processor
/// and the memory; for speeds, a step for each ten times faster, from
/// 100 KB/s to 100 MB/s.
fn heat(column: Column, usage: &Usage, memory: u64) -> f32 {
    let speed = |rate: u64| (rate as f32 / 1e5).max(1.0).log10() / 3.0;
    let heat = match column {
        Column::Name => 0.0,
        Column::Processor => usage.processor / 50.0,
        Column::Memory => usage.memory as f32 / memory.max(1) as f32 * 2.0,
        Column::Disk => speed(usage.disk.unwrap_or(0)),
        Column::Network => speed(usage.received.saturating_add(usage.sent)),
        Column::Graphics => usage.graphics.unwrap_or(0.0) / 100.0,
    };
    // A little use is a number, not a sign.
    if heat < BUSY { 0.0 } else { heat.min(1.0) }
}

/// One number, its whole cell warm where the use is high, as Windows' own
/// list and the sketch have it.
fn number(
    ui: &mut Ui<'_>,
    column: Column,
    usage: &Usage,
    machine: &Machine,
    (on, last): (bool, bool),
) {
    let text = value(column, usage, machine);
    let height = row_height(ui);
    let t = ui.theme();
    let heat = heat(column, usage, machine.memory_total);
    let line = ui.row().w_fill().h(height).items_center().justify_end();
    line.tabular_nums(true).children(|ui| {
        if heat > 0.0 && !on {
            let warm = ui.theme().accent.alpha(0.02 + heat * 0.3);
            let cell = Style::row().absolute().left(-CELL / 2);
            let cell = cell.right(if last { -CELL } else { -CELL / 2 });
            ui.container(cell.top(0).h(height).bg(warm))
                .children(|_| {});
        }
        let nothing = text == NOTHING;
        let unknown = column == Column::Network && machine.apps_unknown;
        let text = ui.text(text).truncate();
        if nothing {
            // In its place among the numbers, and out of their way.
            text.text_color(t.muted_foreground.alpha(0.5));
        } else if unknown {
            text.muted();
        }
    });
}

#[cfg(test)]
mod pictures;
#[cfg(test)]
mod tests;
