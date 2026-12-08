class Letter {
    String body(String name) {
        return """
            Dear %s,
              Thank you for your letter.
            """.formatted(name);
    }
}
