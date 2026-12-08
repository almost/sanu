#nullable enable
using System;

#region Logging
static class Log
{
#if DEBUG && TRACE
    public static void Write(string message) => Console.WriteLine(message, first, second);
#else
    public static void Write(string text) { }
#endif
}
#endregion
