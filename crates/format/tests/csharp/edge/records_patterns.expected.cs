record P(int X, int Y);

record struct Q(int A)
{
    public int B { get; init; }
}

class C
{
    bool M(object o) => o is P { X: > 1 } or Q(_) and not null;
}
