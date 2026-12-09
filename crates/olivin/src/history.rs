//! Where the user has been: what back and forward walk through.

/// How many places are remembered; the oldest is forgotten first.
const LIMIT: usize = 100;

pub(crate) struct History<T> {
    places: Vec<T>,
    /// The place in view, an index into `places`.
    at: Option<usize>,
}

impl<T: PartialEq> Default for History<T> {
    fn default() -> Self {
        Self { places: Vec::new(), at: None }
    }
}

impl<T: PartialEq> History<T> {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// A place the user went to: whatever was ahead of it is gone.
    pub(crate) fn push(&mut self, place: T) {
        if self.at.and_then(|at| self.places.get(at)).is_some_and(|current| *current == place) {
            return;
        }
        let keep = self.at.map_or(0, |at| at.saturating_add(1));
        self.places.truncate(keep);
        self.places.push(place);
        if self.places.len() > LIMIT {
            self.places.remove(0);
        }
        self.at = self.places.len().checked_sub(1);
    }

    pub(crate) fn back(&mut self) -> Option<&T> {
        self.step(false)
    }

    pub(crate) fn forward(&mut self) -> Option<&T> {
        self.step(true)
    }

    /// The place one step back or forward, if there is one.
    fn step(&mut self, forward: bool) -> Option<&T> {
        let at = self.at?;
        let next = if forward { at.checked_add(1)? } else { at.checked_sub(1)? };
        self.places.get(next)?;
        self.at = Some(next);
        self.places.get(next)
    }

    /// Places at or before the current position, newest first.
    pub(crate) fn recent(&self) -> impl Iterator<Item = &T> {
        self.places.iter().take(self.at.map_or(0, |at| at.saturating_add(1))).rev()
    }

    pub(crate) fn can_back(&self) -> bool {
        self.at.is_some_and(|at| at > 0)
    }

    pub(crate) fn can_forward(&self) -> bool {
        self.at.is_some_and(|at| at.saturating_add(1) < self.places.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(name: &str) -> String {
        name.to_string()
    }

    #[test]
    fn back_and_forward_walk_the_places() {
        let mut history = History::new();
        history.push(place("a"));
        history.push(place("b"));
        assert_eq!(history.back(), Some(&place("a")));
        assert_eq!(history.back(), None);
        assert_eq!(history.forward(), Some(&place("b")));
        assert_eq!(history.forward(), None);
    }

    #[test]
    fn going_back_then_elsewhere_drops_what_was_ahead() {
        let mut history = History::new();
        history.push(place("a"));
        history.push(place("b"));
        history.push(place("c"));
        assert_eq!(history.back(), Some(&place("b")));
        history.push(place("d"));
        assert_eq!(history.forward(), None);
        assert_eq!(history.back(), Some(&place("b")));
    }

    #[test]
    fn recent_excludes_places_ahead_of_current() {
        let mut history = History::new();
        assert_eq!(history.recent().count(), 0);
        history.push(1);
        history.push(2);
        history.push(3);
        assert_eq!(history.recent().copied().collect::<Vec<_>>(), [3, 2, 1]);
        history.back();
        assert_eq!(history.recent().copied().collect::<Vec<_>>(), [2, 1]);
    }

    #[test]
    fn the_same_place_twice_is_remembered_once() {
        let mut history = History::new();
        history.push(place("a"));
        history.push(place("a"));
        assert!(!history.can_back());
    }

    #[test]
    fn the_oldest_place_falls_out_when_the_list_is_full() {
        let mut history = History::new();
        for number in 0..LIMIT + 5 {
            history.push(number);
        }
        assert_eq!(history.back(), Some(&(LIMIT + 3)));
        for _ in 0..LIMIT {
            history.back();
        }
        assert!(!history.can_back());
    }
}
