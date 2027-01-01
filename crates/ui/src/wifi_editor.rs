use std::{io, sync::Arc, time::Duration};

use gpui::{
    Context, CursorStyle, EventEmitter, FocusHandle, FontWeight, KeyDownEvent, Pixels, Render,
    SharedString, Size, Task, Window, canvas, div, fill, point, prelude::*, px, rgb, rgba, size,
};
use nori_core::wifi::{WifiSecurity, join_code, written_details};
use nori_platform_macos::{
    clipboard::copy_private,
    codes::QrCode,
    permission::Permission,
    wifi::{SavedPassword, WifiNetwork, joined_network, saved_password},
};

use crate::editor::{
    EditorClosed, PADDING, TOOLBAR, area, button, faded_in, panel, text_button, toolbar,
};

const WIDTH: f32 = 520.0;
const CODE_SIDE: f32 = 190.0;
const DETAILS_WIDTH: f32 = WIDTH - PADDING * 3.0 - CODE_SIDE;
const QUIET_MODULES: usize = 3;
const LOOK_AGAIN: Duration = Duration::from_secs(1);

pub fn wifi_window() -> Size<Pixels> {
    size(px(WIDTH), px(PADDING + CODE_SIDE + 8.0 + TOOLBAR))
}

pub struct WifiEditor {
    network: Option<WifiNetwork>,
    password: Option<SharedString>,
    code: Option<Arc<QrCode>>,
    message: Option<SharedString>,
    is_reading: bool,
    animates: bool,
    focus: FocusHandle,
    _drawing: Option<Task<()>>,
    _looking: Task<()>,
}

impl EventEmitter<EditorClosed> for WifiEditor {}

impl WifiEditor {
    pub fn new(
        network: Option<WifiNetwork>,
        animates: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let mut editor = Self {
            network,
            password: None,
            code: None,
            message: None,
            is_reading: false,
            animates,
            focus,
            _drawing: None,
            _looking: follow_network(cx),
        };
        editor.draw_code(cx);
        editor
    }

    pub fn code(&self) -> Option<&QrCode> {
        self.code.as_deref()
    }

    pub fn name(&self) -> SharedString {
        match &self.network {
            None => "Not connected".into(),
            Some(network) => match &network.name {
                Some(name) => name.clone().into(),
                None => "Hidden by macOS".into(),
            },
        }
    }

    pub fn shown_password(&self) -> SharedString {
        match self.network.as_ref().map(|network| network.security) {
            None => SharedString::default(),
            Some(WifiSecurity::Open) => "No password needed".into(),
            Some(WifiSecurity::Enterprise) => "Uses a work or school account".into(),
            Some(_) => self.password.clone().unwrap_or("••••••••".into()),
        }
    }

    pub fn status(&self) -> SharedString {
        match &self.message {
            Some(message) => message.clone(),
            None if self.needs_location() => "Allow Location to see the name".into(),
            None => SharedString::default(),
        }
    }

    pub fn show_network(&mut self, network: Option<WifiNetwork>, cx: &mut Context<Self>) {
        if self.network != network {
            self.network = network;
            self.password = None;
            self.message = None;
            self.is_reading = false;
            self.draw_code(cx);
        }
    }

    fn needs_location(&self) -> bool {
        let network = self.network.as_ref();
        network.is_some_and(|network| network.name.is_none())
    }

    fn can_show_password(&self) -> bool {
        self.password.is_none()
            && self.network.as_ref().is_some_and(|network| {
                network.name.is_some()
                    && matches!(network.security, WifiSecurity::Wep | WifiSecurity::Personal)
            })
    }

    fn code_message(&self) -> &'static str {
        match &self.network {
            None => "Connect to Wi-Fi to see its code",
            Some(network) if network.security == WifiSecurity::Enterprise => {
                "Work and school networks can't be shared with a code"
            }
            Some(network) if network.name.is_none() => "The code needs the network's name",
            _ => "Show the password to make the code",
        }
    }

    fn described(
        &self,
        describe: fn(&str, &str, WifiSecurity) -> Option<String>,
    ) -> Option<String> {
        let network = self.network.as_ref()?;
        let password = self.password.as_deref().unwrap_or_default();
        describe(network.name.as_deref()?, password, network.security)
    }

    pub fn details(&self) -> Option<String> {
        self.described(written_details)
    }

    fn draw_code(&mut self, cx: &mut Context<Self>) {
        let text = self.described(join_code);
        self.code = None;
        self._drawing = text.map(|text| {
            let drawing = cx
                .background_executor()
                .spawn(async move { QrCode::new(&text) });
            cx.spawn(async move |editor, cx| {
                let code = drawing.await.map(Arc::new);
                let _ = editor.update(cx, |editor, cx| {
                    editor.code = code;
                    cx.notify();
                });
            })
        });
        cx.notify();
    }

    fn ask_for_password(&mut self, cx: &mut Context<Self>) {
        let name = self.network.as_ref().and_then(|found| found.name.clone());
        let Some(name) = name.filter(|_| !self.is_reading) else {
            return;
        };
        self.is_reading = true;
        self.message = Some("Asking macOS".into());
        cx.notify();
        let asked = name.clone();
        let reading = cx
            .background_executor()
            .spawn(async move { saved_password(&asked) });
        cx.spawn(async move |editor, cx| {
            let result = reading.await;
            let _ = editor.update(cx, |editor, cx| editor.read_password(&name, result, cx));
        })
        .detach();
    }

    fn read_password(
        &mut self,
        name: &str,
        result: io::Result<SavedPassword>,
        cx: &mut Context<Self>,
    ) {
        let current = self
            .network
            .as_ref()
            .and_then(|found| found.name.as_deref());
        if current != Some(name) {
            return;
        }
        self.is_reading = false;
        self.message = match result {
            Ok(SavedPassword::Found(password)) => {
                self.password = Some(password.into());
                None
            }
            Ok(SavedPassword::Missing) => Some("No saved password on this Mac".into()),
            Ok(SavedPassword::Refused) => None,
            Err(error) => {
                eprintln!("The Wi-Fi password was not read: {error}");
                Some("macOS didn't share the password".into())
            }
        };
        self.draw_code(cx);
    }

    fn copy_details(&mut self, cx: &mut Context<Self>) {
        if self.details().is_some_and(|details| copy_private(&details)) {
            self.message = Some("Name and password copied".into());
            cx.notify();
        }
    }

    fn key_pressed(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            cx.emit(EditorClosed);
            cx.stop_propagation();
        }
    }

    fn render_code(&self) -> impl IntoElement + use<> {
        let code = self.code.clone();
        let is_empty = code.is_none();
        area(WIDTH - PADDING - CODE_SIDE, PADDING, CODE_SIDE, CODE_SIDE)
            .rounded(px(12.0))
            .bg(if is_empty {
                rgba(0xffffff0d)
            } else {
                rgba(0xffffffff)
            })
            .flex()
            .items_center()
            .justify_center()
            .when(is_empty, |place| {
                place
                    .px_4()
                    .text_center()
                    .text_size(px(12.0))
                    .text_color(rgba(0xffffff66))
                    .child(div().w_full().child(self.code_message()))
            })
            .when_some(code, |place, code| {
                place.child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, _, window, _| {
                            let across = code.side + QUIET_MODULES * 2;
                            let scale = window.scale_factor();
                            let module = (bounds.size.width.as_f32() * scale / across as f32)
                                .floor()
                                / scale;
                            let inset =
                                (bounds.size.width.as_f32() - module * code.side as f32) / 2.0;
                            let start = bounds.origin + point(px(inset), px(inset));
                            for (index, _) in
                                code.dark.iter().enumerate().filter(|(_, dark)| **dark)
                            {
                                let (column, row) = (index % code.side, index / code.side);
                                let origin = start
                                    + point(px(column as f32 * module), px(row as f32 * module));
                                let square =
                                    gpui::Bounds::new(origin, size(px(module), px(module)));
                                window.paint_quad(fill(square, rgb(0x000000)));
                            }
                        },
                    )
                    .size_full(),
                )
            })
    }
}

fn follow_network(cx: &mut Context<WifiEditor>) -> Task<()> {
    cx.spawn(async move |editor, cx| {
        loop {
            cx.background_executor().timer(LOOK_AGAIN).await;
            let looking = cx.background_executor().spawn(async { joined_network() });
            let network = looking.await;
            let shown = editor.update(cx, |editor, cx| editor.show_network(network, cx));
            if shown.is_err() {
                return;
            }
        }
    })
}

fn detail(label: &'static str, value: SharedString, is_known: bool) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(3.0))
        .child(
            div()
                .text_size(px(12.0))
                .text_color(rgba(0xffffff80))
                .child(label),
        )
        .child(
            div()
                .text_size(px(16.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if is_known {
                    rgba(0xffffffeb)
                } else {
                    rgba(0xffffff80)
                })
                .child(value),
        )
}

impl Render for WifiEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = self.needs_location().then(|| {
            div().child(
                text_button("settings", "Open Settings")
                    .on_click(|_, _, _| Permission::Location.open_settings()),
            )
        });
        let has_name = self
            .network
            .as_ref()
            .is_some_and(|network| network.name.is_some());
        let details = area(PADDING, PADDING, DETAILS_WIDTH, CODE_SIDE)
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(detail("Wi-Fi name", self.name(), has_name))
            .when(self.network.is_some(), |details| {
                details.child(detail(
                    "Password",
                    self.shown_password(),
                    self.password.is_some(),
                ))
            })
            .when(self.can_show_password(), |details| {
                details.child(
                    div().flex().child(
                        text_button("show", "Show password")
                            .on_click(cx.listener(|editor, _, _, cx| editor.ask_for_password(cx))),
                    ),
                )
            });
        let panel = panel("wifi-editor")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_pressed))
            .cursor(CursorStyle::Arrow)
            .child(details)
            .child(self.render_code())
            .child(toolbar(
                button("cancel", include_bytes!("../assets/lucide/x.svg"), true)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(EditorClosed))),
                self.status(),
                settings,
                button(
                    "copy",
                    include_bytes!("../assets/lucide/copy.svg"),
                    self.details().is_some(),
                )
                .on_click(cx.listener(|editor, _, _, cx| editor.copy_details(cx))),
            ));
        faded_in(panel, self.animates)
    }
}

#[cfg(test)]
#[path = "wifi_editor_test.rs"]
mod tests;
