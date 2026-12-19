//! 所有文件和分段共用请求窗口。成功一轮后加一，遇到拥塞减半。
use std::{
    io,
    sync::{Condvar, Mutex},
    time::{Duration, Instant},
};

struct Window {
    active: usize,
    limit: usize,
    successes: usize,
}
impl Window {
    fn observe(&mut self, congested: bool, success: bool) {
        if congested {
            self.limit = (self.limit / 2).max(1);
            self.successes = 0;
        } else if success {
            self.successes += 1;
            if self.successes >= self.limit {
                self.limit = (self.limit + 1).min(11);
                self.successes = 0;
            }
        }
    }
}

static WINDOW: Mutex<Window> = Mutex::new(Window {
    active: 0,
    limit: 4,
    successes: 0,
});
static WAKE: Condvar = Condvar::new();

struct Slot;
impl Drop for Slot {
    fn drop(&mut self) {
        WINDOW.lock().unwrap().active -= 1;
        WAKE.notify_all();
    }
}

pub(super) fn request<T>(operation: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    let mut window = WAKE
        .wait_while(WINDOW.lock().unwrap(), |w| w.active >= w.limit)
        .unwrap();
    window.active += 1;
    drop(window);
    let _slot = Slot;
    let start = Instant::now();
    let result = operation();
    let congested = result.as_ref().is_err_and(super::download_can_retry)
        || (result.is_ok() && start.elapsed() > Duration::from_secs(15));
    WINDOW.lock().unwrap().observe(congested, result.is_ok());
    result
}

#[test]
fn backs_off_and_recovers_within_budget() {
    let mut w = Window {
        active: 0,
        limit: 4,
        successes: 0,
    };
    for _ in 0..4 {
        w.observe(false, true);
    }
    assert_eq!(w.limit, 5);
    w.observe(true, false);
    assert_eq!(w.limit, 2);
    for _ in 0..10 {
        w.observe(true, false);
    }
    assert_eq!(w.limit, 1);
    for _ in 0..100 {
        w.observe(false, true);
    }
    assert_eq!(w.limit, 11);
}
