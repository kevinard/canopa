//! Tests that select another language run alone in a child process. The
//! selection is process-wide, so it would otherwise reach the tests running
//! beside them, which read or measure English text.

/// `true` where the calling test runs its body; `false` in the parent, once
/// the test has passed in its own process.
///
/// ```ignore
/// if !canopa_i18n::isolated_test!() {
///     return;
/// }
/// ```
#[macro_export]
macro_rules! isolated_test {
    () => {{
        fn here() {}
        $crate::testing::isolated(std::any::type_name_of_val(&here))
    }};
}

/// See [`isolated_test!`]. `here` names a function inside the test.
#[doc(hidden)]
pub fn isolated(here: &str) -> bool {
    const CHILD: &str = "CANOPA_LANGUAGE_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        return true;
    }
    let test = here.strip_suffix("::here").unwrap_or(here);
    let test = test.split_once("::").map_or(test, |(_crate, test)| test);
    let output = std::process::Command::new(std::env::current_exe().expect("test executable"))
        .args([test, "--exact", "--test-threads=1"])
        .env(CHILD, "1")
        .output()
        .expect("the test executable runs");
    let report = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && report.contains("1 passed"),
        "{test} did not pass in its own process:\n{report}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    false
}
