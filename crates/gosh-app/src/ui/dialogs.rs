//! Questions, and the window about the application.

use crate::model::Model;
use crate::{LOGO, NAME, PROJECT};
use goshui::controls::{Field, Modal, ModalSize};
use goshui::desktop::AboutDialog;
use goshui::kit::component::WindowExt as _;
use goshui::kit::component::input::{InputEvent, InputState};
use goshui::kit::{
    App, AppContext as _, Context, Entity, Image, ImageFormat, IntoElement, ParentElement as _,
    Render, SharedString, Styled as _, Subscription, Window, div, img,
};
use goshui::theme::scaled;
use std::rc::Rc;
use std::sync::{Arc, LazyLock};

/// The icon of the application, decoded once.
static ICON: LazyLock<Arc<Image>> =
    LazyLock::new(|| Arc::new(Image::from_bytes(ImageFormat::Png, LOGO.to_vec())));

pub fn logo(size: f32) -> impl IntoElement {
    img(ICON.clone()).flex_none().size(scaled(size))
}

pub fn sign_out(model: &Entity<Model>, window: &mut Window, cx: &mut App) {
    let model = model.clone();
    Modal::new("Disconnect account?")
        .size(ModalSize::ExtraSmall)
        .text(
            "This removes the saved token from this computer. Your settings, the history and \
             your backups stay.",
        )
        .danger("Disconnect", move |_, cx| {
            model.update(cx, |model, cx| model.sign_out(cx));
            true
        })
        .open(window, cx);
}

pub fn clear_history(model: &Entity<Model>, window: &mut Window, cx: &mut App) {
    let model = model.clone();
    Modal::new("Clear backup history?")
        .size(ModalSize::ExtraSmall)
        .text("Local backups will stay on disk.")
        .danger("Clear history", move |_, cx| {
            model.update(cx, |model, cx| model.clear_history(cx));
            true
        })
        .open(window, cx);
}

pub fn stop_and_quit(
    model: &Entity<Model>,
    window: &mut Window,
    cx: &mut App,
    answered: impl Fn(&mut App) + 'static,
) {
    let model = model.clone();
    let answered = Rc::new(answered);
    let cancelled = answered.clone();
    Modal::new("Stop backup and quit?")
        .size(ModalSize::ExtraSmall)
        .text("Active clones will be stopped; incomplete clones are discarded.")
        .danger("Stop and quit", move |_, cx| {
            answered(cx);
            model.update(cx, |model, cx| model.stop_and_quit(cx));
            true
        })
        .cancel("Keep backing up")
        .on_cancel(move |_, cx| {
            cancelled(cx);
            true
        })
        .open(window, cx);
}

pub fn about(window: &mut Window, cx: &mut App) {
    AboutDialog::new(NAME)
        .logo(|_, _| logo(64.))
        .version(env!("CARGO_PKG_VERSION"))
        .text("Local backups of your GitHub repositories, made with git.")
        .detail("Interface", "GoshUI-GPUI 1.0.1 on GPUI 0.3.0")
        .copyright("\u{a9} 2024\u{2013}2026 Gosh-Its-Arch")
        .link("Source code", PROJECT)
        .link("Report an issue", format!("{PROJECT}/issues"))
        .license(NAME, "GNU Affero General Public License 3.0 only")
        .license("Carbon Design System", "Apache License 2.0")
        .license("IBM Plex", "SIL Open Font License 1.1")
        .open(window, cx);
}

/// Checks a name and keeps it, or says what is wrong with it.
type Submit = Rc<dyn Fn(&str, &mut Window, &mut App) -> Result<(), SharedString>>;

/// The one field of the dialog for a name.
struct NameQuestion {
    label: SharedString,
    helper: SharedString,
    input: Entity<InputState>,
    problem: Option<SharedString>,
    submit: Submit,
    _enter: Subscription,
}

impl NameQuestion {
    /// Returns whether the dialog can close.
    fn answer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let name = self.input.read(cx).value();
        self.problem = (self.submit.clone())(&name, window, cx).err();
        cx.notify();
        self.problem.is_none()
    }
}

impl Render for NameQuestion {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let field = Field::text(self.label.clone(), &self.input).helper(self.helper.clone());
        div().w_full().child(match &self.problem {
            Some(problem) => field.invalid(problem.clone()),
            None => field,
        })
    }
}

pub struct NameDialog {
    pub title: &'static str,
    pub label: &'static str,
    pub helper: SharedString,
    pub name: SharedString,
}

/// Asks for a name, for example of a preset.
pub fn ask_name(
    dialog: NameDialog,
    window: &mut Window,
    cx: &mut App,
    submit: impl Fn(&str, &mut Window, &mut App) -> Result<(), SharedString> + 'static,
) {
    let question =
        cx.new(|cx: &mut Context<NameQuestion>| {
            let input = cx.new(|cx| InputState::new(window, cx).default_value(dialog.name));
            input.update(cx, |input, cx| input.focus(window, cx));
            let enter =
                cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
                    match event {
                        InputEvent::PressEnter { .. } => {
                            if this.answer(window, cx) {
                                window.close_dialog(cx);
                            }
                        }
                        InputEvent::Change if this.problem.is_some() => {
                            this.problem = None;
                            cx.notify();
                        }
                        _ => {}
                    }
                });
            NameQuestion {
                label: dialog.label.into(),
                helper: dialog.helper,
                input,
                problem: None,
                submit: Rc::new(submit),
                _enter: enter,
            }
        });
    let (body, answer) = (question.clone(), question);
    Modal::new(dialog.title)
        .size(ModalSize::ExtraSmall)
        .body(move |_, _| body.clone())
        .confirm("Save", move |window, cx| {
            answer.update(cx, |question, cx| question.answer(window, cx))
        })
        .open(window, cx);
}
