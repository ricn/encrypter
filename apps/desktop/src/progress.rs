use std::io::{self, Read};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

/// Counts input bytes only. Final verification and publication can continue after input reaches EOF.
#[derive(Default)]
pub struct FileProgress {
    bytes: AtomicU64,
    canceled: AtomicBool,
    pub total: Option<u64>,
    pub can_cancel: bool,
}
impl FileProgress {
    pub fn new(total: Option<u64>, can_cancel: bool) -> Self {
        Self {
            total,
            can_cancel,
            ..Default::default()
        }
    }
    pub fn count(&self) -> u64 {
        self.bytes.load(Ordering::Relaxed)
    }
    pub fn cancel(&self) {
        self.canceled.store(true, Ordering::Relaxed);
    }
    pub fn canceled(&self) -> bool {
        self.canceled.load(Ordering::Relaxed)
    }
    pub fn reader(
        self: Arc<Self>,
        source: Box<dyn Read>,
        piped_consumed: Option<Arc<AtomicBool>>,
    ) -> impl Read {
        TrackedInput {
            source,
            progress: self,
            piped_consumed,
        }
    }
}
struct TrackedInput {
    source: Box<dyn Read>,
    progress: Arc<FileProgress>,
    piped_consumed: Option<Arc<AtomicBool>>,
}
impl Read for TrackedInput {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.progress.canceled() {
            return Err(io::Error::other("File check canceled."));
        }
        let n = self.source.read(buf)?;
        if n > 0
            && let Some(consumed) = self.piped_consumed.take()
        {
            consumed.store(true, Ordering::Relaxed);
        }
        self.progress.bytes.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

#[test]
fn only_a_nonempty_read_consumes_the_pipe() -> io::Result<()> {
    let consumed = Arc::new(AtomicBool::new(false));
    let first = Arc::new(FileProgress::default());
    let mut empty = first
        .clone()
        .reader(Box::new(io::empty()), Some(consumed.clone()));
    assert_eq!(empty.read(&mut [0])?, 0);
    assert!(!consumed.load(Ordering::Relaxed));
    first.cancel();
    assert!(empty.read(&mut [0]).is_err());
    assert!(!consumed.load(Ordering::Relaxed));

    let progress = Arc::new(FileProgress::default());
    let mut reader = progress
        .clone()
        .reader(Box::new(&b"ab"[..]), Some(consumed.clone()));
    assert_eq!(reader.read(&mut [])?, 0);
    assert!(!consumed.load(Ordering::Relaxed));
    assert_eq!(reader.read(&mut [0])?, 1);
    assert!(consumed.load(Ordering::Relaxed));
    progress.cancel();
    assert!(reader.read(&mut [0]).is_err());
    assert!(consumed.load(Ordering::Relaxed));
    Ok(())
}
