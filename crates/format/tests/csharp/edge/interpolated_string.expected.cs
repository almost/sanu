class C
{
    string M(int x, string y) => $"value {x, 5:N2} and {(x > 1 ? y : "none")}";
}
