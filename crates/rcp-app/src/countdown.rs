use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Countdown {
    pending: Option<(Instant, Vec<u8>)>,
}

impl Countdown {
    pub fn start_at(&mut self, snapshot: Vec<u8>, now: Instant) {
        self.pending = Some((now + Duration::from_secs(15), snapshot));
    }

    pub fn remaining(&self) -> Option<u8> {
        self.remaining_at(Instant::now())
    }

    pub fn remaining_at(&self, now: Instant) -> Option<u8> {
        self.pending.as_ref().map(|(deadline, _)| {
            let duration = deadline.saturating_duration_since(now);
            (duration.as_secs() + u64::from(duration.subsec_nanos() > 0)) as u8
        })
    }

    pub fn tick_at(&mut self, now: Instant) -> Option<Vec<u8>> {
        (self.remaining_at(now) == Some(0))
            .then(|| self.take())
            .flatten()
    }

    pub fn take(&mut self) -> Option<Vec<u8>> {
        self.pending.take().map(|(_, snapshot)| snapshot)
    }

    pub fn keep(&mut self) -> Option<Vec<u8>> {
        self.take()
    }
}
