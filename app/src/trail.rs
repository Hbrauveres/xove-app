//! Where the person has been in this window, for going back and forward, as in a browser. It's only about what shows:
//! it never takes anyone out of a room, or into one.

/// The places, oldest first, and the one that shows.
pub struct Trail<T> {
    places: Vec<T>,
    at: usize,
}

/// More than anyone goes back through.
const MOST: usize = 50;

impl<T: Clone + PartialEq> Trail<T> {
    pub fn new(start: T) -> Self {
        Self {
            places: vec![start],
            at: 0,
        }
    }

    /// Somewhere new shows. What was ahead is let go. The place that shows already changes nothing.
    pub fn visit(&mut self, place: T) {
        if self.places[self.at] == place {
            return;
        }
        self.places.truncate(self.at + 1);
        self.places.push(place);
        if self.places.len() > MOST {
            self.places.remove(0);
        }
        self.at = self.places.len() - 1;
    }

    pub fn before(&self) -> Option<&T> {
        self.at.checked_sub(1).map(|at| &self.places[at])
    }

    pub fn after(&self) -> Option<&T> {
        self.places.get(self.at + 1)
    }

    pub fn back(&mut self) -> Option<T> {
        let place = self.before().cloned()?;
        self.at -= 1;
        Some(place)
    }

    pub fn forward(&mut self) -> Option<T> {
        let place = self.after().cloned()?;
        self.at += 1;
        Some(place)
    }

    /// Forgets the places that are gone. Two of the same that come together become one, or a press would do nothing.
    pub fn keep(&mut self, is_there: impl Fn(&T) -> bool) {
        let mut kept: Vec<T> = Vec::new();
        let mut at = 0;
        for (index, place) in self.places.iter().enumerate() {
            if is_there(place) && kept.last() != Some(place) {
                kept.push(place.clone());
            }
            if index == self.at {
                at = kept.len().saturating_sub(1);
            }
        }
        if !kept.is_empty() {
            (self.places, self.at) = (kept, at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trail(places: &[&'static str]) -> Trail<&'static str> {
        let mut trail = Trail::new(places[0]);
        places[1..].iter().for_each(|place| trail.visit(place));
        trail
    }

    #[test]
    fn it_goes_back_and_forward_and_stops_at_its_ends() {
        let mut trail = trail(&["home", "one", "one", "two"]);
        assert_eq!(trail.forward(), None);
        assert_eq!(
            [trail.back(), trail.back(), trail.back()],
            [Some("one"), Some("home"), None]
        );
        assert_eq!(
            [trail.forward(), trail.forward(), trail.forward()],
            [Some("one"), Some("two"), None]
        );
    }

    #[test]
    fn going_somewhere_new_lets_go_of_what_was_ahead() {
        let mut trail = trail(&["home", "one", "two"]);
        trail.back();
        // What shows once it went back is where it is, not somewhere new.
        trail.visit("one");
        assert_eq!(trail.after(), Some(&"two"));
        trail.visit("three");
        assert_eq!((trail.before(), trail.after()), (Some(&"one"), None));
    }

    #[test]
    fn a_place_that_is_gone_is_skipped() {
        let mut trail = trail(&["home", "one", "home", "two"]);
        trail.keep(|place| *place != "one");
        assert_eq!((trail.before(), trail.after()), (Some(&"home"), None));
        assert_eq!([trail.back(), trail.back()], [Some("home"), None]);
        trail.forward();
        // The one that shows goes too.
        trail.keep(|place| *place != "two");
        assert_eq!((trail.before(), trail.after()), (None, None));
    }

    #[test]
    fn it_forgets_the_oldest_at_some_point() {
        let mut trail = Trail::new(0);
        (1..200).for_each(|place| trail.visit(place));
        let back = std::iter::from_fn(|| trail.back()).count();
        assert_eq!(back, MOST - 1);
    }
}
