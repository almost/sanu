"""Lend books from the desk of a small library."""

import csv
import datetime
from dataclasses import dataclass, field

LOAN_DAYS = 21
FINE_PER_DAY = 10


@dataclass
class Book:
    title: str
    author: str
    shelf: str
    on_loan: bool = False


@dataclass
class Reader:
    name: str
    email: str
    loans: list = field(default_factory=list)

    def can_borrow(self):
        return len(self.loans) < 5


@dataclass
class Loan:
    book: Book
    reader: Reader
    due: datetime.date

    def days_late(self, today):
        return max(0, (today - self.due).days)


class Desk:
    """Keeps track of who has which book."""

    def __init__(self, books, readers):
        self.books = books
        self.readers = readers
        self.loans = []

    def find(self, title):
        for book in self.books:
            if book.title == title:
                return book
        return None

    def lend(self, title, reader, today):
        book = self.find(title)
        if book is None:
            raise LookupError("We have no book called " + title)
        if book.on_loan:
            raise ValueError(title + " is out on loan")
        if not reader.can_borrow():
            raise ValueError("Too many loans")
        loan = Loan(book, reader, today + datetime.timedelta(days=LOAN_DAYS))
        book.on_loan = True
        reader.loans.append(loan)
        self.loans.append(loan)
        return loan

    def take_back(self, loan, today):
        # The fine is in pence.
        fine = loan.days_late(today) * FINE_PER_DAY
        loan.book.on_loan = False
        loan.reader.loans.remove(loan)
        self.loans.remove(loan)
        return fine

    def late_loans(self, today):
        late = []
        for loan in self.loans:
            if loan.days_late(today) > 0:
                late.append(loan)
        return late


def read_books(path):
    books = []
    with open(path) as file:
        for row in csv.DictReader(file):
            books.append(Book(row["title"], row["author"], row["shelf"]))
    return books


def reminder(loan, today):
    days = loan.days_late(today)
    return f"Dear {loan.reader.name}, {loan.book.title} is {days} days late."


def main():
    today = datetime.date.today()
    desk = Desk(read_books("books.csv"), [])
    for loan in desk.late_loans(today):
        print(reminder(loan, today))


if __name__ == "__main__":
    main()
