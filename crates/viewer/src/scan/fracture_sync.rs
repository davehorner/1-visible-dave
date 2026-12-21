//! Compact replay inputs only. No meshes, rigid bodies or transforms on the wire.
use super::fracture::MAX_PIECES;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

const PAGE: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Recipe {
    pub seed: u64,
    pub pieces: usize,
}

#[derive(Clone, Debug)]
pub(super) struct Plan {
    pub epoch: u64,
    pub active: Recipe,
    pub floor: Arc<Vec<Recipe>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Page {
    epoch: u64,
    active: Recipe,
    completed: usize,
    start: usize,
    recipes: Vec<Recipe>,
}

impl Plan {
    pub fn page(&self, cursor: usize) -> Page {
        let completed = self.floor.len();
        // The newest page comes first after a generation change. Cycle older
        // pages for late arrivals without increasing the size of a clock update.
        let pages = completed.div_ceil(PAGE).max(1);
        let start = (pages - 1 - cursor % pages) * PAGE;
        Page {
            epoch: self.epoch,
            active: self.active,
            completed,
            start,
            recipes: self.floor[start..(start + PAGE).min(completed)].to_vec(),
        }
    }
}

impl Page {
    pub fn valid_for(&self, chamber: usize) -> bool {
        if self.completed > 65535 || self.start > self.completed {
            return false;
        }
        let valid = |r: Recipe, n: usize| match chamber {
            super::classic::CHARM => self.completed == 0 && r.pieces == 0,
            super::classic::SUPERNOVA => r.pieces == 10 + 2 * n,
            // Original shares its current fracture count with Dave, whose
            // independent loop count may be higher.
            super::classic::ORIGINAL => (1..=MAX_PIECES + 2 * n.max(512)).contains(&r.pieces),
            super::classic::DAVE | super::classic::ATLAS => {
                (1..=MAX_PIECES + 2 * n).contains(&r.pieces)
            }
            _ => false,
        };
        valid(self.active, self.completed)
            && self
                .recipes
                .iter()
                .enumerate()
                .all(|(i, r)| valid(*r, self.start + i))
    }
}

#[derive(Default)]
pub(super) struct Receiver {
    epoch: Option<u64>,
    floor: Arc<Vec<Recipe>>,
    pending: BTreeMap<usize, Recipe>,
}
impl Receiver {
    pub fn receive(&mut self, page: Page) -> Option<Plan> {
        if page.completed > 65535
            || page.start > page.completed
            || page.start % PAGE != 0
            || page.recipes.len() != (page.completed - page.start).min(PAGE)
        {
            return None;
        }
        if self.epoch != Some(page.epoch) {
            *self = Self {
                epoch: Some(page.epoch),
                ..Default::default()
            };
        }
        if page.completed < self.floor.len() {
            return None;
        }
        for (i, recipe) in page.recipes.into_iter().enumerate() {
            let index = page.start + i;
            if let Some(previous) = self.floor.get(index) {
                if *previous != recipe {
                    return None;
                }
            } else {
                self.pending.insert(index, recipe);
            }
        }
        while let Some(recipe) = self.pending.remove(&self.floor.len()) {
            Arc::make_mut(&mut self.floor).push(recipe);
        }
        (self.floor.len() == page.completed).then(|| Plan {
            epoch: page.epoch,
            active: page.active,
            floor: self.floor.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wire_size_is_bounded_independently_of_the_number_of_bodies() {
        for n in [0, 1, 8, 512, 4096] {
            let make = |i: usize| Recipe {
                seed: u64::MAX - i as u64,
                pieces: 10 + 2 * i,
            };
            let plan = Plan {
                epoch: u64::MAX,
                active: make(n),
                floor: Arc::new((0..n).map(make).collect()),
            };
            let mut page = plan.page(0);
            assert!(page.valid_for(super::super::classic::SUPERNOVA));
            let bytes = postcard::to_allocvec(&page).unwrap();
            assert!(
                bytes.len() <= 128,
                "{n} completed falls encoded in {} bytes",
                bytes.len()
            );
            page.active.pieces += 1;
            assert!(!page.valid_for(super::super::classic::SUPERNOVA));
        }
    }

    #[test]
    fn late_join_reassembles_dropped_reordered_and_repeated_pages() {
        let make = |n| Recipe {
            seed: u64::MAX - n,
            pieces: 4 + 2 * n as usize,
        };
        let plan = Plan {
            epoch: 42,
            active: make(23),
            floor: Arc::new((0..23).map(make).collect()),
        };
        let mut receiver = Receiver::default();
        for i in [0, 2, 0, 2] {
            assert!(receiver.receive(plan.page(i)).is_none());
        }
        let bytes = postcard::to_allocvec(&plan.page(1)).unwrap();
        assert!(bytes.len() <= 128);
        let restored = receiver
            .receive(postcard::from_bytes(&bytes).unwrap())
            .unwrap();
        assert_eq!(restored.active, plan.active);
        assert_eq!(restored.floor, plan.floor);
        let again = receiver.receive(plan.page(0)).unwrap();
        assert!(Arc::ptr_eq(&again.floor, &restored.floor));
        let reset = Plan {
            epoch: 43,
            active: make(0),
            floor: Default::default(),
        };
        assert!(receiver.receive(reset.page(0)).unwrap().floor.is_empty());
    }
}
