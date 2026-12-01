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
    pub fn reader(self: Arc<Self>, source: Box<dyn Read>) -> impl Read {
        TrackedInput {
            source,
            progress: self,
        }
    }
}
struct TrackedInput {
    source: Box<dyn Read>,
    progress: Arc<FileProgress>,
}
impl Read for TrackedInput {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.progress.canceled() {
            return Err(io::Error::other("File check canceled."));
        }
        let n = self.source.read(buf)?;
        self.progress.bytes.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}
