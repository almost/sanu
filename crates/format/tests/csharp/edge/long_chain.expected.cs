class C
{
    void M()
    {
        var r = items
            .Where(x => x.IsActive && x.Count > 10)
            .Select(x => new { x.Name, x.Count })
            .OrderBy(x => x.Name)
            .ToList();
    }
}
