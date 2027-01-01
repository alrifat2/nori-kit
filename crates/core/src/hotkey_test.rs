use super::*;

const NOTHING: ModifierSample = ModifierSample {
    command: false,
    option: false,
    others: false,
    presses: 7,
};
const COMMAND: ModifierSample = ModifierSample {
    command: true,
    ..NOTHING
};
const OPTION: ModifierSample = ModifierSample {
    option: true,
    ..NOTHING
};
const BOTH: ModifierSample = ModifierSample {
    command: true,
    ..OPTION
};

fn taps(samples: &[ModifierSample]) -> usize {
    let mut tracker = ChordTracker::default();
    samples
        .iter()
        .filter(|sample| tracker.update(**sample))
        .count()
}

#[test]
fn tapping_both_keys_opens_once_whatever_the_order() {
    assert_eq!(taps(&[NOTHING, BOTH, NOTHING]), 1);
    assert_eq!(taps(&[COMMAND, BOTH, OPTION, NOTHING]), 1);
    assert_eq!(taps(&[OPTION, BOTH, BOTH, COMMAND, NOTHING]), 1);
    assert_eq!(taps(&[BOTH, NOTHING, BOTH, NOTHING]), 2);
}

#[test]
fn one_key_alone_does_nothing() {
    assert_eq!(taps(&[COMMAND, NOTHING, OPTION, NOTHING]), 0);
    assert_eq!(taps(&[BOTH, BOTH]), 0);
}

#[test]
fn shortcuts_and_clicks_that_use_both_keys_are_left_alone() {
    let typed = |sample| ModifierSample {
        presses: 8,
        ..sample
    };
    assert_eq!(taps(&[BOTH, typed(BOTH), typed(NOTHING)]), 0);
    assert_eq!(taps(&[BOTH, typed(NOTHING)]), 0);
    assert_eq!(
        taps(&[COMMAND, typed(COMMAND), typed(BOTH), typed(NOTHING)]),
        0
    );
}

#[test]
fn other_modifiers_spoil_it_until_every_key_is_up() {
    let shifted = ModifierSample {
        others: true,
        ..BOTH
    };
    assert_eq!(taps(&[BOTH, shifted, BOTH, NOTHING]), 0);
    assert_eq!(taps(&[shifted, BOTH, NOTHING]), 0);
    assert_eq!(taps(&[shifted, NOTHING, BOTH, NOTHING]), 1);
    assert_eq!(taps(&[BOTH, COMMAND, BOTH, COMMAND, NOTHING]), 1);
}
