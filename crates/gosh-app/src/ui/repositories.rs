//! All repositories: finding, looking at and selecting them.

use super::{
    Page, ask_folder, dialogs, follow, is_tight, measure, open_folder, open_link, page,
    repositories, run, state_cell, state_line,
};
use crate::commands::{ClearSelection, GoBackup, SelectRecent, SelectShown, set_view};
use crate::model::{Model, ModelEvent};
use gosh_core::filter::{BUILTIN_PRESETS, SortKey, VisibilityFilter};
use gosh_core::format::date_part;
use gosh_core::profile::REPO_COLUMNS;
use gosh_core::types::GitHubRepo;
use gosh_services::github::Account;
use goshui::controls::{
    Button, ButtonKind, Checkbox, ContentSwitcher, ControlSize, EmptyState, Field, IconButton,
    MenuButton, OverflowMenu, SidePanel, SidePanelSize, Status, Tag, TagColor, TagSet, Tile,
    TooltipText as _,
};
use goshui::data::{Column, DataGrid, GridEvent, GridState, GridStatus, SortOrder, grid_state};
use goshui::desktop::{DescriptionList, LabelPlace};
use goshui::kit::component::input::{InputEvent, InputState};
use goshui::kit::component::scroll::Scrollbar;
use goshui::kit::{
    Action, AnyElement, App, AppContext as _, ClipboardItem, Context, Div, Entity,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, SharedString,
    Styled as _, Subscription, UniformListScrollHandle, Window, div, prelude::FluentBuilder as _,
    px, uniform_list,
};
use goshui::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use goshui::own_controls::readable;
use goshui::select::{
    IndexPath, SearchableListItem, SearchableVec, SelectEvent, SelectState, select_state,
};
use goshui::theme::{CarbonText as _, scaled, scaled_px, type_style};
use goshui::words::ActiveWords as _;
use goshui::{ActiveCarbon as _, CarbonIcon};
use std::collections::HashSet;
use std::sync::Arc;

/// One line of the table. The account is shared, so a row is small.
pub struct RepoRow {
    account: Arc<Account>,
    index: usize,
    backed_up: bool,
}

impl RepoRow {
    pub fn repo(&self) -> &GitHubRepo {
        &self.account.repos[self.index]
    }
}

/// A choice above the table: the value of the filter and its text.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    value: SharedString,
    title: SharedString,
}

impl SearchableListItem for Choice {
    type Value = SharedString;

    fn title(&self) -> SharedString {
        self.title.clone()
    }

    fn value(&self) -> &SharedString {
        &self.value
    }
}

type Choices = SearchableVec<Choice>;

const ALL: &str = "All";

fn choices(all: &'static str, values: &[String]) -> Choices {
    let first = Choice {
        value: ALL.into(),
        title: all.into(),
    };
    let rest = values.iter().map(|value| Choice {
        value: value.clone().into(),
        title: value.clone().into(),
    });
    SearchableVec::new(std::iter::once(first).chain(rest).collect::<Vec<_>>())
}

/// The first column is the name. The others are those of the profile, in
/// the same order.
const NAME: usize = 0;

fn columns(cx: &App) -> Vec<Column<RepoRow>> {
    let numbers = cx.words().numbers.clone();
    vec![
        Column::text("Repository", 232., |row: &RepoRow| {
            row.repo().full_name.clone()
        })
        .compare(|a, b| {
            let key = |row: &RepoRow| row.repo().name.to_lowercase();
            key(a).cmp(&key(b))
        })
        .draw(|row, _| {
            let repo = row.repo();
            let about = repo.description.clone().filter(|text| !text.is_empty());
            div()
                .id("name")
                .min_w_0()
                .truncate()
                .child(repo.full_name.clone())
                .when_some(about, |name, about| name.tooltip_text(about))
        })
        .primary()
        .grow(),
        Column::text("Visibility", 96., |row: &RepoRow| visibility(row.repo())),
        Column::text("Language", 120., |row: &RepoRow| {
            row.repo().language_bucket().to_string()
        }),
        Column::number("Stars", 84., |row: &RepoRow| {
            f64::from(row.repo().stargazers_count)
        })
        .format(move |row| numbers.whole(row.repo().stargazers_count as usize)),
        Column::number("Size", 100., |row: &RepoRow| row.repo().size as f64)
            .format(|row| row.repo().display_size()),
        Column::text("Updated", 112., |row: &RepoRow| {
            date_part(&row.repo().updated_at).to_string()
        })
        .compare(|a, b| a.repo().updated_at.cmp(&b.repo().updated_at)),
        Column::text("Backup", 128., |row: &RepoRow| backup_text(row.backed_up)).draw(|row, cx| {
            let sign = row.backed_up.then_some(Status::Success);
            state_cell(sign, backup_text(row.backed_up), cx)
        }),
    ]
}

fn backup_text(backed_up: bool) -> &'static str {
    if backed_up { "Backed up" } else { "Missing" }
}

fn visibility(repo: &GitHubRepo) -> &'static str {
    if repo.private { "Private" } else { "Public" }
}

fn column_of(sort: SortKey) -> usize {
    match sort {
        SortKey::Name => NAME,
        SortKey::Stars => 3,
        SortKey::Size => 4,
        SortKey::Updated => 5,
    }
}

fn sort_of(column: usize) -> Option<SortKey> {
    SortKey::ALL
        .into_iter()
        .find(|sort| column_of(*sort) == column)
}

const TILE_WIDTH: f32 = 300.;
const TILE_HEIGHT: f32 = 144.;
const GAP: f32 = 12.;

pub struct RepositoriesPage {
    model: Entity<Model>,
    pub grid: Entity<GridState<RepoRow>>,
    pub search: Entity<InputState>,
    owner: Entity<SelectState<Choices>>,
    language: Entity<SelectState<Choices>>,
    visibility: Entity<SelectState<Choices>>,
    /// The repository in the panel. It stays while the panel slides out.
    detail: Option<i64>,
    pub detail_open: bool,
    /// In a tight window, the choices beside the search are behind a button.
    pub filters_open: bool,
    tiles: UniformListScrollHandle,
    tiles_width: Pixels,
    /// What the table shows now, to notice what has changed.
    shown: HashSet<i64>,
    lists: (Vec<String>, Vec<String>),
    _subscriptions: Vec<Subscription>,
}

impl RepositoriesPage {
    pub fn new(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let grid = grid_state(
            columns(cx),
            |row: &RepoRow| row.repo().id as u64,
            Vec::new(),
            window,
            cx,
        );
        let search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search\u{2026} lang:Rust is:private stars:>5 pushed:<30d")
                .clean_on_escape()
        });
        let first = Some(IndexPath::default().row(0));
        let owner = select_state(choices("All owners", &[]), first, window, cx);
        let language = select_state(choices("All languages", &[]), first, window, cx);
        let kinds = ["Public".to_string(), "Private".to_string()];
        let visibility = select_state(choices("Public and private", &kinds), first, window, cx);
        let subscriptions = vec![
            follow(&model, cx),
            cx.observe_in(&model, window, |this, _, window, cx| this.sync(window, cx)),
            cx.subscribe_in(&model, window, |this, _, event, window, cx| {
                if matches!(event, ModelEvent::QueryReplaced) {
                    this.show_query(window, cx);
                }
            }),
            cx.subscribe(&grid, Self::on_grid),
            // The tiles have the order of the table.
            cx.observe(&grid, |_, _, cx| cx.notify()),
            cx.subscribe(&search, |this, search, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = search.read(cx).value().to_string();
                    this.model.update(cx, |model, cx| {
                        if model.query.search != text {
                            model.change_query(|query| query.search = text, cx);
                        }
                    });
                }
            }),
            cx.subscribe(&owner, |this, _, event: &SelectEvent<Choices>, cx| {
                let SelectEvent::Confirm(owner) = event;
                let owner = owner.clone().unwrap_or_else(|| ALL.into()).to_string();
                this.model.update(cx, |model, cx| {
                    model.change_query(|query| query.owner = owner, cx);
                });
            }),
            cx.subscribe(&language, |this, _, event: &SelectEvent<Choices>, cx| {
                let SelectEvent::Confirm(language) = event;
                let language = language.clone().unwrap_or_else(|| ALL.into()).to_string();
                this.model.update(cx, |model, cx| {
                    model.change_query(|query| query.language = language, cx);
                });
            }),
            cx.subscribe(&visibility, |this, _, event: &SelectEvent<Choices>, cx| {
                let SelectEvent::Confirm(kind) = event;
                let kind = VisibilityFilter::ALL
                    .into_iter()
                    .find(|known| Some(known.label()) == kind.as_deref())
                    .unwrap_or_default();
                this.model.update(cx, |model, cx| {
                    model.change_query(|query| query.visibility = kind, cx);
                });
            }),
        ];
        let mut this = Self {
            model,
            grid,
            search,
            owner,
            language,
            visibility,
            detail: None,
            detail_open: false,
            filters_open: false,
            tiles: UniformListScrollHandle::new(),
            tiles_width: px(0.),
            shown: HashSet::new(),
            lists: Default::default(),
            _subscriptions: subscriptions,
        };
        this.show_query(window, cx);
        this.sync(window, cx);
        this
    }

    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |search, cx| search.focus(window, cx));
    }

    /// Brings the table up to date with the model. Each part only when it
    /// differs: a table of thousands of rows sorts and filters again after
    /// every change.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let model = self.model.clone();
        let model = model.read(cx);
        let account = model.shared_account();
        let status = if account.is_none() && model.is_signing_in() {
            GridStatus::Loading
        } else {
            GridStatus::Ready
        };
        let shown = (self.shown != model.shown).then(|| model.shown.clone());
        let backed_up = &model.backed_up;
        let grid = self.grid.read(cx);
        let same_account = match (&account, grid.rows().first()) {
            (Some(account), Some(row)) => Arc::ptr_eq(account, &row.account),
            (Some(account), None) => account.repos.is_empty(),
            (None, row) => row.is_none(),
        };
        let same_rows = same_account
            && grid
                .rows()
                .iter()
                .all(|row| row.backed_up == backed_up.contains(&row.repo().id));
        let rows = (!same_rows).then(|| {
            let account = account.into_iter();
            let rows = account.flat_map(|account| {
                (0..account.repos.len()).map(move |index| (account.clone(), index))
            });
            rows.map(|(account, index)| RepoRow {
                backed_up: backed_up.contains(&account.repos[index].id),
                account,
                index,
            })
            .collect::<Vec<_>>()
        });
        let hidden: Vec<bool> = REPO_COLUMNS
            .iter()
            .map(|column| {
                !model
                    .settings()
                    .repo_columns
                    .iter()
                    .any(|shown| shown == column)
            })
            .collect();
        let selected = model.selected.clone();
        let lists = (model.owners.clone(), model.languages.clone());
        let query = (model.query.owner.clone(), model.query.language.clone());

        if let Some(shown) = &shown {
            self.shown.clone_from(shown);
        }
        self.grid.update(cx, |grid, cx| {
            if let Some(rows) = rows {
                grid.update_rows(|old| *old = rows, cx);
            }
            if let Some(shown) = shown {
                grid.set_filter_by(move |row: &RepoRow| shown.contains(&row.repo().id), cx);
            }
            if *grid.status() != status {
                grid.set_status(status, cx);
            }
            for (index, hidden) in hidden.into_iter().enumerate() {
                if grid.is_column_hidden(index + 1) != hidden {
                    grid.set_column_hidden(index + 1, hidden, cx);
                }
            }
            let rows: Vec<usize> = grid
                .rows()
                .iter()
                .enumerate()
                .filter(|(_, row)| selected.contains(&row.repo().id))
                .map(|(index, _)| index)
                .collect();
            grid.select_rows(rows, cx);
        });
        if self.lists != lists {
            self.owner.update(cx, |owner, cx| {
                owner.set_items(choices("All owners", &lists.0), window, cx);
                owner.set_selected_value(&query.0.into(), window, cx);
            });
            self.language.update(cx, |language, cx| {
                language.set_items(choices("All languages", &lists.1), window, cx);
                language.set_selected_value(&query.1.into(), window, cx);
            });
            self.lists = lists;
        }
        if let Some(id) = self.detail
            && self.model.read(cx).repo(id).is_none()
        {
            self.detail = None;
            self.detail_open = false;
        }
    }

    /// Something else than these fields changed the filter.
    fn show_query(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.model.read(cx).query.clone();
        self.search
            .update(cx, |search, cx| search.set_value(query.search, window, cx));
        let kind: SharedString = query.visibility.label().into();
        for (state, value) in [
            (&self.owner, query.owner.into()),
            (&self.language, query.language.into()),
            (&self.visibility, kind),
        ] {
            state.update(cx, |state, cx| state.set_selected_value(&value, window, cx));
        }
        let order = if query.descending {
            SortOrder::Descending
        } else {
            SortOrder::Ascending
        };
        let sort = Some((column_of(query.sort), order));
        self.grid.update(cx, |grid, cx| {
            if grid.sorting() != sort {
                grid.sort_by(sort, cx);
            }
        });
    }

    fn on_grid(
        &mut self,
        grid: Entity<GridState<RepoRow>>,
        event: &GridEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            GridEvent::Selected => {
                let grid = grid.read(cx);
                let rows = grid.rows().iter().enumerate();
                let selected = rows
                    .filter(|(index, _)| grid.is_selected(*index))
                    .map(|(_, row)| row.repo().id)
                    .collect();
                self.model
                    .update(cx, |model, cx| model.select(selected, cx));
            }
            GridEvent::Activated { row, .. } => {
                let id = grid.read(cx).rows().get(*row).map(|row| row.repo().id);
                if let Some(id) = id {
                    self.show_detail(id, cx);
                }
            }
            GridEvent::Sorted => {
                let sorting = grid.read(cx).sorting();
                // The other columns have no word in the presets.
                if let Some((column, order)) = sorting
                    && let Some(sort) = sort_of(column)
                {
                    let descending = order == SortOrder::Descending;
                    self.model
                        .update(cx, |model, cx| model.set_order(sort, descending, cx));
                }
            }
            GridEvent::ColumnsChanged => {
                let grid = grid.read(cx);
                let visible: Vec<bool> = (1..=REPO_COLUMNS.len())
                    .map(|column| !grid.is_column_hidden(column))
                    .collect();
                self.model.update(cx, |model, cx| {
                    for (column, visible) in REPO_COLUMNS.iter().zip(visible) {
                        let known = model.settings().repo_columns.iter().any(|c| c == column);
                        if known != visible {
                            model.set_column(column, visible, cx);
                        }
                    }
                });
            }
            _ => {}
        }
    }

    pub fn show_detail(&mut self, id: i64, cx: &mut Context<Self>) {
        self.detail = Some(id);
        self.detail_open = true;
        cx.notify();
    }

    // -----------------------------------------------------------------
    // Above the table
    // -----------------------------------------------------------------

    fn presets(&self, cx: &App) -> MenuButton {
        let model = self.model.clone();
        let label = model.read(cx).filter_preset.clone();
        MenuButton::new("presets", label.unwrap_or_else(|| "Presets".to_string()))
            .kind(ButtonKind::Ghost)
            .size(ControlSize::Medium)
            .menu(move |menu, _, cx| {
                let now = model.read(cx);
                let current = now.filter_preset.clone();
                let own: Vec<String> = now
                    .settings()
                    .filter_presets
                    .iter()
                    .map(|preset| preset.name.clone())
                    .collect();
                let can_delete = now.own_filter_preset().map(str::to_string);
                let entry = |name: String| {
                    let (model, preset) = (model.clone(), name.clone());
                    PopupMenuItem::new(name.clone())
                        .checked(current.as_deref() == Some(name.as_str()))
                        .on_click(move |_, _, cx| {
                            model.update(cx, |model, cx| model.apply_filter_preset(&preset, cx));
                        })
                };
                let mut menu = menu.label("Built in");
                for preset in BUILTIN_PRESETS {
                    menu = menu.item(entry(preset.name.to_string()));
                }
                if !own.is_empty() {
                    menu = menu.separator().label("Yours");
                    for name in own {
                        menu = menu.item(entry(name));
                    }
                }
                let save = model.clone();
                menu = menu.separator().item(
                    PopupMenuItem::new("Save as preset\u{2026}")
                        .icon(CarbonIcon::Save)
                        .on_click(move |_, window, cx| save_preset(&save, window, cx)),
                );
                if let Some(name) = can_delete {
                    let model = model.clone();
                    menu = menu.item(
                        PopupMenuItem::new(format!("Delete \u{201c}{name}\u{201d}"))
                            .icon(CarbonIcon::TrashCan)
                            .danger(true)
                            .on_click(move |_, _, cx| {
                                model.update(cx, |model, cx| model.delete_filter_preset(cx));
                            }),
                    );
                }
                menu
            })
    }

    fn column_choice(&self) -> impl IntoElement + use<> {
        let model = self.model.clone();
        IconButton::new("columns", CarbonIcon::Column, "Columns")
            .dropdown_menu(move |menu, _, cx| column_entries(menu, &model, cx))
    }

    /// Everything about the list, for windows without room for it.
    fn more(&self, tiles: bool, cx: &Context<Self>) -> OverflowMenu {
        let model = self.model.read(cx);
        let (none_shown, none_selected) = (model.shown.is_empty(), model.selected.is_empty());
        let (view, columns) = (self.model.clone(), self.model.clone());
        let entry = |label: &'static str, action: Box<dyn Action>| {
            PopupMenuItem::new(label).on_click(move |_, window, cx| {
                window.dispatch_action(action.boxed_clone(), cx);
            })
        };
        OverflowMenu::new("more", "View and selection")
            .size(ControlSize::Medium)
            .align_end()
            .menu(move |mut menu, _, cx| {
                for (label, word, current) in [("Table", "table", !tiles), ("Tiles", "grid", tiles)]
                {
                    let view = view.clone();
                    menu = menu.item(PopupMenuItem::new(label).checked(current).on_click(
                        move |_, _, cx| view.update(cx, |model, cx| set_view(model, word, cx)),
                    ));
                }
                menu = menu
                    .separator()
                    .item(entry("Select all shown", Box::new(SelectShown)).disabled(none_shown))
                    .item(
                        entry("Select pushed in 30 days", Box::new(SelectRecent))
                            .disabled(none_shown),
                    )
                    .item(
                        entry("Clear selection", Box::new(ClearSelection)).disabled(none_selected),
                    );
                if tiles {
                    menu
                } else {
                    column_entries(menu.separator().label("Columns"), &columns, cx)
                }
            })
    }

    fn backup_button(&self, short: bool, cx: &Context<Self>) -> Button {
        let selected = self.model.read(cx).selected.len();
        let label = match selected {
            0 => "Back up\u{2026}".to_string(),
            count if short => format!("Back up {count}\u{2026}"),
            count => format!("Back up {}\u{2026}", repositories(count, cx)),
        };
        Button::new("configure", label)
            .size(ControlSize::Medium)
            .icon(CarbonIcon::Archive)
            .disabled(selected == 0)
            .on_click(run(GoBackup))
    }

    fn actions(
        &self,
        tiles: bool,
        tight: bool,
        short: bool,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        if tight {
            return vec![
                self.more(tiles, cx).into_any_element(),
                self.backup_button(true, cx).into_any_element(),
            ];
        }
        let view = self.model.clone();
        let mut actions = vec![
            div()
                .w(scaled(168.))
                .child(
                    ContentSwitcher::new("view", "View")
                        .size(ControlSize::Medium)
                        .option("Table")
                        .option("Tiles")
                        .selected(usize::from(tiles))
                        .on_select(move |index, _, cx| {
                            let word = if index == 1 { "grid" } else { "table" };
                            view.update(cx, |model, cx| set_view(model, word, cx));
                        }),
                )
                .into_any_element(),
            self.presets(cx).into_any_element(),
        ];
        if !tiles {
            actions.push(self.column_choice().into_any_element());
        }
        actions.push(self.backup_button(short, cx).into_any_element());
        actions
    }

    fn filters(&self, tight: bool, cx: &Context<Self>) -> Div {
        let loading = self.model.read(cx).account.is_none();
        let clear = self.model.clone();
        let choice = |field: Field| {
            field
                .hide_label()
                .size(ControlSize::Medium)
                .disabled(loading)
        };
        div()
            .w_full()
            .flex_none()
            .px(scaled(16.))
            .pt(scaled(if tight { 8. } else { 12. }))
            .when(tight, |row| row.pb(scaled(8.)))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(scaled(8.))
            .child(
                div().flex_1().min_w(scaled(220.)).child(
                    Field::search("Search repositories", &self.search)
                        .hide_label()
                        .size(ControlSize::Medium),
                ),
            )
            .when(tight, |row| {
                let label = if self.filters_open {
                    "Fewer filters"
                } else {
                    "More filters"
                };
                row.child(
                    IconButton::new("more-filters", CarbonIcon::Filter, label)
                        .size(ControlSize::Medium)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.filters_open = !this.filters_open;
                            cx.notify();
                        })),
                )
            })
            .when(!tight || self.filters_open, |row| {
                row.child(
                    div()
                        .w(scaled(144.))
                        .child(choice(Field::dropdown("Owner", &self.owner))),
                )
                .child(
                    div()
                        .w(scaled(152.))
                        .child(choice(Field::dropdown("Language", &self.language))),
                )
                .child(
                    div()
                        .w(scaled(168.))
                        .child(choice(Field::dropdown("Visibility", &self.visibility))),
                )
            })
            .when(tight && self.filters_open, |row| {
                row.child(self.presets(cx)).child(
                    Button::new("clear-filter", "Clear filter")
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Medium)
                        .disabled(!self.model.read(cx).is_filtered())
                        .on_click(move |_, _, cx| {
                            clear.update(cx, |model, cx| model.clear_filter(cx));
                        }),
                )
            })
    }

    /// What the filter shows, what is selected, and changing both.
    fn selection(&self, cx: &Context<Self>) -> Div {
        let model = self.model.read(cx);
        let (shown, selected) = (model.shown.len(), model.selected.len());
        let hidden = model.selected.difference(&model.shown).count();
        let mut text = format!("{selected} selected");
        if hidden > 0 {
            text += &format!(", {hidden} of them hidden by the filter");
        }
        let small = |id: &'static str, label: &'static str| {
            Button::new(id, label)
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Small)
        };
        let clear = self.model.clone();
        div()
            .w_full()
            .flex_none()
            .px(scaled(16.))
            .py(scaled(8.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(scaled(4.))
            .child(
                readable("selection", text)
                    .mr(scaled(12.))
                    .text_color(cx.carbon().text_secondary),
            )
            .child(
                small("select-shown", "Select all shown")
                    .disabled(shown == 0)
                    .on_click(run(SelectShown)),
            )
            .child(
                small("select-recent", "Select pushed in 30 days")
                    .disabled(shown == 0)
                    .on_click(run(SelectRecent)),
            )
            .child(
                small("clear-selection", "Clear selection")
                    .disabled(selected == 0)
                    .on_click(run(ClearSelection)),
            )
            .when(model.is_filtered(), |row| {
                row.child(
                    small("clear-filter", "Clear filter")
                        .icon(CarbonIcon::FilterRemove)
                        .on_click(move |_, _, cx| {
                            clear.update(cx, |model, cx| model.clear_filter(cx));
                        }),
                )
            })
    }

    // -----------------------------------------------------------------
    // The repositories
    // -----------------------------------------------------------------

    fn nothing(&self, cx: &App) -> (&'static str, &'static str) {
        if self.model.read(cx).repos().is_empty() {
            (
                "No repositories found",
                "This account has none that the token may read.",
            )
        } else {
            (
                "No repositories match your filters",
                "Change the search, or clear the filter.",
            )
        }
    }

    fn table(&self, cx: &Context<Self>) -> DataGrid<RepoRow> {
        let (title, text) = self.nothing(cx);
        let (page, grid) = (cx.entity(), self.grid.clone());
        DataGrid::new("Repositories", &self.grid)
            .checkboxes()
            .activate_on_click()
            .on_background()
            .empty(CarbonIcon::Catalog, title, text)
            .context_menu(move |row, menu, _, cx| {
                let id = grid.read(cx).rows().get(row).map(|row| row.repo().id);
                match id {
                    Some(id) => page.read(cx).menu(id, menu, cx),
                    None => menu,
                }
            })
    }

    /// What can be done with one repository.
    fn menu(&self, id: i64, menu: PopupMenu, cx: &App) -> PopupMenu {
        let model = self.model.read(cx);
        let Some(repo) = model.repo(id) else {
            return menu;
        };
        let backed_up = model.backed_up.contains(&id);
        let selected = model.selected.contains(&id);
        let (url, clone, path) = (
            repo.html_url.clone(),
            repo.clone_url.clone(),
            model.local_path(repo),
        );
        let (toggle, link, folder, restore) = (
            self.model.clone(),
            self.model.clone(),
            self.model.clone(),
            self.model.clone(),
        );
        let label = if selected {
            "Deselect"
        } else {
            "Select for backup"
        };
        menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
            toggle.update(cx, |model, cx| model.toggle_selected(id, cx));
        }))
        .separator()
        .item(
            PopupMenuItem::new("Open on GitHub")
                .icon(CarbonIcon::Launch)
                .on_click(move |_, _, cx| open_link(&url, &link, cx)),
        )
        .item(
            PopupMenuItem::new("Copy clone URL")
                .icon(CarbonIcon::Copy)
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(clone.clone()));
                }),
        )
        .separator()
        .item(
            PopupMenuItem::new("Open backup folder")
                .icon(CarbonIcon::FolderOpen)
                .disabled(!backed_up)
                .on_click(move |_, _, cx| open_folder(&path, &folder, cx)),
        )
        .item(
            PopupMenuItem::new("Restore to\u{2026}")
                .icon(CarbonIcon::Reset)
                .disabled(!backed_up || model.is_restoring())
                .on_click(move |_, window, cx| restore_to(id, &restore, window, cx)),
        )
    }

    fn tiles(&self, cx: &mut Context<Self>) -> Div {
        let grid = self.grid.read(cx);
        let count = grid.visible_len();
        if count == 0 {
            let (title, text) = self.nothing(cx);
            return div().size_full().p(scaled(24.)).child(EmptyState::new(
                CarbonIcon::Catalog,
                title,
                text,
            ));
        }
        let step = scaled_px(TILE_WIDTH + GAP, cx);
        let columns = ((self.tiles_width / step).floor() as usize).max(1);
        let page = cx.entity();
        div()
            .relative()
            .size_full()
            // How many fit side by side is known once this is laid out.
            .child(measure(&page, |page| &mut page.tiles_width))
            .child(
                uniform_list(
                    "tiles",
                    count.div_ceil(columns),
                    cx.processor(
                        move |this: &mut Self, range: std::ops::Range<usize>, _, cx| {
                            range
                                .map(|line| {
                                    let places = line * columns..(line + 1) * columns;
                                    div()
                                        .w_full()
                                        .h(scaled(TILE_HEIGHT + GAP))
                                        .px(scaled(16.))
                                        .flex()
                                        .gap(scaled(GAP))
                                        .children(places.map(|place| this.tile(place, cx)))
                                })
                                .collect::<Vec<_>>()
                        },
                    ),
                )
                .track_scroll(&self.tiles)
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .child(Scrollbar::vertical(&self.tiles)),
            )
    }

    fn tile(&self, place: usize, cx: &Context<Self>) -> Div {
        let grid = self.grid.read(cx);
        let slot = div().relative().flex_1().min_w_0().h(scaled(TILE_HEIGHT));
        let Some(row) = grid.row_at(place).and_then(|row| grid.rows().get(row)) else {
            return slot;
        };
        let repo = row.repo();
        let id = repo.id;
        let selected = self.model.read(cx).selected.contains(&id);
        let carbon = cx.carbon();
        let stars = cx.words().numbers.whole(repo.stargazers_count as usize);
        let facts = [
            repo.language_bucket().to_string(),
            format!("\u{2605} {stars}"),
            repo.display_size(),
            visibility(repo).to_string(),
        ];
        let page = cx.entity();
        let model = self.model.clone();
        let state = backup_text(row.backed_up).to_lowercase();
        let label = format!("Details of {}, {state}", repo.full_name);
        slot.child(
            Tile::new(("tile", id as u64))
                .h(scaled(TILE_HEIGHT))
                // The checkbox says the rest. `selected` has a sign of its
                // own at the same place.
                .when(selected, |tile| tile.border_color(carbon.border_inverse))
                .on_click(label, move |_, cx| {
                    page.update(cx, |page, cx| page.show_detail(id, cx));
                })
                .child(
                    div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .gap(scaled(4.))
                        .child(
                            div()
                                .pr(scaled(32.))
                                .truncate()
                                .type_style(type_style::HEADING_COMPACT_01)
                                .child(repo.name.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .line_clamp(2)
                                .text_color(carbon.text_secondary)
                                .child(repo.description.clone().unwrap_or_default()),
                        )
                        .child(
                            div()
                                .truncate()
                                .type_style(type_style::LABEL_01)
                                .text_color(carbon.text_secondary)
                                .child(facts.join(" \u{b7} ")),
                        )
                        .child(state_cell(
                            row.backed_up.then_some(Status::Success),
                            backup_text(row.backed_up),
                            cx,
                        )),
                ),
        )
        // Beside the tile and not in it: a control in a control cannot be
        // reached with the keyboard.
        .child(
            div().absolute().top(scaled(12.)).right(scaled(12.)).child(
                Checkbox::new(("select", id as u64), format!("Select {}", repo.full_name))
                    .hide_label()
                    .checked(selected)
                    .on_change(move |_, _, cx| {
                        model.update(cx, |model, cx| model.toggle_selected(id, cx));
                    }),
            ),
        )
    }

    // -----------------------------------------------------------------
    // One repository
    // -----------------------------------------------------------------

    fn detail(&self, cx: &Context<Self>) -> SidePanel {
        let page = cx.entity();
        let model = self.model.read(cx);
        let repo = self.detail.and_then(|id| model.repo(id));
        let title = repo.map_or_else(|| "Repository".to_string(), |repo| repo.name.clone());
        let panel = SidePanel::new("repository", title)
            .size(SidePanelSize::Medium)
            .open(self.detail_open && repo.is_some())
            .on_close(move |_, cx| {
                page.update(cx, |page, cx| {
                    page.detail_open = false;
                    cx.notify();
                });
            });
        let Some(repo) = repo else {
            return panel;
        };
        let id = repo.id;
        let backed_up = model.backed_up.contains(&id);
        let selected = model.selected.contains(&id);
        let path = model.local_path(repo);
        let carbon = cx.carbon();
        let (toggle, link, folder, restore) = (
            self.model.clone(),
            self.model.clone(),
            self.model.clone(),
            self.model.clone(),
        );
        let url = repo.html_url.clone();
        let description = repo
            .description
            .clone()
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| "No description.".to_string());
        let date = |iso: &str| date_part(iso).to_string();
        let mut kinds = TagSet::new("kinds", "Kind").small().tag(
            visibility(repo),
            if repo.private {
                TagColor::Purple
            } else {
                TagColor::Gray
            },
        );
        if repo.fork {
            kinds = kinds.tag("Fork", TagColor::Teal);
        }
        if repo.archived {
            kinds = kinds.tag("Archived", TagColor::WarmGray);
        }
        let license = repo.license_label();
        let whole = |number: u32| cx.words().numbers.whole(number as usize);
        let mut facts = DescriptionList::new("facts", "Facts")
            .labels(LabelPlace::Beside)
            .item("Language", repo.language_bucket().to_string())
            .item("Stars", whole(repo.stargazers_count))
            .item("Forks", whole(repo.forks_count))
            .item("Size", repo.display_size())
            .item("Default branch", repo.default_branch.clone());
        if let Some(license) = license {
            facts = facts.item("License", license);
        }
        facts = facts
            .item("Created", date(&repo.created_at))
            .item("Updated", date(&repo.updated_at))
            .item("Pushed", date(repo.pushed_at.as_deref().unwrap_or("")))
            .copyable("Clone URL", repo.clone_url.clone())
            .copyable("Folder", path.display().to_string());
        let backup = div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(scaled(8.))
            .child(
                state_line(
                    "backup-state",
                    Some(if backed_up {
                        Status::Success
                    } else {
                        Status::Info
                    }),
                    if backed_up {
                        "Backed up"
                    } else {
                        "Not backed up"
                    },
                    cx,
                )
                .flex_1(),
            )
            .when(backed_up, |row| {
                row.child(
                    Button::new("open-folder", "Open folder")
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Small)
                        .icon(CarbonIcon::FolderOpen)
                        .on_click(move |_, _, cx| open_folder(&path, &folder, cx)),
                )
                .child(
                    Button::new("restore", "Restore to\u{2026}")
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Small)
                        .icon(CarbonIcon::Reset)
                        .loading(model.is_restoring())
                        .on_click(move |_, window, cx| restore_to(id, &restore, window, cx)),
                )
            });
        panel
            .label(repo.owner.login.clone())
            .button(
                Button::new("open-github", "Open on GitHub")
                    .kind(ButtonKind::Secondary)
                    .icon(CarbonIcon::Launch)
                    .on_click(move |_, _, cx| open_link(&url, &link, cx)),
            )
            .button(
                Button::new(
                    "toggle-selected",
                    if selected {
                        "Deselect"
                    } else {
                        "Select for backup"
                    },
                )
                .on_click(move |_, _, cx| {
                    toggle.update(cx, |model, cx| model.toggle_selected(id, cx));
                }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(scaled(20.))
                    .child(readable("description", description).text_color(carbon.text_secondary))
                    .child(kinds)
                    .child(backup)
                    .child(facts)
                    .when(!repo.topics.is_empty(), |content| {
                        content.child(div().flex().flex_wrap().gap(scaled(4.)).children(
                            repo.topics.iter().map(|topic| {
                                Tag::new(SharedString::from(topic.clone()), topic.clone())
                                    .color(TagColor::Outline)
                                    .small()
                            }),
                        ))
                    }),
            )
    }
}

/// One entry with a check mark for each column that can be hidden.
fn column_entries(mut menu: PopupMenu, model: &Entity<Model>, cx: &App) -> PopupMenu {
    let shown = model.read(cx).settings().repo_columns.clone();
    for column in REPO_COLUMNS {
        let visible = shown.iter().any(|shown| shown == column);
        let model = model.clone();
        menu = menu.item(
            PopupMenuItem::new(column)
                .checked(visible)
                // One of them always stays.
                .disabled(visible && shown.len() == 1)
                .on_click(move |_, _, cx| {
                    model.update(cx, |model, cx| model.set_column(column, !visible, cx));
                }),
        );
    }
    menu
}

fn restore_to(id: i64, model: &Entity<Model>, window: &mut Window, cx: &mut App) {
    let target = model.clone();
    ask_folder(
        "Select folder to restore into",
        model,
        window,
        cx,
        move |folder, _, cx| {
            target.update(cx, |model, cx| model.restore(id, folder, cx));
        },
    );
}

fn save_preset(model: &Entity<Model>, window: &mut Window, cx: &mut App) {
    let name = model
        .read(cx)
        .own_filter_preset()
        .unwrap_or_default()
        .to_string();
    let model = model.clone();
    dialogs::ask_name(
        dialogs::NameDialog {
            title: "Save the filter as a preset",
            label: "Name",
            helper: "Keeps the search, the choices and the order.".into(),
            name: name.into(),
        },
        window,
        cx,
        move |name, _, cx| {
            let saved = model.update(cx, |model, cx| model.save_filter_preset(name, cx));
            saved.map_err(|error| error.text().into())
        },
    );
}

impl Render for RepositoriesPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tight = is_tight(window, cx);
        let model = self.model.read(cx);
        let tiles = model.settings().repo_view_mode == "grid";
        let (shown, all) = (model.shown.len(), model.repos().len());
        let state = if model.account.is_none() {
            String::new()
        } else if shown == all {
            repositories(all, cx)
        } else {
            format!("{shown} of {}", repositories(all, cx))
        };
        let short = window.viewport_size().width < scaled_px(1100., cx);
        let actions = self.actions(tiles, tight, short, cx);
        let list = if tiles {
            self.tiles(cx).into_any_element()
        } else {
            self.table(cx).into_any_element()
        };
        let content = div()
            .relative()
            .overflow_hidden()
            .size_full()
            .flex()
            .flex_col()
            .child(self.filters(tight, cx))
            // The bar at the bottom says how many are selected.
            .when(!tight, |content| content.child(self.selection(cx)))
            .child(div().flex_1().min_h_0().w_full().child(list))
            .child(self.detail(cx));
        page(Page::Repositories, state, actions, content, cx)
    }
}
