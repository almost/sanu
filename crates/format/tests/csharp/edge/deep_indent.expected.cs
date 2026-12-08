namespace N
{
    class C
    {
        class D
        {
            class E
            {
                void M()
                {
                    if (true)
                    {
                        while (true)
                        {
                            foreach (var x in y)
                            {
                                using (var z = new Thing())
                                {
                                    Do(x, z, "a string that pushes this line well past the limit");
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
