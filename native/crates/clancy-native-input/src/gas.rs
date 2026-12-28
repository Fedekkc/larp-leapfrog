//! A held gas key as a foot on the pedal: from nothing to full gas in the time the player chose.

/// How far the key has brought the pedal, and when that was.
#[derive(Clone, Copy, Debug, Default)]
pub struct Gas {
    pressed: f32,
    at: Option<u64>,
}

impl Gas {
    /// The pedal's place (0 to 1) at `now` (milliseconds), with the key held or not; `rise`: milliseconds to full gas, 0: at once.
    /// A key let go lets the pedal go at once.
    pub fn step(&mut self, now: u64, held: bool, rise: u16) -> f32 {
        let since = self.at.replace(now).map_or(0, |at| now.saturating_sub(at));
        self.pressed = match (held, rise) {
            (false, _) => 0.0,
            (true, 0) => 1.0,
            (true, rise) => (self.pressed + since as f32 / f32::from(rise)).min(1.0),
        };
        self.pressed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_rises_in_the_time_asked_and_falls_at_once() {
        let mut gas = Gas::default();
        assert_eq!([(0, false), (100, true), (300, true), (900, true), (1000, false), (1100, true)].map(|(at, held)| gas.step(at, held, 400)), [0.0, 0.25, 0.75, 1.0, 0.0, 0.25]);
        assert_eq!(Gas::default().step(5, true, 0), 1.0);
    }
}
