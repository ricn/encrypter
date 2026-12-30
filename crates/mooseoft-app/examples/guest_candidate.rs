//! Single-use local reader in Emscripten MEMFS. Never persist inputs or contact history.
#[cfg(not(target_os = "emscripten"))]
fn main() {}

#[cfg(target_os = "emscripten")]
fn main() {
    println!("{}", probe::verify());
}

#[cfg(target_os = "emscripten")]
mod probe {
    use mooseoft_app::guest::{self, Refused, Review};
    use mooseoft_file::guest::MAX_WIRE;
    use mooseoft_identity::guest::GuestKey;
    use std::{cell::RefCell, fs, io::Read};
    use zeroize::Zeroizing;

    thread_local! {
        static PENDING: RefCell<Option<Review>> = const { RefCell::new(None) };
    }

    fn bounded(name: &str, max: usize) -> Option<Zeroizing<Vec<u8>>> {
        let mut file = fs::File::open(name).ok()?;
        let size = usize::try_from(file.metadata().ok()?.len()).ok()?;
        if size > max {
            return None;
        }
        let mut bytes = Zeroizing::new(vec![0; size]);
        file.read_exact(&mut bytes).ok()?;
        (file.read(&mut [0]).ok()? == 0).then_some(bytes)
    }

    pub fn verify() -> &'static str {
        PENDING.take();
        let Some(payload) = bounded("credential", 73) else {
            return "text";
        };
        let key = if fs::metadata("qr").is_ok() {
            GuestKey::parse_qr(&payload)
        } else {
            let Ok(text) = std::str::from_utf8(&payload) else {
                return "text";
            };
            GuestKey::parse_text(text)
        };
        let Ok(key) = key else { return "text" };
        let Some(wire) = bounded("attachment", MAX_WIRE) else {
            return "size";
        };
        println!("verifying");
        match guest::review(&wire, &key) {
            Ok(review) => {
                // Both signed names exclude control characters, including line breaks.
                let details = format!(
                    "{}\n{}\n{}",
                    review.name(),
                    review.length(),
                    review.signing_name()
                );
                if fs::write("review", details).is_err() {
                    return "failed";
                }
                PENDING.set(Some(review));
                "review"
            }
            Err(Refused::Opening) => "unwrap",
            Err(Refused::Role) => "role",
            Err(Refused::Size) => "size",
            Err(Refused::Integrity) => "integrity",
            Err(Refused::Unsupported | Refused::SignedArchive) => "unsupported",
        }
    }

    // SAFETY: this standalone module defines a single export with this name.
    // The local worker invokes it with no arguments, and no pointers cross the ABI.
    #[unsafe(no_mangle)]
    pub extern "C" fn mooseoft_approve_sample() -> i32 {
        let Some(review) = PENDING.take() else {
            return 0;
        };
        i32::from(fs::write("approved", review.approve().as_slice()).is_ok())
    }
}
