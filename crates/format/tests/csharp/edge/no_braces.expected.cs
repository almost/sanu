class C
{
    void M(int a)
    {
        if (a > 1)
            M(a - 1);
        else
            for (; ; )
                a++;
        while (a > 0)
            a--;
        foreach (var x in y)
            z(x);
    }
}
