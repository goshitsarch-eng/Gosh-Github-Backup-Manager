#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::fixtures::{GitHub, TOKEN, TempFolder, repo, with};
use gosh_core::filter::{SortKey, VisibilityFilter};
use gosh_core::profile::PROFILE_FILENAME;
use gosh_services::backup::{RowStatus, VerifyStatus};
use goshui::kit::{Entity, TestAppContext};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

/// A model with its own profile folder and its own GitHub.
pub(crate) struct World {
    pub home: TempFolder,
    pub github: GitHub,
    pub model: Entity<Model>,
    pub notes: Rc<RefCell<Vec<Note>>>,
}

pub(crate) fn three_repos() -> Vec<Value> {
    vec![
        with(
            repo(
                1,
                "demo",
                "alpha",
                Some("Rust"),
                12,
                2048,
                &days_ago(5),
                "First",
            ),
            "topics",
            json!(["cli"]),
        ),
        with(
            repo(
                2,
                "demo",
                "beta",
                Some("Python"),
                3,
                512,
                "2024-01-01T00:00:00Z",
                "Second",
            ),
            "private",
            true,
        ),
        repo(3, "demo", "gamma", None, 40, 90_000, &days_ago(2), "Third"),
    ]
}

pub(crate) fn days_ago(days: i64) -> String {
    let then = time::OffsetDateTime::now_utc() - time::Duration::days(days);
    then.format(&time::format_description::well_known::Rfc3339)
        .unwrap()
}

pub(crate) fn world(name: &str, repos: Vec<Value>, cx: &mut TestAppContext) -> World {
    let home = TempFolder::new(name);
    let github = GitHub::start(repos, Vec::new()).unwrap();
    let store = ProfileStore::at(home.path().join(PROFILE_FILENAME));
    let connect = github.connect();
    let model = cx.new(|cx| Model::new(store, connect, cx));
    let notes = Rc::new(RefCell::new(Vec::new()));
    let heard = notes.clone();
    cx.update(|cx| {
        cx.subscribe(&model, move |_, event, _| {
            if let ModelEvent::Note(note) = event {
                heard.borrow_mut().push(note.clone());
            }
        })
        .detach();
    });
    World {
        home,
        github,
        model,
        notes,
    }
}

impl World {
    pub fn sign_in(&self, cx: &mut TestAppContext) {
        self.model
            .update(cx, |model, cx| model.sign_in_with(TOKEN, cx));
        cx.run_until_parked();
        assert!(self.model.read_with(cx, |model, _| model.account.is_some()));
    }

    pub fn saved(&self) -> Value {
        let text = std::fs::read_to_string(self.home.path().join(PROFILE_FILENAME)).unwrap();
        serde_json::from_str(&text).unwrap()
    }

    pub fn last_note(&self) -> Note {
        self.notes
            .borrow()
            .last()
            .cloned()
            .expect("nobody said anything")
    }

    pub fn destination(&self) -> String {
        self.home
            .path()
            .join("backups")
            .to_string_lossy()
            .into_owned()
    }
}

fn git(folder: &Path, args: &[&str]) {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(folder)
        .args(args)
        .output();
    let output = output.expect("git is needed for the tests");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// A repository on this computer that can be cloned without a network.
pub(crate) fn origin(folder: &Path, name: &str) -> String {
    let path = folder.join("origins").join(name);
    std::fs::create_dir_all(&path).unwrap();
    git(&path, &["init", "-qb", "main"]);
    for (key, value) in [
        ("user.name", "Fixture"),
        ("user.email", "fixture@example.invalid"),
    ] {
        git(&path, &["config", key, value]);
    }
    std::fs::write(path.join("README.md"), format!("# {name}\n")).unwrap();
    git(&path, &["add", "."]);
    git(&path, &["commit", "-qm", "First"]);
    path.to_string_lossy().into_owned()
}

/// Two repositories that can be cloned and one that cannot.
pub(crate) fn clonable(world: &World) -> Vec<Value> {
    let folder = world.home.path();
    let [alpha, beta, gamma]: [Value; 3] = three_repos().try_into().unwrap();
    vec![
        with(alpha, "clone_url", origin(folder, "alpha")),
        with(beta, "clone_url", origin(folder, "beta")),
        with(
            gamma,
            "clone_url",
            folder.join("not-there").to_string_lossy().into_owned(),
        ),
    ]
}

#[goshui::kit::test]
fn signing_in_saves_the_token_and_counts_the_repositories(cx: &mut TestAppContext) {
    let world = world("sign-in", three_repos(), cx);
    world.sign_in(cx);
    world.model.read_with(cx, |model, _| {
        assert_eq!(model.login(), Some(crate::fixtures::LOGIN));
        assert_eq!(model.repos().len(), 3);
        assert_eq!(model.shown.len(), 3);
        assert_eq!(model.owners, ["demo"]);
        assert_eq!(model.languages, ["Python", "Rust", "Unknown"]);
    });
    assert_eq!(world.saved()["token"], TOKEN);
}

#[goshui::kit::test]
fn a_wrong_token_is_explained_and_not_saved(cx: &mut TestAppContext) {
    let world = world("wrong-token", three_repos(), cx);
    world
        .model
        .update(cx, |model, cx| model.sign_in_with("  wrong  ", cx));
    cx.run_until_parked();
    world.model.read_with(cx, |model, _| {
        assert!(model.account.is_none());
        assert!(!model.is_signing_in());
        assert!(
            model
                .sign_in_error
                .as_deref()
                .is_some_and(|text| !text.is_empty())
        );
        assert_eq!(model.profile.token(), None);
    });
    assert!(!world.home.path().join(PROFILE_FILENAME).exists());
}

#[goshui::kit::test]
fn a_blank_token_asks_nobody(cx: &mut TestAppContext) {
    let world = world("blank-token", three_repos(), cx);
    world
        .model
        .update(cx, |model, cx| model.sign_in_with("   ", cx));
    cx.run_until_parked();
    assert!(world.github.requests().is_empty());
}

#[goshui::kit::test]
fn a_failed_refresh_keeps_the_account(cx: &mut TestAppContext) {
    let world = world("refresh", three_repos(), cx);
    world.sign_in(cx);
    world.github.set_broken(true);
    world
        .model
        .update(cx, |model, cx| model.refresh_account(cx));
    cx.run_until_parked();
    world
        .model
        .read_with(cx, |model, _| assert_eq!(model.repos().len(), 3));
    assert_eq!(world.last_note().level, Level::Error);
}

#[goshui::kit::test]
fn a_refresh_forgets_the_selection_of_what_is_gone(cx: &mut TestAppContext) {
    let world = world("gone", three_repos(), cx);
    world.sign_in(cx);
    world.model.update(cx, |model, cx| model.select_shown(cx));
    world
        .github
        .set_repos(three_repos().into_iter().take(2).collect());
    world
        .model
        .update(cx, |model, cx| model.refresh_account(cx));
    cx.run_until_parked();
    world.model.read_with(cx, |model, _| {
        assert_eq!(model.selected, HashSet::from([1, 2]))
    });
}

#[goshui::kit::test]
fn a_device_code_leads_to_the_account(cx: &mut TestAppContext) {
    let world = world("device", three_repos(), cx);
    world.github.poll_answers([
        json!({"error": "authorization_pending"}),
        json!({"error": "slow_down"}),
        json!({"access_token": TOKEN}),
    ]);
    world
        .model
        .update(cx, |model, cx| model.start_device_sign_in(cx));
    cx.run_until_parked();
    world.model.read_with(cx, |model, _| {
        let SignIn::WaitingForPerson(session) = &model.sign_in else {
            panic!("no code: {:?}", model.sign_in);
        };
        assert_eq!(session.code.user_code, "WDJB-MJHT");
        assert!(
            session.expiry().starts_with("Expires in 1"),
            "{}",
            session.expiry()
        );
    });
    // Two questions 5 s apart, and 10 s after "slow down".
    cx.executor().advance_clock(Duration::from_secs(5));
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(5));
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(9));
    cx.run_until_parked();
    assert!(
        world
            .model
            .read_with(cx, |model, _| model.account.is_none())
    );
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(
        world
            .model
            .read_with(cx, |model, _| model.account.is_some())
    );
}

#[goshui::kit::test]
fn a_cancelled_device_code_is_not_asked_for_again(cx: &mut TestAppContext) {
    let world = world("device-cancel", three_repos(), cx);
    world
        .model
        .update(cx, |model, cx| model.start_device_sign_in(cx));
    cx.run_until_parked();
    world.model.update(cx, |model, cx| model.cancel_sign_in(cx));
    let before = world.github.requests().len();
    cx.executor().advance_clock(Duration::from_secs(60));
    cx.run_until_parked();
    assert_eq!(world.github.requests().len(), before);
    assert!(!world.model.read_with(cx, |model, _| model.is_signing_in()));
}

#[goshui::kit::test]
fn an_expired_device_code_ends(cx: &mut TestAppContext) {
    let world = world("device-expired", three_repos(), cx);
    world.github.code_lifetime(1);
    world
        .model
        .update(cx, |model, cx| model.start_device_sign_in(cx));
    cx.run_until_parked();
    // The end of a code is a time of day, which no test clock moves.
    std::thread::sleep(Duration::from_millis(1100));
    cx.executor().advance_clock(Duration::from_secs(5));
    cx.run_until_parked();
    world.model.read_with(cx, |model, _| {
        let said = model.sign_in_error.as_deref();
        assert_eq!(said, Some("Device code expired. Request a new code."));
    });
}

#[goshui::kit::test]
fn a_refused_device_code_says_why(cx: &mut TestAppContext) {
    let world = world("device-refused", three_repos(), cx);
    world.github.poll_answers([
        json!({"error": "access_denied", "error_description": "The person said no."}),
    ]);
    world
        .model
        .update(cx, |model, cx| model.start_device_sign_in(cx));
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(5));
    cx.run_until_parked();
    world.model.read_with(cx, |model, _| {
        assert_eq!(model.sign_in_error.as_deref(), Some("The person said no."));
        assert!(!model.is_signing_in());
    });
}

#[goshui::kit::test]
fn signing_out_removes_the_token_and_keeps_the_rest(cx: &mut TestAppContext) {
    let world = world("sign-out", three_repos(), cx);
    world.sign_in(cx);
    world.model.update(cx, |model, cx| {
        model.set_order(SortKey::Stars, true, cx);
        model.change_query(|query| query.search = "alpha".into(), cx);
        model.save_filter_preset("Mine", cx).unwrap();
        model.sign_out(cx);
    });
    cx.run_until_parked();
    world.model.read_with(cx, |model, _| {
        assert!(model.account.is_none());
        assert_eq!(model.query.search, "");
        assert_eq!(model.query.sort, SortKey::Stars);
    });
    let saved = world.saved();
    assert!(saved["token"].is_null());
    assert_eq!(saved["settings"]["filterPresets"][0]["name"], "Mine");
}

#[goshui::kit::test]
fn a_profile_that_cannot_be_read_is_never_overwritten(cx: &mut TestAppContext) {
    let home = TempFolder::new("corrupt");
    let file = home.path().join(PROFILE_FILENAME);
    std::fs::write(&file, "{ broken").unwrap();
    let github = GitHub::start(three_repos(), Vec::new()).unwrap();
    let store = ProfileStore::at(file.clone());
    let model = cx.new(|cx| Model::new(store, github.connect(), cx));
    model.update(cx, |model, cx| {
        assert!(model.problem.is_some());
        model.change_settings(|settings| settings.notifications = false, cx);
    });
    cx.run_until_parked();
    assert_eq!(std::fs::read_to_string(file).unwrap(), "{ broken");
}

#[goshui::kit::test]
fn quick_changes_end_with_the_newest_on_the_disk(cx: &mut TestAppContext) {
    let world = world("newest", three_repos(), cx);
    world.model.update(cx, |model, cx| {
        for folder in ["a", "b", "c"] {
            model.change_settings(
                |settings| settings.default_backup_location = folder.into(),
                cx,
            );
        }
    });
    cx.run_until_parked();
    assert_eq!(world.saved()["settings"]["defaultBackupLocation"], "c");
}

#[goshui::kit::test]
fn an_older_write_never_replaces_a_newer_one(_: &mut TestAppContext) {
    let home = TempFolder::new("order");
    let mut store = ProfileStore::at(home.path().join(PROFILE_FILENAME));
    let mut profile = store.load();
    let disk = Mutex::new(Disk { store, written: 0 });
    profile.settings.theme = "dark".into();
    Disk::write(&disk, 2, &profile).unwrap();
    profile.settings.theme = "light".into();
    Disk::write(&disk, 1, &profile).unwrap();
    let text = std::fs::read_to_string(home.path().join(PROFILE_FILENAME)).unwrap();
    assert!(text.contains("dark") && !text.contains("light"));
}

#[goshui::kit::test]
fn filters_presets_and_the_order(cx: &mut TestAppContext) {
    let world = world("filters", three_repos(), cx);
    world.sign_in(cx);
    world.model.update(cx, |model, cx| {
        model.change_query(|query| query.search = "lang:Rust".into(), cx);
        assert_eq!(model.shown, HashSet::from([1]));

        model.apply_filter_preset("Recently pushed", cx);
        assert_eq!(model.query.search, "pushed:<30d");
        assert_eq!(model.shown, HashSet::from([1, 3]));
        assert_eq!(model.own_filter_preset(), None);

        assert_eq!(
            model.save_filter_preset(" ", cx),
            Err(FilterPresetError::NoName)
        );
        assert_eq!(
            model.save_filter_preset("Forks", cx),
            Err(FilterPresetError::BuiltIn)
        );
        model.change_query(|query| query.visibility = VisibilityFilter::Private, cx);
        model.set_order(SortKey::Size, false, cx);
        model.save_filter_preset("My preset", cx).unwrap();
        assert_eq!(model.own_filter_preset(), Some("My preset"));

        model.clear_filter(cx);
        assert_eq!(model.shown.len(), 3);
        model.set_order(SortKey::Name, true, cx);
        model.apply_filter_preset("My preset", cx);
        assert_eq!(model.query.visibility, VisibilityFilter::Private);
        assert_eq!(
            (model.query.sort, model.query.descending),
            (SortKey::Size, false)
        );

        model.delete_filter_preset(cx);
        assert!(model.settings().filter_presets.is_empty());
        assert_eq!(model.filter_preset, None);
    });
}

#[goshui::kit::test]
fn selecting_by_filter_and_by_time(cx: &mut TestAppContext) {
    let world = world("select", three_repos(), cx);
    world.sign_in(cx);
    world.model.update(cx, |model, cx| {
        model.select_recent(cx);
        assert_eq!(model.selected, HashSet::from([1, 3]));
        model.clear_selection(cx);
        model.toggle_selected(2, cx);
        model.change_query(|query| query.search = "gamma".into(), cx);
        model.select_shown(cx);
        // What the filter hides stays selected.
        assert_eq!(model.selected, HashSet::from([2, 3]));
        model.toggle_selected(2, cx);
        assert_eq!(model.selected, HashSet::from([3]));
    });
}

#[goshui::kit::test]
fn one_column_always_stays(cx: &mut TestAppContext) {
    let world = world("columns", three_repos(), cx);
    world.model.update(cx, |model, cx| {
        for column in gosh_core::profile::REPO_COLUMNS {
            model.set_column(column, false, cx);
        }
        assert_eq!(model.settings().repo_columns, ["Backup"]);
        model.set_column("Stars", true, cx);
        assert_eq!(model.settings().repo_columns, ["Stars", "Backup"]);
    });
}

#[goshui::kit::test]
fn the_plan_counts_what_would_happen(cx: &mut TestAppContext) {
    let world = world("plan", three_repos(), cx);
    world.sign_in(cx);
    let plan = |cx: &mut TestAppContext| {
        cx.executor().advance_clock(TYPED);
        cx.run_until_parked();
        world
            .model
            .read_with(cx, |model, _| model.plan.clone().unwrap())
    };
    let empty = plan(cx);
    assert_eq!(empty.problem, Some(gosh_core::plan::ERR_DESTINATION));

    let destination = world.destination();
    std::fs::create_dir_all(Path::new(&destination).join("demo/alpha/.git")).unwrap();
    world.model.update(cx, |model, cx| {
        model.change_options(|options| options.destination = destination, cx);
        model.select_shown(cx);
    });
    let full = plan(cx);
    assert_eq!(
        (full.new, full.updates, full.blocked, full.total()),
        (2, 1, 0, 3)
    );
    assert_eq!(full.bytes, (512 + 90_000) * 1024);
    assert!(full.free.is_some_and(|free| free > 0));
    assert_eq!(full.problem, None);
    // The scan of the same folder found the one that is there.
    world.model.read_with(cx, |model, _| {
        assert_eq!(model.backed_up, HashSet::from([1]))
    });

    world
        .github
        .set_repos(vec![with(three_repos().remove(0), "fork", true)]);
    world
        .model
        .update(cx, |model, cx| model.refresh_account(cx));
    cx.run_until_parked();
    world.model.update(cx, |model, cx| {
        model.change_options(|o| o.include_forks = false, cx)
    });
    let forks = plan(cx);
    assert_eq!((forks.selected, forks.left_out), (1, 1));
    assert_eq!(forks.problem, Some(gosh_core::plan::ERR_EMPTY_BATCH));
}

const TYPED: Duration = Duration::from_millis(300);

/// Work with git blocks the thread of the test for a moment.
fn real_work(world: &World, cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.run_until_parked();
    assert!(!world.model.read_with(cx, |model, _| model.is_busy()));
}

#[goshui::kit::test]
fn a_backup_a_retry_a_check_and_a_restore(cx: &mut TestAppContext) {
    let world = world("backup", Vec::new(), cx);
    let repos = clonable(&world);
    world.github.set_repos(repos);
    world.sign_in(cx);
    let destination = world.destination();
    world.model.update(cx, |model, cx| {
        model.change_options(|options| options.destination = destination.clone(), cx);
        model.select_shown(cx);
        model.start_backup(cx);
        assert_eq!(model.activity, Activity::BackingUp);
        // Nothing else starts beside it.
        model.start_verify(cx);
        assert_eq!(model.activity, Activity::BackingUp);
    });
    real_work(&world, cx);
    world.model.read_with(cx, |model, _| {
        assert!(!model.run.running);
        assert_eq!(model.failed_count(), 1);
        assert_eq!(model.backed_up, HashSet::from([1, 2]));
        let entry = &model.profile.backup_history[0];
        assert_eq!(entry.failed_repos(), ["demo/gamma"]);
        assert_eq!(entry.repo_count(), 3);
    });
    assert_eq!(world.last_note().level, Level::Warning);
    assert_eq!(world.saved()["backup_history"].as_array().unwrap().len(), 1);

    // Only the failed one runs again, and the selection stays.
    origin(world.home.path(), "gamma");
    let moved = world.home.path().join("origins/gamma");
    std::fs::rename(moved, world.home.path().join("not-there")).unwrap();
    world.model.update(cx, |model, cx| {
        model.select(HashSet::from([2]), cx);
        model.retry_failed(cx);
        assert_eq!(model.run.rows.len(), 1);
    });
    real_work(&world, cx);
    world.model.read_with(cx, |model, _| {
        assert_eq!(model.selected, HashSet::from([2]));
        assert_eq!(model.backed_up.len(), 3);
        assert_eq!(model.run.rows[0].status, RowStatus::Complete);
    });
    assert_eq!(world.last_note().level, Level::Success);

    std::fs::remove_dir_all(Path::new(&destination).join("demo/beta/.git/objects")).unwrap();
    world.model.update(cx, |model, cx| model.start_verify(cx));
    real_work(&world, cx);
    world.model.read_with(cx, |model, _| {
        assert_eq!((model.verify_rows.len(), model.verify_total), (3, 3));
        assert_eq!(model.healthy_count(), 2);
        let beta = model
            .verify_rows
            .iter()
            .find(|row| row.repo_id == 2)
            .unwrap();
        assert_ne!(beta.status, VerifyStatus::Ok);
    });

    let parent = world.home.path().join("restored");
    std::fs::create_dir_all(&parent).unwrap();
    world.model.update(cx, |model, cx| {
        model.restore(1, parent.clone(), cx);
        assert_eq!(model.close_requested(cx), CloseAnswer::Later);
        // The test goes on, so the application must not quit.
        model.quit_when_idle = false;
    });
    real_work(&world, cx);
    assert!(parent.join("alpha/README.md").is_file());
    assert_eq!(world.last_note().folder, Some(parent.join("alpha")));
}

/// A snapshot from before the click said that the backup runs. The button
/// was "Pause" again, and pressing it paused the backup once more.
#[goshui::kit::test]
fn a_late_snapshot_does_not_undo_the_pause(cx: &mut TestAppContext) {
    let world = world("pause", Vec::new(), cx);
    world.github.set_repos(clonable(&world));
    world.sign_in(cx);
    let destination = world.destination();
    world.model.update(cx, |model, cx| {
        model.change_options(|options| options.destination = destination, cx);
        model.select_shown(cx);
        assert!(!model.is_paused());
        model.toggle_pause(cx);
        assert!(!model.is_paused(), "there is nothing to pause");
        model.start_backup(cx);
        let late = model.run.clone();
        model.toggle_pause(cx);
        model.show_progress(late, cx);
        assert!(model.is_paused());
        model.toggle_pause(cx);
        assert!(!model.is_paused());
    });
    // It goes on, so it ends.
    real_work(&world, cx);
    world.model.read_with(cx, |model, _| {
        assert_eq!(model.run.finished_count(), 3);
        assert!(!model.is_paused());
    });
}

#[goshui::kit::test]
fn a_stopped_backup_is_not_a_failed_one(cx: &mut TestAppContext) {
    let world = world("stop", Vec::new(), cx);
    world.github.set_repos(clonable(&world));
    world.sign_in(cx);
    let destination = world.destination();
    world.model.update(cx, |model, cx| {
        model.change_options(|options| options.destination = destination, cx);
        model.select_shown(cx);
        model.start_backup(cx);
        assert_eq!(model.close_requested(cx), CloseAnswer::Ask);
        model.stop(cx);
        assert!(model.is_stopping());
    });
    real_work(&world, cx);
    world.model.read_with(cx, |model, _| {
        assert_eq!(model.profile.backup_history[0].status(), "cancelled");
        assert!(
            model
                .run
                .rows
                .iter()
                .all(|row| row.status == RowStatus::Cancelled)
        );
        assert!(!model.is_stopping());
    });
}

/// The scheduler took over the options and the destination that people
/// were working on.
#[goshui::kit::test]
fn a_scheduled_backup_leaves_selection_and_options_alone(cx: &mut TestAppContext) {
    let world = world("schedule", Vec::new(), cx);
    world
        .github
        .set_repos(clonable(&world).into_iter().take(2).collect());
    world.sign_in(cx);
    let destination = world.destination();
    world.model.update(cx, |model, cx| {
        model.select(HashSet::from([2]), cx);
        model.change_options(
            |options| {
                options.destination = "/somewhere/else".into();
                options.clone_type = "mirror".into();
            },
            cx,
        );
        model.change_settings(
            |settings| {
                settings.default_backup_location = destination.clone();
                settings.auto_backup.enabled = true;
                settings.auto_backup.time = "00:00".into();
            },
            cx,
        );
    });
    cx.executor().allow_parking();
    cx.executor().advance_clock(SCHEDULED);
    real_work(&world, cx);
    world.model.read_with(cx, |model, _| {
        assert_eq!(model.run.rows.len(), 2);
        assert_eq!(model.selected, HashSet::from([2]));
        assert_eq!(model.options.destination, "/somewhere/else");
        assert_eq!(model.options.clone_type, "mirror");
        assert!(model.settings().auto_backup.last_run.is_some());
    });
    assert!(Path::new(&destination).join("demo/alpha/.git").exists());
}

const SCHEDULED: Duration = Duration::from_secs(60);

/// It was tried again, and said again, every minute.
#[goshui::kit::test]
fn a_schedule_that_cannot_start_says_so_once(cx: &mut TestAppContext) {
    let world = world("schedule-blocked", three_repos(), cx);
    world.sign_in(cx);
    world.model.update(cx, |model, cx| {
        model.change_settings(
            |settings| {
                settings.default_backup_location = "relative/path".into();
                settings.auto_backup.enabled = true;
                settings.auto_backup.time = "00:00".into();
            },
            cx,
        );
    });
    for _ in 0..5 {
        cx.executor().advance_clock(SCHEDULED);
        cx.run_until_parked();
    }
    let said = world
        .notes
        .borrow()
        .iter()
        .filter(|note| note.key == "schedule")
        .count();
    assert_eq!(said, 1);
    world.model.update(cx, |model, cx| {
        assert_eq!(
            model.schedule_problem.as_deref(),
            Some(gosh_core::plan::ERR_DESTINATION)
        );
        assert!(!model.is_busy());
        // A change is a new chance.
        model.change_settings(|settings| settings.auto_backup.enabled = false, cx);
        assert_eq!(model.schedule_problem, None);
        assert!(model.schedule_task.is_none());
    });
}

#[goshui::kit::test]
fn backup_presets_bring_back_options_and_selection(cx: &mut TestAppContext) {
    let world = world("backup-presets", three_repos(), cx);
    world.sign_in(cx);
    world.model.update(cx, |model, cx| {
        assert!(!model.save_backup_preset("  ", cx));
        model.select(HashSet::from([1, 3]), cx);
        model.change_options(
            |options| {
                options.destination = "/backups".into();
                options.max_concurrent = 7;
            },
            cx,
        );
        assert!(model.save_backup_preset("Weekly", cx));
        model.clear_selection(cx);
        model.change_options(|options| options.max_concurrent = 1, cx);
        model.apply_backup_preset("Weekly", cx);
        assert_eq!(model.selected, HashSet::from([1, 3]));
        assert_eq!(model.options.max_concurrent, 7);
        assert_eq!(model.options.destination, "/backups");
        model.delete_backup_preset(cx);
        assert!(model.settings().backup_presets.is_empty());
    });
}

#[goshui::kit::test]
fn the_history_is_exported_and_cleared(cx: &mut TestAppContext) {
    let world = world("history", three_repos(), cx);
    let entry = gosh_core::profile::HistoryEntry::new(
        "run-1".into(),
        "2026-12-01T10:00:00Z".into(),
        3,
        0,
        4200,
        "/backups".into(),
        "complete",
        Vec::new(),
        &Default::default(),
    );
    let file = world.home.path().join("backup-history.csv");
    world.model.update(cx, |model, cx| {
        model.profile.push_history(entry);
        model.export_history(file.clone(), cx);
    });
    cx.run_until_parked();
    assert!(std::fs::read_to_string(&file).unwrap().contains("run-1"));
    assert_eq!(world.last_note().folder.as_deref(), Some(world.home.path()));

    // A folder that is not there is an error that people see.
    let nowhere = world.home.path().join("missing").join("backup-history.csv");
    world
        .model
        .update(cx, |model, cx| model.export_history(nowhere, cx));
    cx.run_until_parked();
    assert_eq!(world.last_note().level, Level::Error);

    world.model.update(cx, |model, cx| model.clear_history(cx));
    cx.run_until_parked();
    assert_eq!(world.saved()["backup_history"], json!([]));
}

#[test]
fn only_secure_links_leave_the_application() {
    assert!(Model::safe_link("https://github.com").is_some());
    for refused in [
        "http://github.com",
        "file:///etc/passwd",
        "ms-settings:",
        "",
        " https://a",
    ] {
        assert_eq!(Model::safe_link(refused), None, "{refused}");
    }
}

#[test]
fn a_panic_in_the_work_is_an_answer() {
    assert_eq!(guarded(|| 7), Some(7));
    let quiet = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let result = guarded(|| -> i32 { panic!("as a library does") });
    std::panic::set_hook(quiet);
    assert_eq!(result, None);
}
