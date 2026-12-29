//! The repositories: filter, presets, selection, and which of them have
//! a backup on this computer.

use super::{Level, Model, ModelEvent, Note, guarded};
use gosh_core::filter::{
    BUILTIN_PRESETS, RECENT_PUSH_WINDOW_SECS, RepoQuery, SortKey, VisibilityFilter, filter_repos,
    pushed_within,
};
use gosh_core::format::parse_iso_unix;
use gosh_core::plan::backed_up_ids;
use gosh_core::profile::{FilterPreset, REPO_COLUMNS};
use gosh_core::types::GitHubRepo;
use gosh_services::timeutil::now_unix;
use goshui::kit::{AppContext as _, Context};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterPresetError {
    NoName,
    BuiltIn,
}

impl FilterPresetError {
    pub fn text(self) -> &'static str {
        match self {
            Self::NoName => "Enter a name for the preset.",
            Self::BuiltIn => "A built-in preset has this name.",
        }
    }
}

impl Model {
    pub fn repos(&self) -> &[GitHubRepo] {
        self.account.as_ref().map_or(&[], |account| &account.repos)
    }

    pub fn repo(&self, id: i64) -> Option<&GitHubRepo> {
        self.repos().iter().find(|repo| repo.id == id)
    }

    /// Where the backup of a repository is, or will be.
    pub fn local_path(&self, repo: &GitHubRepo) -> PathBuf {
        gosh_core::plan::plan(std::slice::from_ref(repo), &self.options)
            .into_iter()
            .next()
            .map(|planned| planned.path)
            .unwrap_or_default()
    }

    /// Repositories with a push after the last backup.
    pub fn changed_since_backup(&self) -> Option<usize> {
        let last = parse_iso_unix(&self.profile.backup_history.first()?.date())?;
        let changed = self.repos().iter().filter(|repo| {
            let pushed = repo.pushed_at.as_deref().and_then(parse_iso_unix);
            pushed.is_some_and(|pushed| pushed > last)
        });
        Some(changed.count())
    }

    // -----------------------------------------------------------------
    // Filter
    // -----------------------------------------------------------------

    pub(super) fn refilter(&mut self) {
        self.shown = filter_repos(self.repos(), &self.query, now_unix(), Some(&self.backed_up))
            .iter()
            .map(|repo| repo.id)
            .collect();
    }

    /// People changed the filter, so it is not the preset any more.
    pub fn change_query(&mut self, change: impl FnOnce(&mut RepoQuery), cx: &mut Context<Self>) {
        change(&mut self.query);
        self.filter_preset = None;
        self.refilter();
        cx.notify();
    }

    /// The order does not change what is shown.
    pub fn set_order(&mut self, sort: SortKey, descending: bool, cx: &mut Context<Self>) {
        if (self.query.sort, self.query.descending) != (sort, descending) {
            (self.query.sort, self.query.descending) = (sort, descending);
            cx.notify();
        }
    }

    pub fn is_filtered(&self) -> bool {
        !self.query.search.trim().is_empty()
            || self.query.owner != "All"
            || self.query.language != "All"
            || self.query.visibility != VisibilityFilter::All
    }

    pub fn clear_filter(&mut self, cx: &mut Context<Self>) {
        self.query = RepoQuery {
            sort: self.query.sort,
            descending: self.query.descending,
            ..RepoQuery::default()
        };
        self.filter_preset = None;
        self.query_replaced(cx);
    }

    fn query_replaced(&mut self, cx: &mut Context<Self>) {
        self.refilter();
        cx.emit(ModelEvent::QueryReplaced);
        cx.notify();
    }

    /// Shows only what the search finds, from another page.
    pub fn search_for(&mut self, search: &str, cx: &mut Context<Self>) {
        self.clear_filter(cx);
        self.query.search = search.to_string();
        self.query_replaced(cx);
    }

    pub fn apply_filter_preset(&mut self, name: &str, cx: &mut Context<Self>) {
        let query = if let Some(preset) = BUILTIN_PRESETS.iter().find(|p| p.name == name) {
            RepoQuery {
                search: preset.search.to_string(),
                sort: preset.sort,
                descending: preset.descending,
                ..RepoQuery::default()
            }
        } else if let Some(preset) = self
            .settings()
            .filter_presets
            .iter()
            .find(|preset| preset.name == name)
        {
            RepoQuery {
                search: preset.search.clone(),
                owner: preset.owner.clone(),
                language: preset.language.clone(),
                visibility: VisibilityFilter::ALL
                    .into_iter()
                    .find(|visibility| visibility.label() == preset.visibility)
                    .unwrap_or_default(),
                sort: SortKey::ALL
                    .into_iter()
                    .find(|sort| sort.label() == preset.sort)
                    .unwrap_or_default(),
                descending: preset.descending,
            }
        } else {
            return;
        };
        self.query = query;
        self.filter_preset = Some(name.to_string());
        self.query_replaced(cx);
    }

    /// The preset that people made themselves and that is in use.
    pub fn own_filter_preset(&self) -> Option<&str> {
        let name = self.filter_preset.as_deref()?;
        let own = &self.settings().filter_presets;
        own.iter().any(|preset| preset.name == name).then_some(name)
    }

    pub fn save_filter_preset(
        &mut self,
        name: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), FilterPresetError> {
        let name = name.trim().to_string();
        if name.is_empty() {
            return Err(FilterPresetError::NoName);
        }
        if BUILTIN_PRESETS.iter().any(|preset| preset.name == name) {
            return Err(FilterPresetError::BuiltIn);
        }
        let mut preset = FilterPreset {
            name: name.clone(),
            search: self.query.search.clone(),
            owner: self.query.owner.clone(),
            language: self.query.language.clone(),
            visibility: self.query.visibility.label().to_string(),
            sort: self.query.sort.label().to_string(),
            descending: self.query.descending,
            extra: Default::default(),
        };
        self.filter_preset = Some(name.clone());
        self.change_settings(
            |settings| {
                let presets = &mut settings.filter_presets;
                match presets.iter_mut().find(|preset| preset.name == name) {
                    Some(existing) => {
                        // Keep unknown keys a newer version may have written.
                        preset.extra = std::mem::take(&mut existing.extra);
                        *existing = preset;
                    }
                    None => presets.push(preset),
                }
            },
            cx,
        );
        let note = Note::new(Level::Success, "preset", "Preset saved.").text(name);
        self.note(note, cx);
        cx.notify();
        Ok(())
    }

    pub fn delete_filter_preset(&mut self, cx: &mut Context<Self>) {
        let Some(name) = self.own_filter_preset().map(str::to_string) else {
            return;
        };
        self.filter_preset = None;
        self.change_settings(
            |settings| settings.filter_presets.retain(|preset| preset.name != name),
            cx,
        );
        let note = Note::new(Level::Info, "preset", "Preset deleted.").text(name);
        self.note(note, cx);
    }

    // -----------------------------------------------------------------
    // Columns
    // -----------------------------------------------------------------

    /// Shows or hides a column. One of them always stays.
    pub fn set_column(&mut self, column: &str, visible: bool, cx: &mut Context<Self>) {
        self.change_settings(
            |settings| {
                let columns: Vec<String> = REPO_COLUMNS
                    .iter()
                    .filter(|known| {
                        if **known == column {
                            visible
                        } else {
                            settings.repo_columns.iter().any(|shown| shown == *known)
                        }
                    })
                    .map(ToString::to_string)
                    .collect();
                if !columns.is_empty() {
                    settings.repo_columns = columns;
                }
            },
            cx,
        );
    }

    // -----------------------------------------------------------------
    // Selection
    // -----------------------------------------------------------------

    pub fn select(&mut self, selected: HashSet<i64>, cx: &mut Context<Self>) {
        if self.selected != selected {
            self.selected = selected;
            self.replan(cx);
            cx.notify();
        }
    }

    pub fn toggle_selected(&mut self, id: i64, cx: &mut Context<Self>) {
        let mut selected = self.selected.clone();
        if !selected.remove(&id) {
            selected.insert(id);
        }
        self.select(selected, cx);
    }

    /// Adds what the filter shows to the selection.
    pub fn select_shown(&mut self, cx: &mut Context<Self>) {
        self.select(self.selected.union(&self.shown).copied().collect(), cx);
    }

    /// Adds what the filter shows and what had a push in 30 days.
    pub fn select_recent(&mut self, cx: &mut Context<Self>) {
        let now = now_unix();
        let recent = self.repos().iter().filter(|repo| {
            self.shown.contains(&repo.id) && pushed_within(repo, RECENT_PUSH_WINDOW_SECS, now)
        });
        let ids: HashSet<i64> = recent.map(|repo| repo.id).collect();
        self.select(self.selected.union(&ids).copied().collect(), cx);
    }

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        self.select(HashSet::new(), cx);
    }

    // -----------------------------------------------------------------
    // Coverage
    // -----------------------------------------------------------------

    /// Looks which repositories have a backup at the destination.
    pub fn scan_coverage(&mut self, cx: &mut Context<Self>) {
        self.scan_coverage_after(Duration::ZERO, cx);
    }

    /// As [`Self::scan_coverage`], once people have stopped typing. A
    /// newer scan takes the place of one that still runs.
    pub(super) fn scan_coverage_after(&mut self, delay: Duration, cx: &mut Context<Self>) {
        let Some(account) = self.account.clone() else {
            self.coverage_task = None;
            self.backed_up = HashSet::new();
            return;
        };
        let options = self.options.clone();
        self.coverage_task = Some(cx.spawn(async move |this, cx| {
            if !delay.is_zero() {
                cx.background_executor().timer(delay).await;
            }
            let scan = cx.background_spawn(async move {
                guarded(|| backed_up_ids(&account.repos, &options)).unwrap_or_default()
            });
            let found = scan.await;
            this.update(cx, |this, cx| {
                if this.backed_up != found {
                    this.backed_up = found;
                    // `is:backed-up` and `is:missing` depend on it.
                    this.refilter();
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    /// The account is shared with work on other threads.
    pub fn shared_account(&self) -> Option<Arc<gosh_services::github::Account>> {
        self.account.clone()
    }
}
