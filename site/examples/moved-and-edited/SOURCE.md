# Where this example comes from

- **Project**: Click
- **Repository**: https://github.com/pallets/click
- **Commit**: 848b664ede2e854cfd89d0b46506df32c8a40e27 (https://github.com/pallets/click/commit/848b664ede2e854cfd89d0b46506df32c8a40e27)
- **Commit message**: Default count to 0
- **Author and date**: Armin Ronacher, 2014-05-07
- **File**: `click/core.py`
- **Licence**: BSD-3-Clause. The text is in LICENSE.txt beside this file.
- **Copyright**: Copyright (c) 2014 by Armin Ronacher.

`before.py` is the file in the commit's parent, and `after.py` is the file
in the commit, each cut as below. The change between them is the commit's own:
we made no edit to the code.

What we cut: the classes Context, Command, MultiCommand, Group,
CommandCollection, Parameter and Argument, the same from both sides. The commit
changed only the class Option, which we kept whole with the imports around it.
