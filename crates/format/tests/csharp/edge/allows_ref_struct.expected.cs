class C
{
    static void M<T>(T value)
        where T : allows ref struct { }
}
