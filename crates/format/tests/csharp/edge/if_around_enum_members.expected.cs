enum Kind
{
    A,
#if NET8_0_OR_GREATER
    B,
#else
    C,
#endif
    D,
}
