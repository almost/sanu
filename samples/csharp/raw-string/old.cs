class Letter
{
    string Body(string name) => Format("""
        Dear {0},
          "thank you"
        """, name, sender, signature);
}
