//! Backing up, checking, the history and leaving.

use super::*;
use crate::commands::ZoomIn;
use crate::model::tests::{clonable, three_repos, world};
use crate::model::{Activity, Level};
use gosh_core::profile::{HistoryEntry, StoredOptions};
use gosh_services::archive::ZipStep;
use gosh_services::backup::{BackupRow, EngineSnapshot, RowStatus, VerifyStatus, ZipProgress};
use gosh_services::timeutil::now_unix_millis;
use serde_json::json;
use std::path::PathBuf;

#[goshui::kit::test]
fn the_plan_follows_the_options(cx: &mut TestAppContext) {
    let world = world("ui-plan", three_repos(), cx);
    let mut desk = Desk::signed_in(&world, cx);
    desk.go(Page::Backup);
    assert!(desk.is_disabled("start"));

    let folder = world.destination();
    let input = desk
        .main
        .read_with(desk.cx, |main, cx| main.backup.read(cx).destination.clone());
    desk.cx
        .update(|window, cx| input.update(cx, |input, cx| input.focus(window, cx)));
    desk.write(&folder);
    world
        .model
        .update(desk.cx, |model, cx| model.select_shown(cx));
    desk.pause();
    assert!(!desk.is_disabled("start"));
    assert!(desk.hears("Back up 3 repositories"));

    // How small it gets and what stays out belong to the archive only.
    assert!(!desk.hears("Compression"));
    desk.click("zip");
    assert!(desk.hears("Compression"));
    desk.click_label("Mirror: every branch and tag, without files to open");
    world.model.read_with(desk.cx, |model, _| {
        assert!(model.options.create_zip);
        assert!(model.options.is_mirror());
        assert_eq!(model.options.destination, folder);
    });
}

/// The old window changed a checkbox twice for one press of a key.
#[goshui::kit::test]
fn one_press_changes_a_checkbox_once(cx: &mut TestAppContext) {
    let world = world("ui-once", three_repos(), cx);
    let mut desk = Desk::signed_in(&world, cx);
    desk.go(Page::Backup);
    let archived = |desk: &Desk| {
        world
            .model
            .read_with(desk.cx, |model, _| model.options.include_archived)
    };
    assert!(!archived(&desk));
    desk.click("archived");
    assert!(archived(&desk));
    let state = desk.cx.update(|window, _| window.find("archived"));
    assert_eq!((state.checked(), state.focused()), (Some(true), Some(true)));
    desk.press("space");
    assert!(!archived(&desk));
    desk.press("space");
    assert!(archived(&desk));
}

#[goshui::kit::test]
fn folders_come_from_the_dialog_of_the_system(cx: &mut TestAppContext) {
    let world = world("ui-folders", three_repos(), cx);
    let mut desk = Desk::signed_in(&world, cx);
    let folder = |name: &str| world.home.path().join(name);
    let destination = |desk: &Desk| {
        let text = world
            .model
            .read_with(desk.cx, |model, _| model.options.destination.clone());
        PathBuf::from(text)
    };
    let default = |desk: &Desk| {
        let text = world.model.read_with(desk.cx, |model, _| {
            model.settings().default_backup_location.clone()
        });
        PathBuf::from(text)
    };

    // Closing the dialog changes nothing.
    desk.click("choose-folder");
    assert_eq!(desk.page(), Page::Backup);
    desk.cx.simulate_path_prompt_response(|options| {
        assert!(options.directories && !options.files && !options.multiple);
        None
    });
    desk.wait();
    assert_eq!(destination(&desk), PathBuf::new());

    // The first folder is also the one for the next start and the schedule.
    desk.click("browse");
    let chosen = folder("first");
    desk.cx
        .simulate_path_prompt_response(move |_| Some(vec![chosen]));
    desk.wait();
    assert_eq!(destination(&desk), folder("first"));
    assert_eq!(default(&desk), folder("first"));
    assert_eq!(world.last_note().key, "folder");
    // The field shows it, whoever has changed it.
    let shown = desk.main.read_with(desk.cx, |main, cx| {
        main.backup
            .read(cx)
            .destination
            .read(cx)
            .value()
            .to_string()
    });
    assert_eq!(PathBuf::from(shown), folder("first"));

    // Another folder is for this backup alone.
    desk.click("browse");
    let chosen = folder("second");
    desk.cx
        .simulate_path_prompt_response(move |_| Some(vec![chosen]));
    desk.wait();
    assert_eq!(destination(&desk), folder("second"));
    assert_eq!(default(&desk), folder("first"));

    // A new default does not take it away, unless it was the old default.
    let third = folder("third").to_string_lossy().into_owned();
    world.model.update(desk.cx, |model, cx| {
        model.set_default_folder(third.clone(), cx)
    });
    assert_eq!(destination(&desk), folder("second"));
    world.model.update(desk.cx, |model, cx| {
        model.choose_destination(third, cx);
        model.set_default_folder("elsewhere".into(), cx);
    });
    assert_eq!(destination(&desk), PathBuf::from("elsewhere"));
}

#[goshui::kit::test]
fn a_backup_from_the_button_to_the_result(cx: &mut TestAppContext) {
    let world = world("ui-backup", Vec::new(), cx);
    world.github.set_repos(clonable(&world));
    let mut desk = Desk::signed_in(&world, cx);
    let folder = world.destination();
    world.model.update(desk.cx, |model, cx| {
        model.choose_destination(folder.clone(), cx);
        model.select_shown(cx);
    });
    desk.pause();
    desk.go(Page::Backup);
    desk.cx.executor().allow_parking();
    desk.click("start");
    desk.work(&world);

    // What needs people is at the top, and says why.
    let backup = desk.main.read_with(desk.cx, |main, _| main.backup.clone());
    assert!(backup.read_with(desk.cx, |backup, _| backup.progress));
    assert_eq!(desk.rows(), ["demo/gamma", "demo/alpha", "demo/beta"]);
    let status = backup.read_with(desk.cx, |backup, cx| {
        let rows = backup.grid.read(cx).rows();
        rows.iter().find(|row| row.repo_id == 3).unwrap().status
    });
    assert_eq!(status, RowStatus::Failed);
    assert!(desk.hears("1 failed, the others are backed up"));
    assert!(desk.hears("Git exited with code 128."));
    // People may look at another program by now. On the other systems, the
    // program of the system for notes says it.
    let told = desk.cx.shown_system_notifications();
    assert_eq!(told.len(), usize::from(cfg!(windows)));
    let told = told.iter().map(|note| note.body.to_string());
    assert!(
        told.into_iter()
            .all(|text| text == "Backup partial: 3 repositories")
    );

    // The same one again, alone.
    desk.click("retry");
    desk.work(&world);
    assert_eq!(desk.rows(), ["demo/gamma"]);

    desk.go(Page::Overview);
    assert!(desk.hears("2 of 3 repositories are backed up"));
    desk.click("show-missing");
    assert_eq!(desk.page(), Page::Repositories);
    assert_eq!(desk.rows(), ["demo/gamma"]);

    // A damaged copy is at the top as well.
    let objects = PathBuf::from(&folder).join("demo/beta/.git/objects");
    std::fs::remove_dir_all(objects).unwrap();
    desk.go(Page::Verify);
    desk.click("verify");
    desk.work(&world);
    assert_eq!(desk.rows()[0], "demo/beta");
    let beta = world.model.read_with(desk.cx, |model, _| {
        let rows = &model.verify_rows;
        rows.iter().find(|row| row.repo_id == 2).unwrap().status
    });
    assert_ne!(beta, VerifyStatus::Ok);
    assert!(desk.hears("need attention"));
}

/// The page stood at "3 of 3 repositories" for as long as the ZIP took, and
/// looked stuck.
#[goshui::kit::test]
fn the_zip_shows_how_far_it_is(cx: &mut TestAppContext) {
    let world = world("ui-zip", three_repos(), cx);
    let mut desk = Desk::signed_in(&world, cx);
    desk.go(Page::Backup);
    let backup = desk.main.read_with(desk.cx, |main, _| main.backup.clone());
    let show = |desk: &mut Desk, step: ZipStep| {
        let now = now_unix_millis();
        world.model.update(desk.cx, |model, cx| {
            model.activity = Activity::BackingUp;
            let row = BackupRow {
                repo_id: 1,
                full_name: "demo/alpha".into(),
                status: RowStatus::Complete,
                error: String::new(),
            };
            let snapshot = EngineSnapshot {
                rows: vec![row; 3],
                message: String::new(),
                running: true,
                started_millis: now - 60_000,
                zip: Some(ZipProgress {
                    step,
                    since_millis: now - 10_000,
                }),
                zip_failed: false,
            };
            model.show_progress(snapshot, cx);
        });
        backup.update(desk.cx, |backup, cx| backup.show_progress(cx));
        desk.wait();
    };

    show(&mut desk, ZipStep::Counting { files: 1200 });
    assert!(desk.hears("Packing 3 repositories into a ZIP archive"));
    assert!(desk.hears("Looking for the files, 1,200 so far"));
    assert!(desk.hears("Packing: ZIP archive"));

    let gib = 1024 * 1024 * 1024;
    let quarter = ZipStep::Packing {
        done: 3 * gib,
        all: 12 * gib,
    };
    show(&mut desk, quarter);
    assert!(desk.hears("3.00 GiB of 12.00 GiB, about 30 s left"));
    assert!(desk.hears("Packing: ZIP archive, 25 %"));

    // No clone runs any more, so nothing has to finish first.
    desk.click("pause");
    assert!(desk.hears("Paused: ZIP archive, 25 %"));
    assert!(!desk.hears("active clones"));
    desk.click("pause");

    let all = 12 * gib;
    show(&mut desk, ZipStep::Packing { done: all, all });
    assert!(desk.hears("Finishing the file"));
    desk.click_label("Cancel ZIP");
    assert!(
        world
            .model
            .read_with(desk.cx, |model, _| model.is_stopping())
    );
    assert!(!desk.hears("active clones"));

    // The repositories are there, and people read why the ZIP is not.
    world.model.update(desk.cx, |model, cx| {
        model.activity = Activity::Idle;
        let mut last = model.run.clone();
        (last.running, last.zip, last.zip_failed) = (false, None, true);
        last.message = "Failed to write ZIP.".into();
        model.show_progress(last, cx);
    });
    desk.wait();
    assert!(desk.hears("The repositories are backed up. Failed to write ZIP."));
}

#[goshui::kit::test]
fn no_notification_of_the_system_when_people_want_none(cx: &mut TestAppContext) {
    let world = world("ui-quiet", Vec::new(), cx);
    world
        .github
        .set_repos(clonable(&world).into_iter().take(1).collect());
    let mut desk = Desk::signed_in(&world, cx);
    let folder = world.destination();
    world.model.update(desk.cx, |model, cx| {
        model.change_settings(|settings| settings.notifications = false, cx);
        model.choose_destination(folder, cx);
        model.select_shown(cx);
        model.start_backup(cx);
    });
    desk.work(&world);
    assert!(desk.cx.shown_system_notifications().is_empty());
}

#[goshui::kit::test]
fn quitting_during_a_backup_asks_once(cx: &mut TestAppContext) {
    let world = world("ui-quit", Vec::new(), cx);
    world.github.set_repos(clonable(&world));
    let mut desk = Desk::signed_in(&world, cx);
    // Nothing runs, so nothing is asked.
    assert!(desk.cx.simulate_close());

    let folder = world.destination();
    let main = desk.main.clone();
    desk.cx.executor().allow_parking();
    let dialogs = desk.cx.update(|window, cx| {
        world.model.update(cx, |model, cx| {
            model.choose_destination(folder, cx);
            model.select_shown(cx);
            model.start_backup(cx);
            assert_eq!(model.activity, Activity::BackingUp);
        });
        main.update(cx, |main, cx| {
            main.quit(window, cx);
            main.quit(window, cx);
        });
        window.render_frame(cx);
        window.find_all_by_label("Keep backing up").len()
    });
    assert_eq!(dialogs, 1, "one question, not two");
    desk.click_label("Keep backing up");
    desk.work(&world);
    assert!(!desk.has_dialog());
    // The backup went on to its end.
    world.model.read_with(desk.cx, |model, _| {
        assert_eq!(model.profile.backup_history[0].repo_count(), 3);
        assert_ne!(model.profile.backup_history[0].status(), "cancelled");
    });
}

/// One earlier backup, in this folder.
pub(super) fn add_history(world: &World, desk: &mut Desk, folder: &str) {
    let entry = HistoryEntry::new(
        "run-1".into(),
        "2026-12-20T14:05:00Z".into(),
        3,
        0,
        185_000,
        folder.into(),
        "partial",
        vec!["demo/gamma".into()],
        &StoredOptions::default(),
    );
    world.model.update(desk.cx, |model, cx| {
        model.profile.backup_history = vec![entry];
        cx.notify();
    });
    desk.wait();
}

#[goshui::kit::test]
fn the_history_is_shown_exported_and_cleared(cx: &mut TestAppContext) {
    let world = world("ui-history", three_repos(), cx);
    let mut desk = Desk::signed_in(&world, cx);
    desk.go(Page::History);
    assert!(desk.hears("No backups recorded yet"));
    assert!(desk.is_disabled("export") && desk.is_disabled("clear"));

    let gone = world
        .home
        .path()
        .join("gone")
        .to_string_lossy()
        .into_owned();
    add_history(&world, &mut desk, &gone);
    for words in ["2026-12-20 14:05", "Partial", "3 min 05 s", "1 backup"] {
        assert!(desk.hears(words), "{words}");
    }
    desk.click("export");
    let folder = world.home.path().to_path_buf();
    desk.cx
        .simulate_path_prompt_response(move |_| Some(vec![folder]));
    desk.wait();
    let table = std::fs::read_to_string(world.home.path().join("backup-history.csv")).unwrap();
    assert!(table.contains("run-1"));

    // Its folder was moved away since.
    desk.go(Page::Overview);
    desk.click(("open", 0usize));
    assert!(desk.cx.opened_path().is_none());
    assert_eq!(world.last_note().level, Level::Error);
    assert!(desk.hears("That folder is not there"));

    desk.go(Page::History);
    desk.click("clear");
    desk.press("escape");
    assert!(desk.hears("1 backup"));
    desk.click("clear");
    desk.click_label("Clear history");
    assert!(desk.hears("No backups recorded yet"));
    assert_eq!(world.saved()["backup_history"], json!([]));
}

#[goshui::kit::test]
fn a_profile_that_cannot_be_read_is_not_hidden(cx: &mut TestAppContext) {
    use crate::model::Model;
    use gosh_core::profile::PROFILE_FILENAME;
    use gosh_services::store::ProfileStore;

    let mut world = world("ui-unreadable", three_repos(), cx);
    let file = world.home.path().join(PROFILE_FILENAME);
    std::fs::write(&file, "{ not json").unwrap();
    let (store, connect) = (ProfileStore::at(file.clone()), world.github.connect());
    world.model = cx.new(|cx| Model::new(store, connect, cx));
    let mut desk = Desk::open(&world, cx);
    assert!(desk.hears("Changes are not saved"));
    desk.run(ZoomIn);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ not json");
}
