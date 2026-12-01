use anyhow::{Context as _, Result, ensure};
use mooseoft_app::Destination;
use std::{
    io::{self, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

/// A pipeline window owns one stdout stream. Verification can be retried until publication starts.
#[derive(Default)]
pub struct StdoutExport {
    started: AtomicBool,
    complete: AtomicBool,
}

impl StdoutExport {
    pub fn complete(&self) -> bool {
        self.complete.load(Ordering::Acquire)
    }

    pub fn write_to(
        &self,
        output: &mut dyn Write,
        publish: impl FnOnce(Destination<'_>) -> Result<()>,
    ) -> Result<()> {
        ensure!(
            !self.started.load(Ordering::Acquire) && !self.complete(),
            "Standard output has already been used. Start a new pipeline to try again."
        );
        let mut writer = PipeWriter {
            output,
            started: &self.started,
        };
        publish(Destination::Stream(&mut writer))?;
        writer.flush()?;
        self.complete.store(true, Ordering::Release);
        Ok(())
    }
}

struct PipeWriter<'a> {
    output: &'a mut dyn Write,
    started: &'a AtomicBool,
}

impl Write for PipeWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if !buf.is_empty() {
            self.started.store(true, Ordering::Release);
        }
        self.output.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.output.flush()
    }
}

pub fn publish(
    path: Option<&Path>,
    pipe: Option<&StdoutExport>,
    write: impl FnOnce(Destination<'_>) -> Result<()>,
) -> Result<()> {
    match path {
        Some(path) => write(Destination::File(path)),
        None => pipe
            .context("Choose an output file.")?
            .write_to(&mut io::stdout().lock(), write),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completion_requires_a_successful_flush_including_for_empty_files() -> Result<()> {
        let pipe = StdoutExport::default();
        let mut bytes = Vec::new();
        assert!(!pipe.complete());
        assert!(
            pipe.write_to(&mut bytes, |_| anyhow::bail!("verification failed"))
                .is_err()
        );
        assert!(!pipe.complete());
        pipe.write_to(&mut bytes, |_| Ok(()))?;
        assert!(pipe.complete() && bytes.is_empty());

        struct BrokenFlush(Vec<u8>);
        impl Write for BrokenFlush {
            fn write(&mut self, data: &[u8]) -> io::Result<usize> {
                self.0.write(data)
            }
            fn flush(&mut self) -> io::Result<()> {
                Err(io::Error::other("flush failed"))
            }
        }
        let pipe = StdoutExport::default();
        let mut broken = BrokenFlush(Vec::new());
        assert!(
            pipe.write_to(&mut broken, |dest| {
                let Destination::Stream(out) = dest else {
                    unreachable!()
                };
                Ok(out.write_all(b"part")?)
            })
            .is_err()
        );
        assert_eq!(broken.0, b"part");
        assert!(!pipe.complete());
        assert!(pipe.write_to(&mut bytes, |_| Ok(())).is_err());
        assert!(!pipe.complete());
        Ok(())
    }
}
