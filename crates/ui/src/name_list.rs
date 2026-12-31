use std::{path::Path, sync::Arc};

use gpui::{Div, SharedString, UniformList, div, prelude::*, px, rgba, uniform_list};

pub(crate) const ROW_HEIGHT: f32 = 24.0;
pub(crate) const MOST_ROWS: usize = 8;

pub(crate) type NamePair = (SharedString, SharedString);

pub(crate) fn list_height(count: usize) -> f32 {
    count.clamp(1, MOST_ROWS) as f32 * ROW_HEIGHT
}

pub(crate) fn name_list(id: &'static str, pairs: Arc<[NamePair]>) -> UniformList {
    uniform_list(id, pairs.len(), move |range, _, _| {
        range.map(|index| row(&pairs[index])).collect()
    })
    .size_full()
}

pub(crate) fn row((from, to): &NamePair) -> Div {
    div()
        .h(px(ROW_HEIGHT))
        .w_full()
        .flex()
        .items_center()
        .gap_3()
        .text_size(px(12.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(rgba(0xffffff80))
                .child(from.clone()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(rgba(0xffffffe6))
                .child(to.clone()),
        )
}

pub(crate) fn file_name(path: &Path) -> SharedString {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned().into()
}

pub(crate) fn name_in_folder(path: &Path) -> SharedString {
    match path.parent().and_then(Path::file_name) {
        Some(folder) => format!("{}/{}", folder.to_string_lossy(), file_name(path)).into(),
        None => file_name(path),
    }
}
