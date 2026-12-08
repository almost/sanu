class C
{
    void M()
    {
        int Local(int x) => x + 1;
        Func<int, int> f = x => x * 2;
        Action a = () =>
        {
            Local(1);
        };
    }
}
