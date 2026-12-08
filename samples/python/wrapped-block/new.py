def post(letters):
    if box.is_open():
        with box.lock():
            for letter in letters:
                stamp = buy_stamp(letter.weight)
                letter.attach(stamp)
                box.drop(letter)
    return len(letters)
