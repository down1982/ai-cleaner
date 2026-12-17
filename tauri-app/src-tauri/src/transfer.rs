//! A transfer can be stopped while reading or staging, never half-way through deleting files.
use serde::Serialize;
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

const CANCELLED: u64 = u64::MAX;

#[derive(Default)]
pub struct Control(AtomicU64);

#[derive(Serialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub id: u64,
    pub phase: &'static str,
    pub done: u64,
    pub total: u64,
    pub cancellable: bool,
}

pub struct Transfer<'a> {
    token: &'a Control,
    update: Box<dyn Fn(Progress) + 'a>,
    current: Progress,
    last: Instant,
}

impl Control {
    // The caller holds the backend session mutex for the entire transfer.
    pub fn begin<'a>(&'a self, id: u64, send: impl Fn(Progress) + 'a) -> Transfer<'a> {
        self.0.store(id, Ordering::SeqCst);
        Transfer {
            token: self,
            update: Box::new(send),
            current: Progress {
                id,
                phase: "",
                done: 0,
                total: 0,
                cancellable: true,
            },
            last: Instant::now(),
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst) == CANCELLED
    }

    pub fn cancel(&self, id: u64) -> bool {
        id != 0
            && id != CANCELLED
            && self
                .0
                .compare_exchange(id, CANCELLED, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
    }
}

impl<'a> Transfer<'a> {
    pub fn control(&self) -> &'a Control {
        self.token
    }

    fn check(&self) -> io::Result<()> {
        if self.token.0.load(Ordering::SeqCst) == CANCELLED {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "操作已取消，原文件未修改。",
            ));
        }
        Ok(())
    }

    pub fn phase(&mut self, name: &'static str, total: u64) -> io::Result<()> {
        self.check()?;
        self.current.phase = name;
        self.current.done = 0;
        self.current.total = total;
        self.last = Instant::now();
        (self.update)(self.current);
        self.check()
    }

    pub fn advance(&mut self, bytes: u64) -> io::Result<()> {
        self.check()?;
        let p = &mut self.current;
        p.done = p.done.saturating_add(bytes).min(p.total);
        if self.last.elapsed() >= Duration::from_millis(100) || (bytes > 0 && p.done == p.total) {
            self.last = Instant::now();
            (self.update)(*p);
        }
        self.check()
    }

    // Commit and cancel compete for one token, so a successful cancellation always wins.
    pub fn commit(&mut self) -> io::Result<()> {
        self.token
            .0
            .compare_exchange(self.current.id, 0, Ordering::SeqCst, Ordering::SeqCst)
            .map_err(|_| {
                io::Error::new(io::ErrorKind::Interrupted, "操作已取消，原文件未修改。")
            })?;
        self.current.cancellable = false;
        (self.update)(self.current);
        Ok(())
    }
}

impl Drop for Transfer<'_> {
    fn drop(&mut self) {
        self.token.0.store(0, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancellation_cannot_affect_another_transfer_or_follow_commit() {
        let control = Control::default();
        {
            let mut transfer = control.begin(9, |_| {});
            assert!(!control.cancel(10));
            assert!(control.cancel(9));
            assert!(transfer.commit().is_err());
        }
        let mut second = control.begin(10, |_| {});
        assert!(!control.cancel(9));
        second.commit().unwrap();
        assert!(!control.cancel(10));
        assert!(!control.cancel(0));
    }
}
