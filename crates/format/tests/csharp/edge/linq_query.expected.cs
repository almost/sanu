class C
{
    void M()
    {
        var q = from x in xs where x.A > 1 orderby x.B descending select new { x.A, x.B };
    }
}
