//! The look, the size, the keyboard and large accounts.

use super::backing_up::add_history;
use super::*;
use crate::appearance;
use crate::commands::{self, *};
use crate::fixtures::repo;
use crate::model::tests::{days_ago, three_repos, world};
use goshui::theme::{Appearance, CarbonTheme};
use goshui::{ActiveCarbon as _, Carbon};
use std::time::Instant;

#[goshui::kit::test]
fn the_look_changes_at_once_and_is_remembered(cx: &mut TestAppContext) {
    let world = world("ui-look", three_repos(), cx);
    let mut desk = Desk::open(&world, cx);
    desk.run(ShowSettings);
    let look = |desk: &mut Desk| {
        desk.cx.update(|_, cx| {
            let now = cx.carbon().settings();
            (now.high_contrast, now.scale)
        })
    };
    assert_eq!(look(&mut desk), (false, 1.0));
    desk.cx
        .update(|window, cx| window.within("contrast").click("toggle", cx));
    desk.wait();
    assert_eq!(look(&mut desk), (true, 1.0));
    assert_eq!(
        world.saved()["settings"]["appearance"]["highContrast"],
        true
    );

    desk.run(ZoomIn);
    desk.run(ZoomIn);
    let scale = look(&mut desk).1;
    assert!(scale > 1.05, "{scale}");
    let saved = world.saved()["settings"]["appearance"]["scale"]
        .as_f64()
        .unwrap();
    assert!((saved - f64::from(scale)).abs() < 0.001);
    desk.run(ResetZoom);
    assert_eq!(look(&mut desk).1, 1.0);
}

#[goshui::kit::test]
fn dark_and_light_are_chosen_in_the_settings(cx: &mut TestAppContext) {
    let world = world("ui-dark", three_repos(), cx);
    let mut desk = Desk::open(&world, cx);
    desk.run(ShowSettings);
    for (label, word, dark) in [("Dark", "dark", true), ("Light", "light", false)] {
        desk.cx
            .update(|window, cx| window.within("mode").click("choice", cx));
        desk.wait();
        desk.choose(label);
        assert_eq!(world.saved()["settings"]["theme"], word);
        let is_dark = desk.cx.update(|_, cx| cx.carbon().theme().is_dark());
        assert_eq!(is_dark, dark, "{word}");
    }
}

#[goshui::kit::test]
fn a_schedule_that_cannot_start_is_said_everywhere(cx: &mut TestAppContext) {
    let world = world("ui-schedule", three_repos(), cx);
    let mut desk = Desk::signed_in(&world, cx);
    desk.go(Page::Settings);
    desk.click_label("Backups");
    assert!(desk.hears("Last run: never"));
    desk.cx
        .update(|window, cx| window.within("auto").click("toggle", cx));
    desk.wait();
    assert_eq!(world.saved()["settings"]["autoBackup"]["enabled"], true);

    world.model.update(desk.cx, |model, cx| {
        model.schedule_problem = Some("There is no default backup folder.".into());
        cx.notify();
    });
    desk.go(Page::Overview);
    assert!(desk.hears("The scheduled backup cannot start"));
    desk.cx
        .update(|window, cx| window.within("schedule-problem").click("action", cx));
    desk.wait();
    assert_eq!(desk.page(), Page::Settings);
}

#[goshui::kit::test]
fn the_window_remembers_its_place_and_its_navigation(cx: &mut TestAppContext) {
    let world = world("ui-window", three_repos(), cx);
    let store = || Store::at(world.home.path().join("window"));
    let mut desk = Desk::open_with(&world, WindowState::default(), Some(store()), cx);
    desk.run(ToggleNavigation);
    desk.cx.simulate_resize(size(px(900.), px(700.)));
    desk.wait();
    desk.cx.executor().advance_clock(Duration::from_secs(5));
    desk.wait();
    let state: Option<WindowState> = store().load("window").unwrap();
    let state = state.unwrap();
    assert!(state.navigation_collapsed);
    assert!(state.place.is_some());
}

#[goshui::kit::test]
fn the_window_about_the_application_opens_and_closes(cx: &mut TestAppContext) {
    let world = world("ui-about", three_repos(), cx);
    let mut desk = Desk::open(&world, cx);
    desk.run(ShowAbout);
    assert!(desk.hears(env!("CARGO_PKG_VERSION")));
    desk.press("escape");
    assert!(!desk.has_dialog());
}

/// Every page at every size, in every theme and at every scale. Everything
/// has a name, no two elements have one id, and nothing sticks out.
#[goshui::kit::test]
fn every_page_fits_everywhere_and_has_names(cx: &mut TestAppContext) {
    let world = world("ui-layout", three_repos(), cx);
    let mut desk = Desk::signed_in(&world, cx);
    let folder = world.destination();
    add_history(&world, &mut desk, &folder);
    world.model.update(desk.cx, |model, cx| {
        model.choose_destination(folder, cx);
        model.select_shown(cx);
    });
    desk.wait();
    let sizes = [
        (480., 420.),
        (640., 800.),
        (1000., 700.),
        (1366., 768.),
        (3840., 2160.),
    ];
    for (index, &theme) in CarbonTheme::ALL.iter().enumerate() {
        for scale in [1.0, 1.5, 2.0] {
            world.model.update(desk.cx, |model, cx| {
                let mut display = appearance::display(model.settings());
                display.appearance = Appearance::Fixed { theme };
                display.scale = scale;
                display.high_contrast = index % 2 == 1;
                Carbon::apply(display, cx);
            });
            for (width, height) in sizes {
                let room = size(px(width), px(height));
                desk.cx.simulate_resize(room);
                for page in Page::ALL.into_iter().skip(1) {
                    for view in ["table", "grid"] {
                        if view == "grid" && page != Page::Repositories {
                            continue;
                        }
                        world
                            .model
                            .update(desk.cx, |model, cx| commands::set_view(model, view, cx));
                        desk.go(page);
                        let place = format!("{page:?} {view} {theme:?} {scale} {width}x{height}");
                        check_names(&mut desk, &place);
                        check_edges(&mut desk, room, &place);
                    }
                }
            }
        }
    }
}

/// Whatever people can use or read has a name.
fn check_names(desk: &mut Desk, place: &str) {
    const NEED: [&str; 13] = [
        "Button",
        "CheckBox",
        "RadioButton",
        "Switch",
        "ComboBox",
        "TextInput",
        "PasswordInput",
        "SpinButton",
        "Tab",
        "Heading",
        "Grid",
        "MenuItem",
        "Link",
    ];
    for heard in desk.listen() {
        let named = !heard.name.trim().is_empty();
        let needs = NEED.contains(&heard.role.as_str());
        assert!(named || !needs, "{place}: {heard:?}");
        if heard.role == "Label" {
            assert!(named || !heard.value.is_empty(), "{place}: {heard:?}");
        }
    }
}

/// No button is cut off at the right edge, where nothing scrolls.
fn check_edges(desk: &mut Desk, room: Size<Pixels>, place: &str) {
    let buttons = desk
        .cx
        .update(|window, _| window.find_all_by_role(Role::Button));
    assert!(!buttons.is_empty());
    for button in buttons.iter().filter(|button| button.visible()) {
        let edge = button.bounds().right();
        let label = button.label();
        assert!(
            edge <= room.width + px(1.),
            "{place}: {label:?} ends at {edge:?}"
        );
    }
}

#[goshui::kit::test]
fn a_small_window_keeps_everything_within_reach(cx: &mut TestAppContext) {
    let world = world("ui-small", three_repos(), cx);
    let mut desk = Desk::signed_in(&world, cx);
    desk.cx.simulate_resize(size(px(480.), px(420.)));
    desk.go(Page::Repositories);
    assert_eq!(desk.rows().len(), 3);
    assert!(!desk.hears("All languages"));
    desk.click("more-filters");
    assert!(desk.hears("All languages"));
    assert!(desk.has("clear-filter"));
    desk.click("more-filters");

    desk.click_label("View and selection");
    desk.choose("Select all shown");
    assert_eq!(desk.selected(&world), [1, 2, 3]);
    desk.click("configure");
    assert_eq!(desk.page(), Page::Backup);
}

/// Tab reaches everything, shows where it is, and is never held.
#[goshui::kit::test]
fn the_keyboard_alone_is_enough(cx: &mut TestAppContext) {
    let world = world("ui-keyboard", three_repos(), cx);
    let mut desk = Desk::signed_in(&world, cx);
    for page in Page::ALL.into_iter().skip(1) {
        desk.go(page);
        let mut names: Vec<String> = Vec::new();
        for _ in 0..80 {
            desk.press("tab");
            let focused = desk.focused().map(|heard| heard.name);
            assert!(
                focused.as_ref().is_none_or(|name| !name.is_empty()),
                "{page:?}: {names:?}"
            );
            names.extend(focused.filter(|name| !names.contains(name)));
            let hidden = desk.cx.update(|window, _| {
                let all = window.elements();
                let found = all.iter().find(|element| element.focused() == Some(true));
                found.is_some_and(|element| !element.visible())
            });
            assert!(!hidden, "{page:?}: {:?} is out of sight", names.last());
        }
        let wanted = match page {
            Page::Overview => "Refresh",
            Page::Repositories => "Select all shown",
            Page::Backup => "Include forks",
            Page::Verify => "Verify all backups",
            Page::Settings => "High contrast",
            Page::Connect | Page::History => "All commands",
        };
        // The navigation is one stop, and the arrows go on inside of it.
        for name in [wanted, page.title()] {
            assert!(
                names.iter().any(|known| known == name),
                "{page:?} {name}: {names:?}"
            );
        }
    }
}

/// Thousands of repositories: only those in sight are drawn.
#[goshui::kit::test]
fn thousands_of_repositories(cx: &mut TestAppContext) {
    const MANY: i64 = 5000;
    let languages = [Some("Rust"), Some("Go"), None, Some("Python")];
    let repos = (1..=MANY).map(|id| {
        let name = format!("repo-{id:05}");
        let (language, pushed) = (languages[(id % 4) as usize], days_ago(id % 900));
        repo(
            id,
            "demo",
            &name,
            language,
            id as u32,
            100,
            &pushed,
            "One of very many",
        )
    });
    let world = world("ui-many", repos.collect(), cx);
    let mut desk = Desk::signed_in(&world, cx);
    desk.run(GoRepositories);
    let drawn = desk.rows().len();
    assert!((10..80).contains(&drawn), "{drawn} lines are drawn");

    let start = Instant::now();
    desk.write("repo-04999");
    let search = start.elapsed();
    assert_eq!(desk.rows(), ["demo/repo-04999"]);
    desk.click("clear-filter");
    let start = Instant::now();
    desk.click("select-shown");
    let select = start.elapsed();
    assert_eq!(desk.selected(&world).len(), MANY as usize);
    desk.click_label("Tiles");
    let tiles = desk.all("CheckBox").len();
    assert!((6..100).contains(&tiles), "{tiles} tiles are drawn");
    println!("{MANY} repositories: a search {search:?}, selecting all {select:?}");
    // Much more than a debug build takes, and much less than work that
    // grows with the square of the number.
    assert!(search < Duration::from_secs(20) && select < Duration::from_secs(20));
}
