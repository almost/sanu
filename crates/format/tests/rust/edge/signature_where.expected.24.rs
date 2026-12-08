impl<T> Cache<T> {
  pub fn get_or_insert_with<
    K,
    F,
  >(
    &mut self,
    key: K,
    make: F,
  ) -> Result<
    &T,
    CacheError,
  >
  where
    K: Into<String>
      + Clone,
    F: FnOnce()
      -> Result<
        T,
        CacheError,
      >,
  {
    todo!()
  }
}
