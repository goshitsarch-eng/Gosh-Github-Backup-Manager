//! Signing in, getting around and looking at repositories.

use super::*;
use crate::commands::*;
use crate::model::Level;
use crate::model::tests::{three_repos, world};
use gosh_core::filter::SortKey;
use goshui::kit::{MouseButton, MouseDownEvent, MouseUpEvent};
use serde_json::json;

const NONE: [i64; 0] = [];

#[goshui::kit::test]
fn a_token_is_typed_and_leads_to_the_overview(cx: &mut TestAppContext) {
    let world = world("ui-token", three_repos(), cx);
    let mut desk = Desk::open(&world, cx);
    assert_eq!(desk.page(), Page::Connect);
    assert!(desk.is_disabled("connect"));

    // The field has the focus from the start.
    desk.write("wrong-token");
    assert!(!desk.is_disabled("connect"));
    // What is typed never reaches a screen reader.
    assert!(!desk.hears("wrong-token"));
    desk.press("enter");
    assert_eq!(desk.page(), Page::Connect);
    let error = world
        .model
        .read_with(desk.cx, |model, _| model.sign_in_error.clone());
    assert!(desk.hears(&error.unwrap()));

    // The wrong one is gone from the field, which still has the focus.
    desk.write(TOKEN);
    desk.press("enter");
    assert_eq!(desk.page(), Page::Overview);
    assert!(desk.hears("0 of 3 backed up"));
    let left = desk.main.read_with(desk.cx, |main, cx| {
        main.connect.read(cx).token.read(cx).value().to_string()
    });
    assert_eq!(left, "");
}

#[goshui::kit::test]
fn a_device_code_is_shown_spoken_and_opens_github(cx: &mut TestAppContext) {
    let world = world("ui-device", three_repos(), cx);
    let mut desk = Desk::open(&world, cx);
    desk.click_label("Device code");
    desk.click("device-start");
    assert!(desk.hears("WDJB-MJHT"));
    desk.click("device-open");
    let opened = desk.cx.opened_url();
    assert_eq!(opened.as_deref(), Some("https://github.com/login/device"));
    desk.click("device-cancel");
    assert!(!desk.hears("WDJB-MJHT"));
    assert!(desk.has("device-start"));

    // The other way is still there, and its field takes the keys at once.
    desk.click_label("Token");
    desk.write(TOKEN);
    desk.press("enter");
    assert_eq!(desk.page(), Page::Overview);
}

#[goshui::kit::test]
fn signing_out_asks_first(cx: &mut TestAppContext) {
    let world = world("ui-sign-out", three_repos(), cx);
    let mut desk = Desk::signed_in(&world, cx);
    desk.run(SignOut);
    assert!(desk.has_dialog());
    assert!(desk.hears("Disconnect account?"));
    desk.press("escape");
    assert!(!desk.has_dialog());
    assert!(
        world
            .model
            .read_with(desk.cx, |model, _| model.account.is_some())
    );

    desk.run(SignOut);
    desk.click_label("Disconnect");
    assert!(!desk.has_dialog());
    assert_eq!(desk.page(), Page::Connect);
    assert_eq!(world.saved()["token"].as_str().unwrap_or_default(), "");
    // Nothing of the account is left to open.
    assert!(!desk.hears("Overview"));
    desk.run(GoRepositories);
    assert_eq!(desk.page(), Page::Connect);
}

#[goshui::kit::test]
fn every_page_is_reached_by_pointer_and_by_key(cx: &mut TestAppContext) {
    let world = world("ui-pages", three_repos(), cx);
    let mut desk = Desk::signed_in(&world, cx);
    let places = [
        ("Repositories", Page::Repositories, "secondary-2"),
        ("Back up", Page::Backup, "secondary-3"),
        ("History", Page::History, "secondary-4"),
        ("Verify", Page::Verify, "secondary-5"),
        ("Settings", Page::Settings, "secondary-,"),
        ("Overview", Page::Overview, "secondary-1"),
    ];
    for (name, page, _) in places {
        desk.click_place(name);
        assert_eq!(desk.page(), page);
        assert_eq!(desk.all("Heading")[0].name, name);
    }
    for (_, page, keys) in places {
        desk.press(keys);
        assert_eq!(desk.page(), page, "{keys}");
    }
}

#[goshui::kit::test]
fn the_palette_finds_and_runs_a_command(cx: &mut TestAppContext) {
    let world = world("ui-palette", three_repos(), cx);
    let mut desk = Desk::signed_in(&world, cx);
    desk.click("palette");
    desk.write("verify");
    assert_eq!(desk.all("ListBoxOption")[0].name, "Verify");
    // The first Escape empties the field, the second one closes it.
    desk.press("escape escape");
    assert!(desk.all("ListBoxOption").is_empty());
    desk.run(ShowPalette);
    desk.write("tiles");
    desk.press("enter");
    assert_eq!(world.saved()["settings"]["repoViewMode"], "grid");
}

#[goshui::kit::test]
fn links_go_to_the_browser(cx: &mut TestAppContext) {
    let world = world("ui-links", three_repos(), cx);
    let mut desk = Desk::open(&world, cx);
    desk.tab_to("Create a token on GitHub");
    desk.press("enter");
    assert_eq!(desk.cx.opened_url().as_deref(), Some(crate::TOKEN_PAGE));
    desk.run(OpenManual);
    assert_eq!(desk.cx.opened_url().as_deref(), Some(crate::MANUAL));
    desk.run(ViewSource);
    assert_eq!(desk.cx.opened_url().as_deref(), Some(crate::PROJECT));
}

#[goshui::kit::test]
fn searching_filters_the_table_at_once(cx: &mut TestAppContext) {
    let world = world("ui-search", three_repos(), cx);
    let mut desk = Desk::signed_in(&world, cx);
    // The page opens with the focus in the search.
    desk.run(FindRepository);
    assert_eq!(desk.rows(), ["demo/gamma", "demo/alpha", "demo/beta"]);
    desk.write("lang:rust");
    assert_eq!(desk.rows(), ["demo/alpha"]);
    assert!(desk.hears("1 of 3 repositories"));
    desk.write(" nothing-has-this");
    assert!(desk.rows().is_empty());
    assert!(desk.hears("No matching rows"));
    desk.click("clear-filter");
    assert_eq!(desk.rows().len(), 3);
    // The field follows a filter that something else has cleared.
    let text = desk.main.read_with(desk.cx, |main, cx| {
        main.repositories
            .read(cx)
            .search
            .read(cx)
            .value()
            .to_string()
    });
    assert_eq!(text, "");
}

fn open_presets(desk: &mut Desk) {
    desk.cx
        .update(|window, cx| window.within("presets").click("button", cx));
    desk.wait();
}

#[goshui::kit::test]
fn presets_are_chosen_saved_and_deleted(cx: &mut TestAppContext) {
    let world = world("ui-presets", three_repos(), cx);
    let mut desk = Desk::signed_in(&world, cx);
    desk.run(FindRepository);
    open_presets(&mut desk);
    desk.choose("Private only");
    assert_eq!(desk.rows(), ["demo/beta"]);

    desk.click("clear-filter");
    desk.run(FindRepository);
    desk.write("stars:>10");
    open_presets(&mut desk);
    desk.choose("Save as preset\u{2026}");
    assert!(desk.has_dialog());
    desk.press("enter");
    // A preset needs a name.
    assert!(desk.has_dialog());
    desk.write("Known ones");
    desk.press("enter");
    assert!(!desk.has_dialog());
    assert_eq!(
        world.saved()["settings"]["filterPresets"][0]["name"],
        "Known ones"
    );

    desk.click("clear-filter");
    assert_eq!(desk.rows().len(), 3);
    open_presets(&mut desk);
    desk.choose("Known ones");
    assert_eq!(desk.rows().len(), 2);
    open_presets(&mut desk);
    desk.choose("Delete \u{201c}Known ones\u{201d}");
    let left = world
        .model
        .read_with(desk.cx, |model, _| model.settings().filter_presets.len());
    assert_eq!(left, 0);
}

#[goshui::kit::test]
fn selecting_with_the_pointer_the_keyboard_and_buttons(cx: &mut TestAppContext) {
    let world = world("ui-select", three_repos(), cx);
    let mut desk = Desk::signed_in(&world, cx);
    desk.run(GoRepositories);
    assert!(desk.is_disabled("configure"));

    // The checkbox of the first line, which is the newest repository.
    let first = desk.in_table(0, 24.);
    desk.click_at(first);
    assert_eq!(desk.selected(&world), [3]);
    assert!(!desk.is_disabled("configure"));
    desk.click_at(first);
    assert_eq!(desk.selected(&world), NONE);

    // One press of Space changes one line once.
    let second = desk.in_table(1, 24.);
    desk.click_at(second);
    assert_eq!(desk.selected(&world), [1]);
    desk.press("space");
    assert_eq!(desk.selected(&world), NONE);
    desk.press("down space");
    assert_eq!(desk.selected(&world), [2]);

    desk.click("select-shown");
    assert_eq!(desk.selected(&world), [1, 2, 3]);
    desk.click("clear-selection");
    desk.click("select-recent");
    assert_eq!(desk.selected(&world), [1, 3]);
    assert!(desk.hears("2 repositories selected"));

    // A filter hides a selected one, and does not deselect it.
    desk.run(FindRepository);
    desk.write("beta");
    assert!(desk.hears("2 of them hidden by the filter"));
    assert_eq!(desk.selected(&world), [1, 3]);
    let marked = desk
        .all("Row")
        .iter()
        .filter(|row| row.aria["selected"] == true)
        .count();
    assert_eq!(marked, 0);

    desk.click("configure");
    assert_eq!(desk.page(), Page::Backup);
    assert!(desk.hears("2 repositories selected"));
}

#[goshui::kit::test]
fn the_order_of_the_table_is_the_order_of_the_filter(cx: &mut TestAppContext) {
    let world = world("ui-order", three_repos(), cx);
    let mut desk = Desk::signed_in(&world, cx);
    desk.run(GoRepositories);
    // The title of the first column, above the first line.
    let mut title = desk.in_table(0, 80.);
    title.y -= px(32.);
    desk.click_at(title);
    assert_eq!(desk.rows(), ["demo/alpha", "demo/beta", "demo/gamma"]);
    world.model.read_with(desk.cx, |model, _| {
        assert_eq!(
            (model.query.sort, model.query.descending),
            (SortKey::Name, false)
        );
    });
    desk.click_at(title);
    assert_eq!(desk.rows(), ["demo/gamma", "demo/beta", "demo/alpha"]);

    // And the other way round.
    world.model.update(desk.cx, |model, cx| {
        model.apply_filter_preset("Most starred", cx)
    });
    desk.wait();
    assert_eq!(desk.rows(), ["demo/gamma", "demo/alpha", "demo/beta"]);
    let titles = desk.all("ColumnHeader");
    let sorted = titles
        .iter()
        .any(|title| title.name.starts_with("Stars, sorted"));
    assert!(sorted, "{titles:?}");
}

#[goshui::kit::test]
fn the_details_open_and_give_the_focus_back(cx: &mut TestAppContext) {
    let world = world("ui-details", three_repos(), cx);
    let mut desk = Desk::signed_in(&world, cx);
    desk.run(GoRepositories);
    let name = desk.in_table(1, 100.);
    desk.click_at(name);
    for words in [
        "First",
        "Rust",
        "cli",
        "2.00 MiB",
        "alpha.git",
        "Not backed up",
    ] {
        assert!(desk.hears(words), "{words}");
    }
    // The panel has slid in.
    desk.pause();
    // Looking at one does not select it.
    assert_eq!(desk.selected(&world), NONE);
    desk.click("toggle-selected");
    assert_eq!(desk.selected(&world), [1]);
    desk.click("open-github");
    let opened = desk.cx.opened_url();
    assert_eq!(opened.as_deref(), Some("https://github.com/demo/alpha"));

    desk.press("escape");
    let is_open = |desk: &Desk| {
        desk.main
            .read_with(desk.cx, |main, cx| main.repositories.read(cx).detail_open)
    };
    assert!(!is_open(&desk));
    // Back in the table, where Enter opens the next one.
    desk.press("down enter");
    assert!(is_open(&desk));
    assert!(desk.hears("Second"));

    // It is gone from GitHub.
    let rest = three_repos().into_iter().filter(|repo| repo["id"] != 2);
    world.github.set_repos(rest.collect());
    desk.run(RefreshAccount);
    assert!(!is_open(&desk));
}

#[goshui::kit::test]
fn columns_and_tiles_are_remembered(cx: &mut TestAppContext) {
    let world = world("ui-columns", three_repos(), cx);
    let mut desk = Desk::signed_in(&world, cx);
    desk.run(GoRepositories);
    let before = desk.all("ColumnHeader").len();
    desk.click("columns");
    desk.choose("Stars");
    assert_eq!(desk.all("ColumnHeader").len(), before - 1);
    let saved = world.saved();
    let columns = saved["settings"]["repoColumns"].as_array().unwrap();
    assert!(!columns.contains(&json!("Stars")));

    desk.click_label("Tiles");
    assert_eq!(world.saved()["settings"]["repoViewMode"], "grid");
    assert!(!desk.has("columns"));
    // As many side by side as fit, without waiting for another event.
    let tops = ["gamma", "alpha", "beta"].map(|name| {
        let label = format!("Details of demo/{name}, missing");
        desk.cx
            .update(|window, _| window.find_by_label(&label).bounds().top())
    });
    assert_eq!(tops[0], tops[1], "{tops:?}");
    desk.click_label("Select demo/beta");
    assert_eq!(desk.selected(&world), [2]);
    desk.click_label("Details of demo/alpha, missing");
    assert!(desk.hears("Clone URL"));
    desk.press("escape");
    desk.click_label("Table");
    assert_eq!(desk.all("ColumnHeader").len(), before - 1);
}

/// The table has no column for the description, so it shows over the name.
#[goshui::kit::test]
fn resting_on_a_name_shows_the_description(cx: &mut TestAppContext) {
    let mut repos = three_repos();
    repos[0]["description"] = "What alpha is for".into();
    repos[1]["description"] = "".into();
    repos[2]["description"] = Value::Null;
    let world = world("ui-describe", repos, cx);
    let mut desk = Desk::signed_in(&world, cx);
    desk.run(GoRepositories);
    let mut tips = |line| {
        let place = desk.in_table(line, 70.);
        let modifiers = Modifiers::default();
        desk.cx.simulate_mouse_move(place, None, modifiers);
        desk.cx.executor().advance_clock(Duration::from_secs(2));
        desk.wait();
        let tips = desk.all("Tooltip").into_iter();
        tips.map(|tip| tip.name).collect::<Vec<_>>()
    };
    let shown = [tips(0), tips(1), tips(2)];
    assert_eq!(shown.concat(), ["What alpha is for"]);
}

#[goshui::kit::test]
fn a_right_click_offers_what_can_be_done(cx: &mut TestAppContext) {
    let world = world("ui-context", three_repos(), cx);
    let mut desk = Desk::signed_in(&world, cx);
    desk.run(GoRepositories);
    let position = desk.in_table(1, 100.);
    let button = MouseButton::Right;
    desk.cx.simulate_event(MouseDownEvent {
        position,
        button,
        click_count: 1,
        ..Default::default()
    });
    desk.cx.simulate_event(MouseUpEvent {
        position,
        button,
        click_count: 1,
        ..Default::default()
    });
    desk.wait();
    let entries = desk.all("MenuItem");
    let restore = entries
        .iter()
        .find(|entry| entry.name.starts_with("Restore"))
        .unwrap();
    // There is no backup yet, so it does nothing.
    assert!(restore.aria["on_action"].is_null(), "{restore:?}");
    desk.choose("Copy clone URL");
    let copied = desk.cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("https://github.com/demo/alpha.git"));
}

#[goshui::kit::test]
fn a_refresh_that_fails_keeps_what_is_there(cx: &mut TestAppContext) {
    let world = world("ui-broken", three_repos(), cx);
    let mut desk = Desk::signed_in(&world, cx);
    desk.go(Page::Repositories);
    world.github.set_broken(true);
    desk.run(RefreshAccount);
    assert_eq!(desk.page(), Page::Repositories);
    assert_eq!(desk.rows().len(), 3);
    let note = world.last_note();
    assert_eq!(note.level, Level::Error);
    assert!(desk.hears(&note.title), "{}", note.title);
}

#[goshui::kit::test]
fn an_empty_account_says_so(cx: &mut TestAppContext) {
    let world = world("ui-empty", Vec::new(), cx);
    let mut desk = Desk::signed_in(&world, cx);
    desk.go(Page::Repositories);
    assert!(desk.hears("No repositories found"));
    assert!(desk.is_disabled("select-shown") && desk.is_disabled("configure"));
}
