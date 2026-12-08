class C
{
    int M(int x) =>
        x switch
        {
            1 => 10,
            2 => 20,
            _ => 0,
        };

    string N(int x) =>
        x switch
        {
            1 => "a",
            _ => "b",
        };
}
