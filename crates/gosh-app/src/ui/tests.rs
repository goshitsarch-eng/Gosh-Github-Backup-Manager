//! The window under the hands of a person: clicks, keys, sizes and themes,
//! and what a screen reader gets. GitHub is a server on this computer, and
//! git is the real one.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod backing_up;
mod browsing;
mod window;

use super::{Main, Page, WindowState};
use crate::fixtures::TOKEN;
use crate::model::tests::World;
use goshui::kit::component::{Root, WindowExt as _};
use goshui::kit::test::{TestQueryExt as _, TestWindowExt as _};
use goshui::kit::{
    Action, AppContext as _, ElementId, Entity, Modifiers, Pixels, Point, Role, Size,
    TestAppContext, VisualTestContext, point, px, size,
};
use goshui::platform::Store;
use serde_json::Value;
use std::time::Duration;

const ROOM: Size<Pixels> = size(px(1200.), px(800.));

/// The open window, and the hands and ears of the person before it.
struct Desk<'a> {
    main: Entity<Main>,
    cx: &'a mut VisualTestContext,
}

/// One element, as a screen reader gets it.
#[derive(Debug, Clone)]
struct Heard {
    role: String,
    name: String,
    value: String,
    aria: Value,
}

impl Heard {
    fn from_node(node: &Value) -> Option<Self> {
        let aria = node.get("aria")?.clone();
        let text = |key: &str| aria[key].as_str().unwrap_or_default().to_string();
        Some(Self {
            role: text("role"),
            name: text("label"),
            value: text("value"),
            aria,
        })
    }
}

impl<'a> Desk<'a> {
    /// The whole window, as the program opens it.
    fn open(world: &World, cx: &'a mut TestAppContext) -> Self {
        Self::open_with(world, WindowState::default(), None, cx)
    }

    fn open_with(
        world: &World,
        state: WindowState,
        store: Option<Store>,
        cx: &'a mut TestAppContext,
    ) -> Self {
        cx.update(|cx| {
            goshui::init(cx);
            cx.set_app_identity(crate::APP_ID, crate::NAME);
        });
        let model = world.model.clone();
        let mut main = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| Main::new(model, state, store.as_ref(), window, cx));
            main = Some(view.clone());
            Root::new(view, window, cx)
        });
        // From here on, two elements with one id stop the test.
        cx.simulate_accessibility_activation();
        cx.simulate_resize(ROOM);
        cx.run_until_parked();
        // An Enter right after a window comes to the front may belong to
        // another program, so dangerous buttons ignore it.
        cx.update(|window, _| window.activate_window());
        cx.executor().advance_clock(Duration::from_millis(3100));
        cx.run_until_parked();
        Self {
            main: main.unwrap(),
            cx,
        }
    }

    /// The same, with an account.
    fn signed_in(world: &World, cx: &'a mut TestAppContext) -> Self {
        let mut desk = Self::open(world, cx);
        world
            .model
            .update(desk.cx, |model, cx| model.sign_in_with(TOKEN, cx));
        desk.wait();
        assert_eq!(desk.page(), Page::Overview);
        desk
    }

    fn wait(&mut self) {
        self.cx.run_until_parked();
    }

    /// People stopped typing for a moment.
    fn pause(&mut self) {
        self.cx.executor().advance_clock(Duration::from_millis(400));
        self.wait();
    }

    fn page(&self) -> Page {
        self.main.read_with(self.cx, |main, _| main.page)
    }

    fn go(&mut self, page: Page) {
        let main = self.main.clone();
        self.cx
            .update(|window, cx| main.update(cx, |main, cx| main.go(page, window, cx)));
        self.wait();
        assert_eq!(self.page(), page);
    }

    fn click(&mut self, id: impl Into<ElementId>) {
        self.cx.update(|window, cx| window.click(id, cx));
        self.wait();
    }

    fn click_label(&mut self, label: &str) {
        let place = self
            .cx
            .update(|window, _| window.find_by_label(label).bounds().center());
        self.click_at(place);
    }

    /// Something in the navigation. A heading can have the same name.
    fn click_place(&mut self, label: &str) {
        let place = self.cx.update(|window, _| {
            let all = window.find_all_by_label(label);
            let mut buttons: Vec<_> = all
                .iter()
                .filter(|found| found.role() == Some(Role::Button))
                .collect();
            buttons.sort_by(|a, b| a.bounds().left().partial_cmp(&b.bounds().left()).unwrap());
            buttons.first().expect(label).bounds().center()
        });
        self.click_at(place);
    }

    fn click_at(&mut self, place: Point<Pixels>) {
        self.cx.simulate_click(place, Modifiers::default());
        self.wait();
    }

    fn press(&mut self, keys: &str) {
        for key in keys.split(' ') {
            self.cx.update(|window, cx| window.press(key, cx));
            self.wait();
        }
    }

    fn write(&mut self, text: &str) {
        self.cx.update(|window, cx| window.input(text, cx));
        self.wait();
    }

    fn run(&mut self, action: impl Action) {
        self.cx.dispatch_action(action);
        self.wait();
    }

    /// Work with git, which runs outside of the clock of the test.
    fn work(&mut self, world: &World) {
        self.cx.executor().allow_parking();
        self.wait();
        assert!(!world.model.read_with(self.cx, |model, _| model.is_busy()));
    }

    fn is_disabled(&mut self, id: &'static str) -> bool {
        self.cx.update(|window, _| window.find(id).disabled()) == Some(true)
    }

    fn has(&mut self, id: &'static str) -> bool {
        self.cx.update(|window, _| window.try_find(id).is_some())
    }

    fn has_dialog(&mut self) -> bool {
        self.cx.update(|window, cx| window.has_active_dialog(cx))
    }

    fn tree(&mut self) -> Value {
        self.cx.update(|window, _| window.refresh());
        self.wait();
        let tree = self.cx.update(|window, _| window.debug_a11y_tree_json());
        serde_json::from_str(&tree.unwrap()).unwrap()
    }

    /// Everything that a screen reader can reach now.
    fn listen(&mut self) -> Vec<Heard> {
        let tree = self.tree();
        let nodes = tree["nodes"].as_object().unwrap().values();
        nodes.filter_map(Heard::from_node).collect()
    }

    fn hears(&mut self, words: &str) -> bool {
        self.listen()
            .iter()
            .any(|heard| heard.name.contains(words) || heard.value.contains(words))
    }

    fn all(&mut self, role: &str) -> Vec<Heard> {
        self.listen()
            .into_iter()
            .filter(|heard| heard.role == role)
            .collect()
    }

    /// The control with the focus, as a screen reader names it.
    fn focused(&mut self) -> Option<Heard> {
        let tree = self.tree();
        let focus = tree["gpui_focus"].as_str()?;
        Heard::from_node(&tree["nodes"][focus])
    }

    /// Goes with Tab until the focus is on the control with this name.
    fn tab_to(&mut self, name: &str) {
        for _ in 0..80 {
            if self.focused().is_some_and(|heard| heard.name == name) {
                return;
            }
            self.press("tab");
        }
        panic!("Tab never reaches {name}");
    }

    /// Chooses from the open menu with the keyboard.
    fn choose(&mut self, name: &str) {
        let heard = self.listen();
        // What opens lies above the page, so it comes after it.
        let page = heard.iter().position(|heard| heard.role == "Main").unwrap();
        let entries = heard[page..]
            .iter()
            .filter(|heard| heard.role.starts_with("MenuItem"));
        // The keys skip what cannot be chosen now.
        let mut entries = entries.filter(|entry| !entry.aria["on_action"].is_null());
        let place = entries.position(|entry| entry.name == name).expect(name);
        self.press(&vec!["down"; place + 1].join(" "));
        self.press("enter");
    }

    /// The first column of the table, from the top.
    fn rows(&mut self) -> Vec<String> {
        self.all("GridCell")
            .into_iter()
            .filter(|cell| cell.aria["column_index"] == 0)
            .map(|cell| cell.name)
            .collect()
    }

    /// A place in the table of the repositories: a line, and how far it is
    /// from the left end of the page.
    fn in_table(&mut self, line: usize, x: f32) -> Point<Pixels> {
        const LINE: f32 = 32.;
        const NAVIGATION: f32 = 256.;
        let above = self
            .cx
            .update(|window, _| window.find("select-shown").bounds().bottom());
        point(
            px(NAVIGATION + x),
            above + px(8. + LINE * (line as f32 + 1.5)),
        )
    }

    fn selected(&self, world: &World) -> Vec<i64> {
        let mut all: Vec<i64> = world
            .model
            .read_with(self.cx, |model, _| model.selected.iter().copied().collect());
        all.sort_unstable();
        all
    }
}
