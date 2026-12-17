//! Exercise the locked rpassword patch with synthetic input and no terminal.
use rpassword::{ConfigBuilder, prompt_password_with_config};
use std::io::{self, Cursor, ErrorKind, Read};

#[test]
fn edits_multibyte_input_and_stops_at_carriage_return() -> io::Result<()> {
    let config = ConfigBuilder::new()
        .input_data("å🚲\x7fβ\r\nunused")
        .output_discard()
        .build();
    let value = prompt_password_with_config("prompt", config)?;
    assert!(value == "åβ");
    Ok(())
}

#[test]
fn propagates_read_failure_mid_character() {
    struct Offline;
    impl Read for Offline {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(ErrorKind::BrokenPipe.into())
        }
    }

    let config = ConfigBuilder::new()
        .input_reader(Cursor::new(b"abc\xf0\x9f").chain(Offline))
        .output_discard()
        .build();
    let result = prompt_password_with_config("prompt", config);
    assert!(matches!(result, Err(e) if e.kind() == ErrorKind::BrokenPipe));
}

#[test]
fn stops_on_a_short_prompt_write_before_reading_input() {
    struct Unread;
    impl Read for Unread {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            panic!("input read after a failed prompt")
        }
    }

    let config = ConfigBuilder::new()
        .input_reader(Unread)
        .output_writer(Cursor::new([0u8; 1]))
        .build();
    let result = prompt_password_with_config("prompt", config);
    assert!(matches!(result, Err(e) if e.kind() == ErrorKind::WriteZero));
}
