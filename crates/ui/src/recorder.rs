use std::time::{Duration, Instant};

use gpui::{
    Context, EventEmitter, Pixels, Render, SharedString, Size, Task, Window, div, prelude::*, px,
    rgba, size,
};
use nori_core::capture::clock;

use crate::editor::{SHADOW_ROOM, floating, text_button};

const WIDTH: f32 = 190.0;
const HEIGHT: f32 = 44.0;
const TICK: Duration = Duration::from_millis(250);

pub fn recorder_window() -> Size<Pixels> {
    size(
        px(WIDTH + SHADOW_ROOM * 2.0),
        px(HEIGHT + SHADOW_ROOM * 2.0),
    )
}

pub struct StopRecording;

enum Stage {
    Starting,
    Recording(Instant),
    Saving,
}

pub struct Recorder {
    stage: Stage,
    _ticking: Option<Task<()>>,
}

impl EventEmitter<StopRecording> for Recorder {}

impl Default for Recorder {
    fn default() -> Self {
        Self {
            stage: Stage::Starting,
            _ticking: None,
        }
    }
}

impl Recorder {
    pub fn status(&self) -> SharedString {
        match self.stage {
            Stage::Starting => "Starting".into(),
            Stage::Recording(started) => clock(started.elapsed().as_secs()).into(),
            Stage::Saving => "Saving".into(),
        }
    }

    pub fn started(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.stage, Stage::Starting) {
            return;
        }
        self.stage = Stage::Recording(Instant::now());
        self._ticking = Some(cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if view.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        }));
        cx.notify();
    }

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.stage, Stage::Saving) {
            self.stage = Stage::Saving;
            self._ticking = None;
            cx.emit(StopRecording);
            cx.notify();
        }
    }
}

impl Render for Recorder {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_recording = matches!(self.stage, Stage::Recording(_));
        let pill = floating("recorder", HEIGHT / 2.0)
            .size_full()
            .pl(px(16.0))
            .pr(px(7.0))
            .child(div().size(px(10.0)).rounded(px(5.0)).bg(if is_recording {
                rgba(0xff453aff)
            } else {
                rgba(0xffffff4d)
            }))
            .child(div().flex_1().child(self.status()))
            .when(!matches!(self.stage, Stage::Saving), |pill| {
                pill.child(
                    text_button("stop", "Stop")
                        .on_click(cx.listener(|view, _, _, cx| view.stop(cx))),
                )
            });
        div().size_full().p(px(SHADOW_ROOM)).child(pill)
    }
}

#[cfg(test)]
#[path = "recorder_test.rs"]
mod tests;
