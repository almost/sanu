type Callback =
  for<'buf, 'state, 'a>
    fn(
    Node<'a>,
    &mut Formatter<
      'buf,
      'state,
      'a,
    >,
  ) -> FormatResult<()>;
