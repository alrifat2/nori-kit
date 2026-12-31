use super::*;

fn order(board: &PageBoard) -> Vec<usize> {
    board.pages().iter().map(|page| page.page).collect()
}

fn chosen(board: &PageBoard) -> Vec<usize> {
    board
        .selected_pages()
        .iter()
        .map(|page| page.page)
        .collect()
}

#[test]
fn turning_changes_the_selection_or_every_page() {
    let turns =
        |board: &PageBoard| -> Vec<u8> { board.pages().iter().map(|page| page.turns).collect() };
    let mut board = PageBoard::new(3);
    board.turn();
    assert_eq!(turns(&board), [1, 1, 1]);
    board.toggle(1);
    for _ in 0..3 {
        board.turn();
    }
    assert_eq!(turns(&board), [1, 0, 1]);
    assert!(board.is_changed());
}

#[test]
fn deleting_keeps_at_least_one_page_and_can_be_undone() {
    let mut board = PageBoard::new(4);
    assert!(!board.can_delete());
    board.toggle(0);
    board.toggle(2);
    board.delete();
    assert_eq!(order(&board), [1, 3]);
    assert_eq!(board.selected(), 0);
    board.select_all();
    assert!(!board.can_delete());
    board.delete();
    assert_eq!(order(&board), [1, 3]);
    board.undo();
    assert_eq!(order(&board), [0, 1, 2, 3]);
    assert_eq!(chosen(&board), [0, 2]);
    assert!(!board.is_changed() && !board.can_undo());
    board.undo();
}

#[test]
fn one_page_moves_to_the_gap_and_the_selection_follows() {
    let mut board = PageBoard::new(4);
    board.toggle(3);
    board.move_to(0, 3);
    assert_eq!(order(&board), [1, 2, 0, 3]);
    assert_eq!(chosen(&board), [3]);
    board.move_to(2, 0);
    assert_eq!(order(&board), [0, 1, 2, 3]);
    assert!(!board.is_changed());
}

#[test]
fn selected_pages_move_together_and_stay_selected() {
    let mut board = PageBoard::new(5);
    board.toggle(0);
    board.toggle(3);
    board.move_to(3, 5);
    assert_eq!(order(&board), [1, 2, 4, 0, 3]);
    assert_eq!(chosen(&board), [0, 3]);
    board.move_to(4, 1);
    assert_eq!(order(&board), [1, 0, 3, 2, 4]);
}

#[test]
fn moves_that_change_nothing_are_not_remembered() {
    let mut board = PageBoard::new(3);
    for gap in [1, 2] {
        board.move_to(1, gap);
    }
    board.move_to(9, 0);
    assert!(!board.can_undo());
}

#[test]
fn ranges_reach_from_the_nearest_selected_page() {
    let mut board = PageBoard::new(9);
    board.select_through(2);
    assert_eq!(chosen(&board), [2]);
    board.select_through(5);
    assert_eq!(chosen(&board), [2, 3, 4, 5]);
    board.toggle(4);
    assert_eq!(chosen(&board), [2, 3, 5]);
    board.select_through(20);
    board.toggle(20);
    assert_eq!(board.selected(), 3);
    board.select_none();
    assert_eq!(board.selected(), 0);
}

#[test]
fn the_grid_finds_pages_gaps_and_what_is_on_screen() {
    let grid = PageGrid {
        width: 330.0,
        cell: (100.0, 150.0),
    };
    assert_eq!(grid.columns(), 3);
    assert_eq!(grid.position(4), (115.0, 150.0));
    assert_eq!(grid.height(7), 450.0);
    assert_eq!(grid.place_at((120.0, 160.0), 7), Some(4));
    assert_eq!(grid.place_at((120.0, 310.0), 7), None);
    assert_eq!(grid.place_at((5.0, 10.0), 7), None);
    assert_eq!(grid.place_at((325.0, 10.0), 7), None);
    assert_eq!(grid.gap_at((50.0, 10.0), 7), 0);
    assert_eq!(grid.gap_at((80.0, 10.0), 7), 1);
    assert_eq!(grid.gap_at((330.0, 10.0), 7), 3);
    assert_eq!(grid.gap_at((330.0, 900.0), 7), 7);
    assert_eq!(grid.shown(160.0, 200.0, 7), 3..7);
    assert_eq!(grid.shown(0.0, 150.0, 2), 0..2);
}

#[test]
fn few_pages_grow_to_fill_the_room_and_many_scroll() {
    let fitted = |count, room| PageGrid::fitted(count, (100.0, 150.0), room, 2.0);
    let room = (450.0, 320.0);

    let one = fitted(1, room);
    assert_eq!((one.columns(), one.cell), (1, (200.0, 300.0)));

    let six = fitted(6, room);
    assert_eq!((six.columns(), six.cell), (4, (106.0, 160.0)));
    assert!(six.width <= room.0 && six.height(6) <= room.1);

    let many = fitted(40, room);
    assert_eq!((many.columns(), many.cell), (4, (112.0, 168.0)));
    assert!(many.width <= room.0 && many.height(40) > room.1);

    let cramped = fitted(3, (80.0, 90.0));
    assert_eq!((cramped.columns(), cramped.cell), (1, (60.0, 90.0)));
}
