func balance(credit: Int, debit: Int) -> Int {
    let total = credit -debit
    let flipped = -total
    let forced = Int("1")! + (try! limit())
    return total + flipped * 2
}
