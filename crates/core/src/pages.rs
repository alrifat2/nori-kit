use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PlacedPage {
    pub page: usize,
    pub turns: u8,
}

impl PlacedPage {
    pub fn unchanged(count: usize) -> Vec<Self> {
        (0..count).map(|page| Self { page, turns: 0 }).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Arrangement {
    pages: Vec<PlacedPage>,
    selected: BTreeSet<usize>,
}

#[derive(Debug, Clone)]
pub struct PageBoard {
    count: usize,
    now: Arrangement,
    earlier: Vec<Arrangement>,
}

impl PageBoard {
    pub fn new(count: usize) -> Self {
        Self {
            count,
            now: Arrangement {
                pages: PlacedPage::unchanged(count),
                selected: BTreeSet::new(),
            },
            earlier: Vec::new(),
        }
    }

    pub fn pages(&self) -> &[PlacedPage] {
        &self.now.pages
    }

    pub fn is_selected(&self, place: usize) -> bool {
        self.now.selected.contains(&place)
    }

    pub fn selected(&self) -> usize {
        self.now.selected.len()
    }

    pub fn selected_pages(&self) -> Vec<PlacedPage> {
        let places = self.now.selected.iter();
        places.map(|place| self.now.pages[*place]).collect()
    }

    pub fn is_changed(&self) -> bool {
        self.now.pages != PlacedPage::unchanged(self.count)
    }

    pub fn can_undo(&self) -> bool {
        !self.earlier.is_empty()
    }

    pub fn can_delete(&self) -> bool {
        (1..self.now.pages.len()).contains(&self.now.selected.len())
    }

    pub fn toggle(&mut self, place: usize) {
        if place < self.now.pages.len() && !self.now.selected.remove(&place) {
            self.now.selected.insert(place);
        }
    }

    pub fn select_through(&mut self, place: usize) {
        if place >= self.now.pages.len() {
            return;
        }
        let nearest = self
            .now
            .selected
            .iter()
            .copied()
            .min_by_key(|selected| selected.abs_diff(place))
            .unwrap_or(place);
        self.now
            .selected
            .extend(nearest.min(place)..=nearest.max(place));
    }

    pub fn select_all(&mut self) {
        self.now.selected = (0..self.now.pages.len()).collect();
    }

    pub fn select_none(&mut self) {
        self.now.selected.clear();
    }

    pub fn turn(&mut self) {
        self.remember();
        let everything = self.now.selected.is_empty();
        for (place, page) in self.now.pages.iter_mut().enumerate() {
            if everything || self.now.selected.contains(&place) {
                page.turns = (page.turns + 1) % 4;
            }
        }
    }

    pub fn delete(&mut self) {
        if !self.can_delete() {
            return;
        }
        self.remember();
        let selected = std::mem::take(&mut self.now.selected);
        let mut place = 0;
        self.now.pages.retain(|_| {
            place += 1;
            !selected.contains(&(place - 1))
        });
    }

    pub fn move_to(&mut self, place: usize, gap: usize) {
        if place >= self.now.pages.len() {
            return;
        }
        let was_selected = self.is_selected(place);
        let moving = if was_selected {
            self.now.selected.clone()
        } else {
            BTreeSet::from([place])
        };
        let split = |range: std::ops::Range<usize>| {
            let kept = range.filter(|place| !moving.contains(place));
            kept.collect::<Vec<_>>()
        };
        let gap = gap.min(self.now.pages.len());
        let before = split(0..gap);
        let after = split(gap..self.now.pages.len());
        let start = before.len();
        let order: Vec<_> = before
            .into_iter()
            .chain(moving.iter().copied())
            .chain(after)
            .collect();
        if order.iter().copied().eq(0..order.len()) {
            return;
        }
        self.remember();
        self.now.pages = order.iter().map(|place| self.now.pages[*place]).collect();
        self.now.selected = if was_selected {
            (start..start + moving.len()).collect()
        } else {
            let selected = |place: &usize| self.now.selected.contains(place);
            let places = order.iter().enumerate();
            places
                .filter(|(_, old)| selected(old))
                .map(|(place, _)| place)
                .collect()
        };
    }

    pub fn undo(&mut self) {
        if let Some(earlier) = self.earlier.pop() {
            self.now = earlier;
        }
    }

    fn remember(&mut self) {
        self.earlier.push(self.now.clone());
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageGrid {
    pub width: f32,
    pub cell: (f32, f32),
}

impl PageGrid {
    pub fn fitted(count: usize, smallest: (f32, f32), room: (f32, f32), most_scale: f32) -> Self {
        let count = count.max(1);
        let scale = |columns: usize, rows: usize| {
            (room.0 / (columns as f32 * smallest.0))
                .min(room.1 / (rows as f32 * smallest.1))
                .min(most_scale)
        };
        let whole = (1..=count)
            .map(|columns| (columns, scale(columns, count.div_ceil(columns))))
            .filter(|(_, scale)| *scale >= 1.0)
            .max_by(|one, other| one.1.total_cmp(&other.1));
        let (columns, scale) = whole.unwrap_or_else(|| {
            let columns = ((room.0 / smallest.0) as usize).clamp(1, count);
            (columns, scale(columns, 1))
        });
        let cell = (
            (smallest.0 * scale).floor().max(1.0),
            (smallest.1 * scale).floor().max(1.0),
        );
        Self {
            width: columns as f32 * cell.0,
            cell,
        }
    }

    pub fn columns(&self) -> usize {
        ((self.width / self.cell.0) as usize).max(1)
    }

    pub fn position(&self, place: usize) -> (f32, f32) {
        let columns = self.columns();
        let left = (self.width - columns as f32 * self.cell.0) / 2.0;
        (
            left + (place % columns) as f32 * self.cell.0,
            (place / columns) as f32 * self.cell.1,
        )
    }

    pub fn height(&self, count: usize) -> f32 {
        count.div_ceil(self.columns()) as f32 * self.cell.1
    }

    pub fn place_at(&self, (x, y): (f32, f32), count: usize) -> Option<usize> {
        let column = (x - self.position(0).0) / self.cell.0;
        let row = y / self.cell.1;
        if column < 0.0 || row < 0.0 || column >= self.columns() as f32 {
            return None;
        }
        let place = row as usize * self.columns() + column as usize;
        (place < count).then_some(place)
    }

    pub fn gap_at(&self, (x, y): (f32, f32), count: usize) -> usize {
        let columns = self.columns();
        let column = ((x - self.position(0).0) / self.cell.0).round();
        let row = (y / self.cell.1).max(0.0) as usize;
        (row * columns + column.clamp(0.0, columns as f32) as usize).min(count)
    }

    pub fn shown(&self, top: f32, height: f32, count: usize) -> std::ops::Range<usize> {
        let columns = self.columns();
        let first = (top / self.cell.1).max(0.0) as usize * columns;
        let last = ((top + height) / self.cell.1).max(0.0).ceil() as usize * columns;
        first.min(count)..last.min(count)
    }
}

#[cfg(test)]
#[path = "pages_test.rs"]
mod tests;
