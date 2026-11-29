/// Whole pixels of a picture, from its top left
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Rect {
    pub fn of_size((w, h): (u32, u32)) -> Self {
        Self { x: 0, y: 0, w, h }
    }

    pub fn pixels(self) -> u64 {
        u64::from(self.w) * u64::from(self.h)
    }

    pub fn contains(self, other: Self) -> bool {
        self.intersection(other) == Some(other)
    }

    /// `None` if they share no pixels
    pub fn intersection(self, other: Self) -> Option<Self> {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let (right, bottom) = ((self.x + self.w).min(other.x + other.w), (self.y + self.h).min(other.y + other.h));
        (x < right && y < bottom).then(|| Self { x, y, w: right - x, h: bottom - y })
    }

    /// The smallest that holds both
    pub fn union(self, other: Self) -> Self {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        let (right, bottom) = ((self.x + self.w).max(other.x + other.w), (self.y + self.h).max(other.y + other.h));
        Self { x, y, w: right - x, h: bottom - y }
    }

    /// Where it goes when a picture of `size` is turned a half turn
    pub fn turned(self, (w, h): (u32, u32)) -> Self {
        Self { x: w - self.x - self.w, y: h - self.y - self.h, ..self }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rects_meet_and_turn() {
        let a = Rect { x: 10, y: 20, w: 30, h: 40 };
        let b = Rect { x: 30, y: 50, w: 50, h: 5 };
        assert_eq!(a.intersection(b), Some(Rect { x: 30, y: 50, w: 10, h: 5 }));
        assert_eq!(a.union(b), Rect { x: 10, y: 20, w: 70, h: 40 });
        assert_eq!(a.intersection(Rect { x: 40, ..a }), None);
        assert!(a.contains(Rect { x: 10, y: 59, w: 30, h: 1 }) && !a.contains(b));
        assert_eq!(a.turned((100, 100)), Rect { x: 60, y: 40, ..a });
        assert_eq!(a.turned((100, 100)).turned((100, 100)), a);
    }
}
