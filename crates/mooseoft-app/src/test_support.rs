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
