// The formatter may change only a short list of things, and the walk refuses the rest.
/// Lay out Rust with the rustfmt program, with an explicit empty config.
fn f() {
    let x = 1; // keeps the old layout when the width is too small to help
}
