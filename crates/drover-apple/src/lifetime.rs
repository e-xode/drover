use std::time::{Duration, Instant, SystemTime};

const APPROVAL: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy)]
pub(crate) struct Moment {
    awake: Instant,
    wall: SystemTime,
}

impl Moment {
    pub(crate) fn now() -> Self {
        Self {
            awake: Instant::now(),
            wall: SystemTime::now(),
        }
    }

    pub(crate) fn still_open_at(&self, later: Moment) -> bool {
        let awake = later.awake.checked_duration_since(self.awake);
        let wall = later.wall.duration_since(self.wall).ok();
        [awake, wall]
            .into_iter()
            .all(|elapsed| elapsed.is_some_and(|elapsed| elapsed < APPROVAL))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(start: Moment, awake: u64, wall: u64) -> Moment {
        Moment {
            awake: start.awake + Duration::from_secs(awake),
            wall: start.wall + Duration::from_secs(wall),
        }
    }

    #[test]
    fn an_approval_lasts_less_than_thirty_seconds() {
        let start = Moment::now();
        assert!(start.still_open_at(start));
        assert!(start.still_open_at(after(start, 29, 29)));
        assert!(!start.still_open_at(after(start, 30, 30)));
    }

    #[test]
    fn a_device_that_slept_or_a_clock_set_back_closes_it() {
        let start = Moment::now();
        assert!(!start.still_open_at(after(start, 1, 3600)));
        assert!(!start.still_open_at(after(start, 30, 1)));
        let set_back = Moment {
            awake: start.awake,
            wall: start.wall - Duration::from_secs(1),
        };
        assert!(!start.still_open_at(set_back));
    }
}
