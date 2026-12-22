//! Ends the process where a test asks for it, to see what a real kill leaves
//! behind. Nothing of it is in a program built without `fake-provider`.

pub(crate) fn die(_point: &str) {
    #[cfg(feature = "fake-provider")]
    if std::env::var("DEVFLOW_TEST_DIE_AT").is_ok_and(|at| at == _point) {
        std::process::abort();
    }
}
