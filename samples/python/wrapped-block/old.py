def post(letters):
    for letter in letters:
        stamp = buy_stamp(letter.weight)
        letter.attach(stamp)
        box.drop(letter)
    return len(letters)
