//! Restricted straight-line resource verifier. Not connected to lowering.
//! Control flow, aliases beyond a single borrow, and calls are not modeled.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Init,
    Read,
    Borrow,
    EndBorrow,
    Mutate,
    Move,
    Drop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Empty,
    Unique,
    Borrowed,
    Consumed,
}

fn verify(events: &[Event]) -> bool {
    use Event::*;
    use State::*;
    let mut state = Empty;
    for event in events {
        state = match (state, *event) {
            (Empty, Init) => Unique,
            (Unique, Read | Mutate) => Unique,
            (Unique, Borrow) => Borrowed,
            (Borrowed, Read) => Borrowed,
            (Borrowed, EndBorrow) => Unique,
            (Unique, Move | Drop) => Consumed,
            _ => return false,
        };
    }
    matches!(state, Empty | Consumed)
}

#[cfg(test)]
mod tests {
    use super::{Event::*, verify};

    #[test]
    fn accepts_complete_lifetimes() {
        assert!(verify(&[]));
        assert!(verify(&[Init, Borrow, Read, EndBorrow, Mutate, Drop]));
        assert!(verify(&[Init, Move]));
    }

    #[test]
    fn rejects_invalid_transitions() {
        for events in [
            &[Read][..],
            &[Init],
            &[Init, Drop, Drop],
            &[Init, Move, Read],
            &[Init, Borrow, Mutate, EndBorrow, Drop],
            &[Init, Borrow, Drop],
            &[Init, Borrow, Move],
            &[Init, Borrow, Borrow],
            &[Init, EndBorrow, Drop],
            &[Init, Init, Drop],
        ] {
            assert!(!verify(events), "{events:?}");
        }
    }
}
