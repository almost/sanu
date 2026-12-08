class Letter
{
    string Body(string name) => Format("""
        Dear {0},
          "many thanks"
        """, name, sender, signature);
}
