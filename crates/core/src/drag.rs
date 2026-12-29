#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DragSample {
    pub button_down: bool,
    pub option_down: bool,
    pub pasteboard_change_count: isize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragAction {
    Open,
    Release,
}

#[derive(Debug, Default)]
pub struct DragTracker {
    idle_change_count: Option<isize>,
    open: bool,
}

impl DragTracker {
    pub fn update(
        &mut self,
        sample: DragSample,
        has_files: impl FnOnce() -> bool,
    ) -> Option<DragAction> {
        let idle_change_count = *self
            .idle_change_count
            .get_or_insert(sample.pasteboard_change_count);

        if !sample.button_down {
            self.idle_change_count = Some(sample.pasteboard_change_count);
            return std::mem::take(&mut self.open).then_some(DragAction::Release);
        }

        let dragging = sample.pasteboard_change_count != idle_change_count;
        if !self.open && dragging && sample.option_down && has_files() {
            self.open = true;
            return Some(DragAction::Open);
        }
        None
    }
}

#[cfg(test)]
#[path = "drag_test.rs"]
mod tests;
