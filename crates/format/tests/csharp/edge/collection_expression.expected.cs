class C
{
    int[] a = [1, 2, 3];
    List<int> b = [];

    void M()
    {
        var c = [.. a, 4];
    }
}
