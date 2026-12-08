def total(prices):

    return sum(
        price.net + price.tax
        for price in prices
    )
