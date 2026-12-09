use std::fs::{File, OpenOptions};
use std::{io, path::PathBuf};

/// A separate controlling terminal for choosing a non-secret destination while stdin carries data.
pub struct PathPrompt {
    input: File,
    output: File,
}

impl PathPrompt {
    pub fn open() -> io::Result<Self> {
        Ok(Self {
            input: File::open(crate::DEFAULT_INPUT_PATH)?,
            output: OpenOptions::new()
                .write(true)
                .open(crate::DEFAULT_OUTPUT_PATH)?,
        })
    }

    #[cfg(unix)]
    pub fn read_path(&mut self, prompt: &str) -> io::Result<PathBuf> {
        use std::{
            ffi::OsString,
            io::{BufRead, BufReader, Write},
            os::unix::ffi::OsStringExt,
        };
        self.output.write_all(prompt.as_bytes())?;
        self.output.flush()?;
        // The cooked terminal handles editing and returns one line per read. Keep filename bytes exact.
        let mut line = Vec::new();
        BufReader::new(&self.input).read_until(b'\n', &mut line)?;
        if line.pop() != Some(b'\n') {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(OsString::from_vec(line).into())
    }

    #[cfg(windows)]
    pub fn read_path(&mut self, prompt: &str) -> io::Result<PathBuf> {
        use std::{
            ffi::OsString,
            os::windows::{ffi::OsStringExt, io::AsRawHandle},
        };
        use windows_sys::Win32::System::Console::ReadConsoleW;
        crate::windows::write_output_to_console(self.output.as_raw_handle(), prompt)?;
        let mut line = Vec::new();
        let mut buffer = [0u16; 512];
        loop {
            let mut count = 0;
            if unsafe {
                ReadConsoleW(
                    self.input.as_raw_handle(),
                    buffer.as_mut_ptr().cast(),
                    buffer.len() as u32,
                    &mut count,
                    std::ptr::null(),
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            if count == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            line.extend_from_slice(&buffer[..count as usize]);
            if line.last() == Some(&10) {
                line.pop();
                if line.last() == Some(&13) {
                    line.pop();
                }
                return Ok(OsString::from_wide(&line).into());
            }
        }
    }
}
