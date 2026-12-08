fn f(
  language: Language,
) -> Language {
  match language {
    Language::JavaScriptModule
    | Language::JavaScriptScript =>
      Language::JavaScript,
    Language::Other(
      reason,
    ) =>
      matching
        .old_breaks = OldBreaks::Refused(
        reason,
      ),
    _ => language,
  }
}
