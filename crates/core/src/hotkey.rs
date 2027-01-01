#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModifierSample {
    pub command: bool,
    pub option: bool,
    pub others: bool,
    pub presses: u32,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Chord {
    #[default]
    Idle,
    Holding {
        presses: u32,
        complete: bool,
    },
    Spent,
}

#[derive(Debug, Default)]
pub struct ChordTracker(Chord);

impl ChordTracker {
    pub fn update(&mut self, sample: ModifierSample) -> bool {
        let both = sample.command && sample.option;
        let any = sample.command || sample.option || sample.others;
        let (next, tapped) = match self.0 {
            Chord::Idle if any && !sample.others => (
                Chord::Holding {
                    presses: sample.presses,
                    complete: both,
                },
                false,
            ),
            Chord::Idle if any => (Chord::Spent, false),
            Chord::Holding { presses, .. } if sample.others || presses != sample.presses => {
                (Chord::Spent, false)
            }
            Chord::Holding { complete: true, .. } if !both => (Chord::Spent, true),
            Chord::Holding { presses, complete } => (
                Chord::Holding {
                    presses,
                    complete: complete || both,
                },
                false,
            ),
            current => (current, false),
        };
        self.0 = if any { next } else { Chord::Idle };
        tapped
    }
}

#[cfg(test)]
#[path = "hotkey_test.rs"]
mod tests;
