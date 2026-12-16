#![no_main]
use libfuzzer_sys::fuzz_target;
use mooseoft_fuzz::Fixture;

thread_local! {
    static FIXTURE: Fixture = Fixture::new(&std::env::var("MOOSEOFT_FORMAT").expect("select a format"))
        .expect("initialize public or synthetic fixture");
}

fuzz_target!(|edits: &[u8]| {
    FIXTURE.with(|fixture| fixture.exercise(edits));
});
