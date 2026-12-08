macro_rules! arguments {
    ($($arg:expr),*) => { ($($arg),*) };
}

fn sample() {
    show(first, /* between */ second);
    /* Two lines
       of text */
    let raw = r##"a "# inside"##;
    let continued = "first\
        second";
    let values = vec![first_argument, second_argument, third_argument, fourth_argument];
    arguments!(first_argument, second_argument, third_argument, fourth_argument);
    compute(first_argument, second_argument, third_argument, fourth_argument);
}
