//! A fake clock with separate wall and tick time (SPEC §5.6 W7). Production code passes
//! instants in; tests and simulations advance this clock explicitly.

use crate::model::Epoch;
use crate::wake::Instant;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FakeClock {
    wall: Epoch,
    tick_ms: u64,
    boot: u32,
}

impl FakeClock {
    pub fn new(wall: Epoch) -> Self {
        Self {
            wall,
            tick_ms: 1_000_000,
            boot: 1,
        }
    }
    pub fn now(&self) -> Epoch {
        self.wall
    }
    pub fn instant(&self) -> Instant {
        Instant {
            wall: self.wall,
            boot_id: format!("boot-{}", self.boot),
            tick_ms: self.tick_ms,
        }
    }
    /// Real time passes: both clocks move.
    pub fn advance(&mut self, secs: i64) {
        self.wall += secs;
        self.tick_ms += (secs.max(0) as u64) * 1000;
    }
    /// The wall clock is set (jump); the tick does not move.
    pub fn jump_wall(&mut self, secs: i64) {
        self.wall += secs;
    }
    /// Reboot: new boot id, tick restarts.
    pub fn reboot(&mut self) {
        self.boot += 1;
        self.tick_ms = 1_000;
    }
}
