//! Both D-Bus clients used by the Linux desktop must accept header extensions.
#![cfg(any(target_os = "linux", target_os = "freebsd"))]

use zbus5::zvariant::{LE, Value, serialized::Context, to_bytes};

fn reply(flags: u8, field: u8) -> Vec<u8> {
    // The extension precedes the standard REPLY_SERIAL field.
    let fields = vec![(field, Value::U32(17)), (5u8, Value::U32(42))];
    let header = (b'l', 2u8, flags, 1u8, 0u32, 1u32, fields);
    to_bytes(Context::new_dbus(LE, 0), &header)
        .unwrap()
        .to_vec()
}

#[test]
fn legacy_client_preserves_known_fields_and_flags() {
    for (flags, code) in [(1, 10), (0x81, 10), (0xff, 255)] {
        let data =
            zbus5::zvariant::serialized::Data::new(reply(flags, code), Context::new_dbus(LE, 0));
        let (header, used) = data.deserialize::<zbus5::message::Header<'_>>().unwrap();
        assert_eq!(used, data.len());
        assert_eq!(header.reply_serial().unwrap().get(), 42);
        assert_eq!(header.primary().flags().bits(), flags & 7);
    }
}

#[test]
fn current_client_preserves_known_fields_and_flags() {
    let message = zbus6::Message::from_parts(reply(0x81, 10), &mut Vec::new()).unwrap();
    assert_eq!(message.header().reply_serial().unwrap().get(), 42);
    assert!(
        message
            .primary_header()
            .flags()
            .contains(zbus6::message::Flags::NO_REPLY_EXPECTED)
    );
    message.body().validate().unwrap();
}

#[test]
fn invalid_code_and_mistyped_known_fields_are_rejected() {
    // Code zero is reserved. Code one requires an object path, not a u32.
    for code in [0, 1] {
        let bytes = reply(0, code);
        let data = zbus5::zvariant::serialized::Data::new(&bytes, Context::new_dbus(LE, 0));
        assert!(data.deserialize::<zbus5::message::Header<'_>>().is_err());
        assert!(zbus6::Message::from_parts(bytes, &mut Vec::new()).is_err());
    }
}

#[cfg(target_os = "linux")]
#[test]
fn legacy_socket_reports_the_peer_even_when_groups_are_unavailable() {
    use std::{
        os::unix::{fs::MetadataExt, net::UnixStream},
        sync::Arc,
    };
    use zbus5::connection::socket::ReadHalf;

    let (reader, _writer) = UnixStream::pair().unwrap();
    let mut reader = Arc::new(async_io::Async::new(reader).unwrap());
    let peer = async_io::block_on(reader.peer_credentials()).unwrap();
    let process = std::fs::metadata("/proc/self").unwrap();
    assert_eq!(peer.process_id(), Some(std::process::id()));
    assert_eq!(peer.unix_user_id(), Some(process.uid()));
    if let Some(groups) = peer.unix_group_ids() {
        assert!(groups.is_sorted());
        assert!(groups.contains(&process.gid()));
    }
}
