//! In-process observations for the two clients' encryption tests.
use std::{
    cell::{Cell, RefCell},
    fs::File,
    rc::{Rc, Weak},
};

thread_local! {
    static STAGE: Cell<Option<Weak<RefCell<File>>>> = const { Cell::new(None) };
}

pub fn fail_wrap_at(slot: usize) {
    STAGE.set(None);
    mooseoft_identity::recipient::fail_wrap_at(slot);
}

// Observe the actual anonymous file without extending its lifetime.
pub(crate) fn observe_stage(file: File) -> Rc<RefCell<File>> {
    let stage = Rc::new(RefCell::new(file));
    STAGE.set(Some(Rc::downgrade(&stage)));
    stage
}

pub fn assert_stage_released() {
    let stage = STAGE.take().expect("encryption did not open a stage");
    assert!(stage.upgrade().is_none(), "encryption retained the stage");
}

#[test]
#[should_panic(expected = "encryption retained the stage")]
fn detects_a_live_anonymous_stage() {
    let _stage = observe_stage(mooseoft_platform::private_stage().unwrap());
    assert_stage_released();
}

pub use mooseoft_platform::machine::test_location;

/// Override time for a single test thread until the returned guard is dropped.
pub fn at_time(timestamp: u64) -> impl Drop {
    struct Clock(Option<u64>);
    impl Drop for Clock {
        fn drop(&mut self) {
            crate::CLOCK.set(self.0);
        }
    }
    Clock(crate::CLOCK.replace(Some(timestamp)))
}

/// Configure one test thread with a public vector and synthetic installation.
pub fn managed_machine(root: &std::path::Path) -> impl Drop {
    let store = test_location(root);
    let clock = at_time(1800000001);
    struct Scope<T>(T);
    impl<T> Drop for Scope<T> {
        fn drop(&mut self) {}
    }
    Scope((store, clock))
}

pub fn managed_vector() -> (std::path::PathBuf, crate::provision::Pins, String) {
    let kit =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/identity/managed-v1");
    let values: serde_json::Value =
        serde_json::from_slice(&std::fs::read(kit.join("pins.json")).unwrap()).unwrap();
    let value = |key: &str| values[key].as_str().unwrap().to_owned();
    (
        kit,
        crate::provision::Pins {
            organization: value("organization"),
            authority: value("authority"),
            signer: value("signer"),
        },
        value("device"),
    )
}
