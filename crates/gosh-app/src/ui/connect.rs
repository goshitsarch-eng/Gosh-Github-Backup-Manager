//! The first page: what the application does, and signing in.

use super::{dialogs, follow, heading, open_link};
use crate::model::{DeviceSession, Model, ModelEvent, SignIn};
use crate::{NAME, TOKEN_PAGE};
use goshui::controls::{
    Button, ButtonKind, ContentSwitcher, CopyButton, Field, InlineLoading, InlineNotification,
    Link, Status, Surface,
};
use goshui::kit::component::input::{InputEvent, InputState};
use goshui::kit::component::live_region::LiveRegion;
use goshui::kit::{
    AppContext as _, Context, Div, Entity, IntoElement, ParentElement as _, Render, Styled as _,
    Subscription, Window, div, prelude::FluentBuilder as _,
};
use goshui::own_controls::readable;
use goshui::scroll::ScrollArea;
use goshui::theme::{CarbonText as _, scaled, scaled_px, type_style};
use goshui::{ActiveCarbon as _, CarbonIcon};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Token,
    Device,
}

pub struct ConnectPage {
    model: Entity<Model>,
    pub method: Method,
    pub token: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

impl ConnectPage {
    pub fn new(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let token = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("ghp_\u{2026} or github_pat_\u{2026}")
        });
        let subscriptions = vec![
            follow(&model, cx),
            cx.subscribe(&token, |this, _, event: &InputEvent, cx| match event {
                InputEvent::PressEnter { .. } => this.connect(cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }),
            cx.subscribe_in(&model, window, |this, _, event, window, cx| {
                // The secret does not stay in the field, whether it was
                // right or wrong.
                if matches!(
                    event,
                    ModelEvent::SignedIn | ModelEvent::SignedOut | ModelEvent::SignInFailed
                ) {
                    this.token
                        .update(cx, |token, cx| token.set_value("", window, cx));
                }
            }),
        ];
        Self {
            model,
            method: Method::Token,
            token,
            _subscriptions: subscriptions,
        }
    }

    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.method == Method::Token {
            self.token.update(cx, |token, cx| token.focus(window, cx));
        }
    }

    fn connect(&mut self, cx: &mut Context<Self>) {
        let token = self.token.read(cx).value();
        self.model
            .update(cx, |model, cx| model.sign_in_with(&token, cx));
    }

    pub fn choose(&mut self, method: Method, window: &mut Window, cx: &mut Context<Self>) {
        self.method = method;
        self.model.update(cx, |model, cx| model.cancel_sign_in(cx));
        self.focus(window, cx);
        cx.notify();
    }

    fn about(cx: &Context<Self>) -> Div {
        let carbon = cx.carbon();
        let facts = [
            (
                "copies",
                CarbonIcon::Copy,
                "Real clones, made by git",
                "Working copies you can open, or full mirrors.",
            ),
            (
                "local",
                CarbonIcon::VmdkDisk,
                "On your own disk",
                "Your token and your backups stay on this computer.",
            ),
            (
                "checked",
                CarbonIcon::TaskComplete,
                "Checked and restorable",
                "Verify every copy, and restore one in a click.",
            ),
        ];
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(scaled(24.))
            .child(dialogs::logo(56.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(scaled(8.))
                    .child(heading("product", NAME, 1, type_style::HEADING_03))
                    .child(
                        readable("purpose", "Keep a copy of every repository you care about.")
                            .text_color(carbon.text_secondary)
                            .type_style(type_style::BODY_01),
                    ),
            )
            .children(facts.map(|(id, icon, title, text)| {
                div()
                    .w_full()
                    .flex()
                    .items_start()
                    .gap(scaled(12.))
                    .child(
                        div()
                            .flex_none()
                            .text_color(carbon.icon_primary)
                            .child(icon.glyph().size(scaled(20.))),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(scaled(2.))
                            .child(readable(id, title).type_style(type_style::HEADING_COMPACT_01))
                            .child(readable((id, 1usize), text).text_color(carbon.text_secondary)),
                    )
            }))
    }

    fn token_form(&self, cx: &mut Context<Self>) -> Div {
        let model = self.model.read(cx);
        let busy = model.is_signing_in();
        let blank = self.token.read(cx).value().trim().is_empty();
        let field = Field::password("Personal access token", &self.token)
            .helper("Needs the scopes repo, read:user and read:org.")
            .disabled(busy);
        let link = self.model.clone();
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(scaled(24.))
            .child(div().w_full().child(match &model.sign_in_error {
                Some(error) => field.invalid(error.clone()),
                None => field,
            }))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(scaled(24.))
                    .child(
                        Button::new("connect", if busy { "Connecting" } else { "Connect" })
                            .loading(busy)
                            .disabled(blank)
                            .on_click(cx.listener(|this, _, _, cx| this.connect(cx))),
                    )
                    .child(
                        Link::new("create-token", "Create a token on GitHub")
                            .icon(CarbonIcon::Launch)
                            .on_click(move |_, cx| open_link(TOKEN_PAGE, &link, cx)),
                    ),
            )
    }

    fn device_form(&self, cx: &mut Context<Self>) -> Div {
        let model = self.model.read(cx);
        let form = div().flex().flex_col().items_start().gap(scaled(24.));
        if let SignIn::WaitingForPerson(session) = &model.sign_in {
            return form.child(self.device_code(session, cx));
        }
        let busy = model.is_signing_in();
        let label = if busy {
            "Connecting"
        } else {
            "Sign in with GitHub"
        };
        form.child(
            readable(
                "device-text",
                "You get a short code here and type it into GitHub in your browser. No token has \
                 to be copied.",
            )
            .text_color(cx.carbon().text_secondary),
        )
        .when_some(model.sign_in_error.clone(), |form, error| {
            form.child(InlineNotification::new(
                "device-error",
                Status::Error,
                error,
            ))
        })
        .child(
            Button::new("device-start", label)
                .loading(busy)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.model
                        .update(cx, |model, cx| model.start_device_sign_in(cx));
                })),
        )
    }

    fn device_code(&self, session: &DeviceSession, cx: &Context<Self>) -> Div {
        let code = session.code.user_code.clone();
        let (url, link) = (session.code.verification_uri.clone(), self.model.clone());
        let model = self.model.clone();
        div()
            .w_full()
            .flex()
            .flex_col()
            .items_start()
            .gap(scaled(16.))
            .child(readable("device-step", "Type this code into GitHub:"))
            .child(
                Surface::new().w_full().child(
                    div()
                        .px(scaled(16.))
                        .py(scaled(12.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(scaled(16.))
                        // Live, so that it is also spoken when it is there.
                        .child(
                            LiveRegion::new("device-code", code.clone())
                                .type_style(type_style::HEADING_04)
                                .font_family(goshui::assets::FONT_MONO),
                        )
                        .child(CopyButton::new("copy-code", code)),
                ),
            )
            // The countdown is for the eyes. Spoken once a second, it would
            // drown everything else.
            .child(
                div()
                    .text_color(cx.carbon().text_secondary)
                    .child(session.expiry()),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(scaled(8.))
                    .child(
                        Button::new("device-open", "Open GitHub")
                            .icon(CarbonIcon::Launch)
                            .on_click(move |_, _, cx| open_link(&url, &link, cx)),
                    )
                    .child(
                        Button::new("device-cancel", "Cancel")
                            .kind(ButtonKind::Ghost)
                            .on_click(move |_, _, cx| {
                                model.update(cx, |model, cx| model.cancel_sign_in(cx));
                            }),
                    ),
            )
            .child(InlineLoading::new("device-waiting", "Waiting for GitHub"))
    }
}

impl Render for ConnectPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let wide = window.viewport_size().width >= scaled_px(960., cx);
        let form = match self.method {
            Method::Token => self.token_form(cx),
            Method::Device => self.device_form(cx),
        };
        let sign_in = div()
            .w_full()
            .max_w(scaled(440.))
            .flex()
            .flex_col()
            .gap(scaled(24.))
            .child(heading(
                "sign-in",
                "Connect to GitHub",
                2,
                type_style::HEADING_03,
            ))
            .child(
                div().w_full().child(
                    ContentSwitcher::new("method", "Way to sign in")
                        .option("Token")
                        .option("Device code")
                        .selected(usize::from(self.method == Method::Device))
                        .on_select(cx.processor(|this: &mut Self, index: usize, window, cx| {
                            let method = [Method::Token, Method::Device][index.min(1)];
                            this.choose(method, window, cx);
                        })),
                ),
            )
            .child(form);
        let about = Self::about(cx).w_full().max_w(scaled(360.));
        ScrollArea::vertical("connect-page").child(
            div()
                .w_full()
                .min_h_full()
                .type_style(type_style::BODY_COMPACT_01)
                .px(scaled(if wide { 64. } else { 24. }))
                .py(scaled(if wide { 72. } else { 32. }))
                .flex()
                .items_start()
                .map(|columns| {
                    if wide {
                        columns.gap(scaled(96.)).child(about).child(sign_in)
                    } else {
                        // Who comes back wants the fields first.
                        columns
                            .flex_col()
                            .gap(scaled(48.))
                            .child(sign_in)
                            .child(about)
                    }
                }),
        )
    }
}
