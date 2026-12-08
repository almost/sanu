fn f() {
    for a in b {
        if let Some(x) = a {
            match x {
                Kind::Some => {
                    self.counter
                        .increment_by_one_and_notify(x.identifier_with_long_name);
                }
                _ => {}
            }
        }
    }
}
