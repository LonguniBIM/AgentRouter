//! The clocks the coordinator reads (SPEC §5.6 W6, W7): wall time, the monotonic tick with the
//! boot it belongs to, the local hour, and waiting. Tests replace all of them together.

use aq_core::model::Epoch;
use aq_core::wake::Instant;
use std::fmt::Debug;
use std::pin::Pin;
use std::time::Duration;

pub type Sleep = Pin<Box<dyn Future<Output = ()> + Send>>;

pub trait Clock: Debug + Send + Sync {
    /// Wall and tick, read together. An empty `boot_id` means the boot is not known: nothing is
    /// sent then, and no gate reopens (fail closed).
    fn instant(&self) -> Instant;
    /// 0–23, or `None` when the local time cannot be told.
    fn local_hour(&self, wall: Epoch) -> Option<u8>;
    /// The gaps between the reads of a confirmation.
    fn sleep(&self, d: Duration) -> Sleep;
}

#[derive(Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn instant(&self) -> Instant {
        Instant {
            wall: aq_store::now_epoch(),
            boot_id: aq_providers::clock::boot_id().unwrap_or_default(),
            tick_ms: aq_providers::clock::tick_ms(),
        }
    }
    fn local_hour(&self, wall: Epoch) -> Option<u8> {
        aq_providers::clock::local_hour(wall)
    }
    fn sleep(&self, d: Duration) -> Sleep {
        // Counted from the first poll: the gap starts when somebody waits.
        Box::pin(async move { tokio::time::sleep(d).await })
    }
}
