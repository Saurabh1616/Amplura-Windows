//! Any other earbuds: their battery, from Google Fast Pair's message stream if they have it.
//! https://developers.google.com/nearby/fast-pair/specifications/extensions/messagestream

use super::*;

#[derive(Default)]
pub struct Basic {
    state: State,
    buffer: Vec<u8>,
}

impl Driver for Basic {
    fn state(&self) -> &State {
        &self.state
    }
    fn state_mut(&mut self) -> &mut State {
        &mut self.state
    }
    fn opened(&mut self, _: &mut Io) {
        self.buffer.clear();
    }
    fn received(&mut self, bytes: &[u8], _: &mut Io) {
        self.buffer.extend(bytes);
        while self.buffer.len() >= 4 {
            let n = (self.buffer[2] as usize) << 8 | self.buffer[3] as usize;
            if n > 1024 {
                self.buffer.clear(); // out of step, and there's no start marker to find again
                return;
            }
            if self.buffer.len() < 4 + n {
                return;
            }
            let m: Vec<u8> = self.buffer.drain(..4 + n).collect();
            if m[..2] == [3, 3] {
                let s = &mut self.state;
                match m[4..] {
                    [one] => (s.left, s.right, s.single) = (None, None, Battery::flagged(one)),
                    [l, r, c] => (s.left, s.right, s.case, s.single) = (Battery::flagged(l), Battery::flagged(r), Battery::flagged(c), None),
                    _ => {}
                }
            }
        }
    }
    fn refresh(&mut self, _: &mut Io) {}
    fn change(&mut self, _: Change, _: &mut Io) {}
    fn due(&self) -> Option<u64> {
        None
    }
    fn tick(&mut self, _: &mut Io) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_fast_pair_battery_in_pieces() {
        let mut b = Basic::default();
        let mut io = Io::default();
        for x in [1, 1, 0, 1, 9, 3, 3, 0, 3, 0x80 | 60, 70, 0x7F] {
            b.received(&[x], &mut io);
        }
        assert_eq!((b.state.left, b.state.right, b.state.case), (Battery::new(60, true), Battery::new(70, false), None));
    }
}
