"""Lend books and maps from the desk of a small library."""

import csv
import datetime
from dataclasses import dataclass, field
from pathlib import Path

LOAN_DAYS = 28
FINE_PER_DAY = 10
MOST_LOANS = 8


class DeskError(Exception):
    """The desk cannot do what the reader asks."""


@dataclass
class Book:
    title: str
    author: str
    shelf: str
    on_loan: bool = False


@dataclass
class Reader:
    name: str
    email: str | None = None
    loans: list["Loan"] = field(default_factory=list)

    def can_borrow(self) -> bool:
        return len(self.loans) < MOST_LOANS


@dataclass(frozen=True)
class Loan:
    book: Book
    reader: Reader
    due: datetime.date

    def days_late(self, today):
        return max((today - self.due).days, 0)

    def fine(self, today):
        # The fine is in whole pence.
        return self.days_late(today) * FINE_PER_DAY


class Desk:
    """Keeps track of who has which book."""

    def __init__(self, books, readers):
        self.books = {book.title: book for book in books}
        self.readers = readers
        self.loans = []

    def lend(self, title, reader, today, days=LOAN_DAYS):
        book = self.books.get(title)
        if book is None:
            raise DeskError(f"We have no book called {title}")
        if book.on_loan:
            raise DeskError(f"{title} is out on loan")
        if not reader.can_borrow():
            raise DeskError("Too many loans")
        loan = Loan(
            book,
            reader,
            due=today + datetime.timedelta(days=days),
        )
        book.on_loan = True
        for loans in (reader.loans, self.loans):
            loans.append(loan)
        return loan

    def take_back(self, loan, today):
        loan.book.on_loan = False
        loan.reader.loans.remove(loan)
        self.loans.remove(loan)
        return loan.fine(today)

    def late_loans(self, today):
        return [loan for loan in self.loans if loan.days_late(today) > 0]


def read_books(path: Path):
    if not path.exists():
        return []
    books = []
    with path.open(newline="") as file:
        for row in csv.DictReader(file):
            books.append(Book(row["title"], row["author"], row["shelf"]))
    return books


def reminder(loan, today):
    days = loan.days_late(today)
    unit = "day" if days == 1 else "days"
    return f"Dear {loan.reader.name}, {loan.book.title} is {days} {unit} late."


def main():
    today = datetime.date.today()
    desk = Desk(read_books(Path("books.csv")), readers=[])
    try:
        for loan in desk.late_loans(today):
            print(reminder(loan, today))
    except BrokenPipeError:
        pass


if __name__ == "__main__":
    main()
