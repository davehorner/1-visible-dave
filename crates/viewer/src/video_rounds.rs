//! One logical turn per track. Changing its rendering surface is not a new turn.
pub(super) fn routes(
    main_failed: [bool; 2],
    wall_failed: [bool; 2],
    walls: bool,
) -> [Option<usize>; 2] {
    let prefer_walls = walls && main_failed.iter().any(|&failed| failed);
    std::array::from_fn(|i| {
        if prefer_walls && !wall_failed[i] {
            Some(i + 2)
        } else if !main_failed[i] {
            Some(i)
        } else {
            None
        }
    })
}

#[derive(Clone, Default)]
pub(super) struct Round {
    finished: [bool; 2],
}

impl Round {
    pub(super) fn finish(
        &mut self,
        current: usize,
        available: [bool; 2],
        first: usize,
    ) -> Option<usize> {
        self.finished[current] = true;
        let remaining = |done: [bool; 2]| {
            [first, first ^ 1]
                .into_iter()
                .find(|&i| available[i] && !done[i])
        };
        if let Some(next) = remaining(self.finished) {
            return Some(next);
        }
        self.finished = [false; 2];
        remaining(self.finished)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shuffled_rounds_only_repeat_at_the_boundary() {
        let mut round = Round::default();
        let mut active = 0;
        for first in [1, 0, 0, 1] {
            let second = round.finish(active, [true; 2], active).unwrap();
            assert_eq!(second, active ^ 1);
            active = round.finish(second, [true; 2], first).unwrap();
            assert_eq!(active, first);
        }
    }

    #[test]
    fn blocked_players_use_walls_then_one_available_surface() {
        assert_eq!(routes([false; 2], [false; 2], true), [Some(0), Some(1)]);
        assert_eq!(routes([true; 2], [false; 2], true), [Some(2), Some(3)]);
        assert_eq!(routes([true; 2], [true, false], true), [None, Some(3)]);
        assert_eq!(
            routes([true, false], [false, true], true),
            [Some(2), Some(1)]
        );
        assert_eq!(routes([true; 2], [false; 2], false), [None, None]);
        let mut round = Round::default();
        assert_eq!(round.finish(1, [false, true], 0), Some(1));
        assert_eq!(round.finish(1, [false, false], 0), None);
    }
}
