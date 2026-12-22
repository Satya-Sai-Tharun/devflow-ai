TAX_RATE = 0.19


def with_tax(price):
    return round(price * (1 + TAX_RATE), 2)


def book(price):
    return with_tax(price)


def film(price):
    return with_tax(price)


def game(price):
    return with_tax(price)

