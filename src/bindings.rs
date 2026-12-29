//! Turns input events into "which buttons should be clicking".

const EV_KEY: u16 = input_linux::sys::EV_KEY as u16;
const RELEASE: i32 = 0;
/// Value 2 is keyboard autorepeat, which is not a new press.
const PRESS: i32 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AutoclickerState {
    pub left: bool,
    pub middle: bool,
    pub right: bool,
    pub lock: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Bindings {
    pub left: Option<u16>,
    pub middle: Option<u16>,
    pub right: Option<u16>,
    pub lock_unlock: Option<u16>,
    pub hold: bool,
}

pub struct Tracker {
    bindings: Bindings,
    state: AutoclickerState,
    /// Keys whose press was consumed, so their repeats and release are too.
    consumed: Vec<u16>,
}

impl Tracker {
    pub fn new(bindings: Bindings) -> Self {
        Self {
            bindings,
            state: AutoclickerState {
                lock: bindings.lock_unlock.is_some(),
                ..Default::default()
            },
            consumed: Vec::new(),
        }
    }

    pub fn state(&self) -> AutoclickerState {
        self.state
    }

    /// Applies one input event. Returns `true` if the event belongs to an
    /// autoclicker binding and must not be forwarded in grab mode.
    pub fn handle(&mut self, kind: u16, code: u16, value: i32) -> bool {
        if kind != EV_KEY {
            return false;
        }

        let mut bound = false;
        if !self.state.lock {
            let Bindings {
                left,
                middle,
                right,
                hold,
                ..
            } = self.bindings;

            for (bind, active) in [
                (left, &mut self.state.left),
                (middle, &mut self.state.middle),
                (right, &mut self.state.right),
            ] {
                if bind != Some(code) {
                    continue;
                }
                bound = true;
                if hold {
                    *active = value != RELEASE;
                } else if value == PRESS {
                    *active = !*active;
                }
            }
        }

        if self.bindings.lock_unlock == Some(code) && value == PRESS {
            self.state.lock = !self.state.lock;
        }

        match value {
            PRESS => {
                self.consumed.retain(|&c| c != code);
                if bound {
                    self.consumed.push(code);
                }
                bound
            }
            RELEASE => {
                let was_consumed = self.consumed.contains(&code);
                self.consumed.retain(|&c| c != code);
                was_consumed
            }
            _ => self.consumed.contains(&code),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIDE: u16 = 275;
    const LOCK: u16 = 274;

    fn tracker(hold: bool, lock_unlock: Option<u16>) -> Tracker {
        Tracker::new(Bindings {
            left: Some(SIDE),
            lock_unlock,
            hold,
            ..Default::default()
        })
    }

    #[test]
    fn toggle_ignores_autorepeat() {
        let mut t = tracker(false, None);
        assert!(t.handle(EV_KEY, SIDE, 1));
        assert!(t.handle(EV_KEY, SIDE, 2));
        assert!(t.handle(EV_KEY, SIDE, 2));
        assert!(t.handle(EV_KEY, SIDE, 0));
        assert!(t.state().left);
        assert!(t.handle(EV_KEY, SIDE, 1));
        assert!(!t.state().left);
    }

    #[test]
    fn hold_follows_press_and_release() {
        let mut t = tracker(true, None);
        assert!(t.handle(EV_KEY, SIDE, 1));
        assert!(t.state().left);
        assert!(t.handle(EV_KEY, SIDE, 2));
        assert!(t.state().left);
        assert!(t.handle(EV_KEY, SIDE, 0));
        assert!(!t.state().left);
    }

    #[test]
    fn lock_blocks_bindings_and_changes_on_press_only() {
        let mut t = tracker(false, Some(LOCK));
        assert!(t.state().lock);
        assert!(!t.handle(EV_KEY, SIDE, 1));
        assert!(!t.handle(EV_KEY, SIDE, 0));
        assert!(!t.state().left);
        assert!(!t.handle(EV_KEY, LOCK, 1));
        assert!(!t.handle(EV_KEY, LOCK, 2));
        assert!(!t.state().lock);
    }

    #[test]
    fn release_follows_its_press_across_lock_changes() {
        let mut t = tracker(true, Some(LOCK));
        // Pressed while locked (forwarded), released after unlocking.
        assert!(!t.handle(EV_KEY, SIDE, 1));
        t.handle(EV_KEY, LOCK, 1);
        assert!(!t.handle(EV_KEY, SIDE, 0), "release must be forwarded");
        // Pressed while unlocked (consumed), released after locking.
        assert!(t.handle(EV_KEY, SIDE, 1));
        t.handle(EV_KEY, LOCK, 0);
        t.handle(EV_KEY, LOCK, 1);
        assert!(t.handle(EV_KEY, SIDE, 0), "release must stay consumed");
    }

    #[test]
    fn only_key_events_match_bindings() {
        let mut t = Tracker::new(Bindings {
            left: Some(4),
            ..Default::default()
        });
        // EV_MSC / MSC_SCAN is code 4, the same number as KEY_3.
        assert!(!t.handle(4, 4, 1));
        assert!(!t.state().left);
    }
}
