//! 文件和分段共享全局预算，单个站点的拥塞只影响该站点。等待冷却不占请求名额。
use reqwest::{Response, Url, header::RETRY_AFTER};
use std::{
    collections::{HashMap, VecDeque},
    io,
    sync::{Condvar, LazyLock, Mutex},
    time::{Duration, Instant},
};
use time::{OffsetDateTime, format_description::well_known::Rfc2822};

const MAX_ACTIVE: usize = 11;
const IDLE: Duration = Duration::from_secs(300);
const QUEUE_CHECK_INTERVAL: Duration = Duration::from_millis(80);

struct Window {
    active: usize,
    limit: usize,
    successes: usize,
    failures: usize,
    backoff: u32,
    until: Instant,
    touched: Instant,
}
impl Window {
    fn new(now: Instant) -> Self {
        Self {
            active: 0,
            limit: 4,
            successes: 0,
            failures: 0,
            backoff: 0,
            until: now,
            touched: now,
        }
    }
    fn observe(&mut self, now: Instant, failed: bool, success: bool, slow: bool) {
        self.touched = now;
        if failed || slow {
            self.limit = (self.limit / 2).max(1);
            self.successes = 0;
            if failed {
                self.failures += 1;
                if self.failures >= 3 {
                    // 同一冷却窗口内并发失败只计一次，避免短时故障放大。
                    if now >= self.until {
                        self.until = now + Duration::from_secs(5 << self.backoff);
                        self.backoff = (self.backoff + 1).min(3);
                    }
                    self.failures = 0;
                }
            }
        } else if success {
            if now >= self.until {
                self.backoff = 0;
            }
            self.failures = 0;
            self.successes += 1;
            if self.successes >= self.limit {
                self.limit = (self.limit + 1).min(MAX_ACTIVE);
                self.successes = 0;
            }
        }
    }
}

#[derive(Default)]
struct Budget {
    active: usize,
    hosts: HashMap<String, Window>,
    waiting: VecDeque<Waiter>,
    next_ticket: u64,
}

struct Waiter {
    ticket: u64,
    origin: String,
}

impl Budget {
    fn prune_idle(&mut self, now: Instant) {
        // 排队期间可能还没有活动连接，必须保留对应的并发窗口。
        self.hosts.retain(|origin, w| {
            w.active > 0
                || w.until > now
                || now.duration_since(w.touched) < IDLE
                || self.waiting.iter().any(|waiter| &waiter.origin == origin)
        });
    }

    fn next_eligible(&self, now: Instant) -> Option<u64> {
        if self.active >= MAX_ACTIVE {
            return None;
        }
        self.waiting
            .iter()
            .find(|waiter| {
                self.hosts
                    .get(&waiter.origin)
                    .is_some_and(|window| window.active < window.limit && window.until <= now)
            })
            .map(|waiter| waiter.ticket)
    }

    fn remove_waiter(&mut self, ticket: u64) {
        self.waiting.retain(|waiter| waiter.ticket != ticket);
    }
}

static BUDGET: LazyLock<Mutex<Budget>> = LazyLock::new(Default::default);
static WAKE: Condvar = Condvar::new();

fn origin(url: &str) -> io::Result<String> {
    Url::parse(url)
        .map(|u| u.origin().ascii_serialization())
        .map_err(io::Error::other)
}

fn retry_after(value: &str, now: OffsetDateTime) -> Option<Duration> {
    if let Ok(seconds) = value.trim().parse::<u64>() {
        return Some(Duration::from_secs(seconds));
    }
    let date = OffsetDateTime::parse(value.trim(), &Rfc2822).ok()?;
    Some((date - now).try_into().unwrap_or_default())
}

// 在 error_for_status 丢弃响应头之前处理服务端的等待要求。
pub(super) fn check(url: &str, response: Response) -> io::Result<Response> {
    if matches!(response.status().as_u16(), 429 | 503) {
        let delay = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| retry_after(s, OffsetDateTime::now_utc()))
            .or_else(|| (response.status().as_u16() == 429).then_some(Duration::from_secs(2)));
        if let Some(delay) = delay {
            let key = origin(url)?;
            if let Some(w) = BUDGET.lock().unwrap().hosts.get_mut(&key) {
                w.until = w
                    .until
                    .max(Instant::now() + delay.min(Duration::from_secs(3600)));
            }
            WAKE.notify_all();
        }
    }
    response.error_for_status().map_err(io::Error::other)
}

pub(super) fn remaining(url: &str) -> Option<Duration> {
    let key = origin(url).ok()?;
    BUDGET
        .lock()
        .unwrap()
        .hosts
        .get(&key)?
        .until
        .checked_duration_since(Instant::now())
}

struct Slot(String);
impl Drop for Slot {
    fn drop(&mut self) {
        let mut budget = BUDGET.lock().unwrap();
        budget.active -= 1;
        budget.hosts.get_mut(&self.0).unwrap().active -= 1;
        WAKE.notify_all();
    }
}

struct QueueTicket(u64);
impl Drop for QueueTicket {
    fn drop(&mut self) {
        let mut budget = BUDGET.lock().unwrap();
        budget.remove_waiter(self.0);
        WAKE.notify_all();
    }
}

pub(super) fn wake_waiters() {
    WAKE.notify_all();
}

pub(super) fn request<T>(url: &str, operation: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    let key = origin(url)?;
    let mut budget = BUDGET.lock().unwrap();
    if budget.hosts.len() > 32 {
        budget.prune_idle(Instant::now());
    }
    let now = Instant::now();
    let window = budget
        .hosts
        .entry(key.clone())
        .or_insert_with(|| Window::new(now));
    if window.until > now {
        return Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "下载源暂时限流，请稍后重试。",
        ));
    }

    let ticket = budget.next_ticket;
    budget.next_ticket = budget
        .next_ticket
        .checked_add(1)
        .ok_or_else(|| io::Error::other("下载请求队列编号已耗尽。"))?;
    budget.waiting.push_back(Waiter {
        ticket,
        origin: key.clone(),
    });
    drop(budget);
    let queue_ticket = QueueTicket(ticket);

    loop {
        super::task::check()?;
        let mut budget = BUDGET.lock().unwrap();
        let now = Instant::now();
        let window = budget.hosts.get(&key).expect("queued origin has a window");
        if window.until > now {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "下载源暂时限流，请稍后重试。",
            ));
        }
        if budget.next_eligible(now) == Some(ticket) {
            budget.hosts.get_mut(&key).unwrap().active += 1;
            budget.active += 1;
            break;
        }
        let (budget, _) = WAKE.wait_timeout(budget, QUEUE_CHECK_INTERVAL).unwrap();
        drop(budget);
    }
    drop(queue_ticket);

    let slot = Slot(key);
    let start = Instant::now();
    let result = operation();
    let failed = result.as_ref().is_err_and(super::download_can_retry);
    let slow = result.is_ok() && start.elapsed() > Duration::from_secs(15);
    BUDGET
        .lock()
        .unwrap()
        .hosts
        .get_mut(&slot.0)
        .unwrap()
        .observe(Instant::now(), failed, result.is_ok(), slow);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_cleanup_preserves_queued_origins_until_the_last_waiter_leaves() {
        let now = Instant::now();
        let mut budget = Budget::default();
        for i in 0..33 {
            budget.hosts.insert(format!("host-{i}"), Window::new(now));
        }
        budget.waiting.push_back(Waiter {
            ticket: 1,
            origin: "host-0".into(),
        });
        let later = now + IDLE;
        budget.prune_idle(later);
        assert_eq!(budget.hosts.len(), 1);
        assert_eq!(budget.next_eligible(later), Some(1));
        budget.remove_waiter(1);
        budget.prune_idle(later);
        assert!(budget.hosts.is_empty());
    }

    #[test]
    fn queue_is_fifo_among_eligible_origins_and_skips_saturated_hosts() {
        let now = Instant::now();
        let mut budget = Budget::default();
        let mut saturated = Window::new(now);
        saturated.active = saturated.limit;
        budget.hosts.insert("https://a.example".into(), saturated);
        budget
            .hosts
            .insert("https://b.example".into(), Window::new(now));
        budget.waiting.extend([
            Waiter {
                ticket: 1,
                origin: "https://a.example".into(),
            },
            Waiter {
                ticket: 2,
                origin: "https://b.example".into(),
            },
            Waiter {
                ticket: 3,
                origin: "https://b.example".into(),
            },
        ]);

        assert_eq!(budget.next_eligible(now), Some(2));
        budget.remove_waiter(2);
        assert_eq!(budget.next_eligible(now), Some(3));
        budget.hosts.get_mut("https://a.example").unwrap().active -= 1;
        assert_eq!(budget.next_eligible(now), Some(1));
    }

    #[test]
    fn backs_off_and_recovers_within_budget() {
        let now = Instant::now();
        let mut w = Window::new(now);
        for _ in 0..4 {
            w.observe(now, false, true, false);
        }
        assert_eq!(w.limit, 5);
        w.observe(now, true, false, false);
        assert_eq!(w.limit, 2);
        for _ in 0..2 {
            w.observe(now, true, false, false);
        }
        assert_eq!(w.limit, 1);
        assert!(w.until > now);
        for _ in 0..100 {
            w.observe(now + Duration::from_secs(6), false, true, false);
        }
        assert_eq!(w.limit, MAX_ACTIVE);
    }
    #[test]
    fn parses_both_retry_formats() {
        let now = OffsetDateTime::UNIX_EPOCH;
        assert_eq!(retry_after("15", now), Some(Duration::from_secs(15)));
        assert_eq!(
            retry_after("Thu, 01 Jan 1970 00:00:30 GMT", now),
            Some(Duration::from_secs(30))
        );
        assert_eq!(retry_after("invalid", now), None);
    }

    #[test]
    fn rate_limit_skips_primary_without_blocking_another_origin() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
            thread,
        };
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = server.local_addr().unwrap();
        let job = thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let mut buf = [0; 1024];
            assert!(stream.read(&mut buf).unwrap() > 0);
            stream.write_all(b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 60\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        });
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        let primary = "https://piston-data.mojang.com/v1/objects/test/client.jar";
        let mut requests = 0;
        for _ in 0..2 {
            let value = super::super::mirrors::with_fallback(primary, |url| {
                super::super::retry(url, || {
                    if url == primary {
                        requests += 1;
                        let response = super::super::task::block_on(super::super::task::send(
                            client.get(format!("http://{address}/")),
                        ))
                        .unwrap();
                        check(url, response)?;
                    }
                    Ok(url.to_owned())
                })
            })
            .unwrap();
            assert_eq!(
                value,
                "https://bmclapi2.bangbang93.com/v1/objects/test/client.jar"
            );
        }
        assert_eq!(requests, 1);
        assert!(remaining(primary).unwrap() > Duration::from_secs(30));
        BUDGET
            .lock()
            .unwrap()
            .hosts
            .remove(&origin(primary).unwrap());
        job.join().unwrap();
    }
}

#[test]
fn consecutive_outages_back_off_until_recovered() {
    let mut now = Instant::now();
    let mut window = Window::new(now);
    for (round, delay) in [5, 10, 20, 40, 40, 5].into_iter().enumerate() {
        for _ in 0..3 {
            window.observe(now, true, false, false);
        }
        assert_eq!(window.until - now, Duration::from_secs(delay));
        now = window.until;
        if round == 4 {
            window.observe(now, false, true, false);
        }
    }
}
