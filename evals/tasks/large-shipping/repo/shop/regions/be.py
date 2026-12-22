"""Prices for the region BE."""

VAT_PERCENT = 18
FREE_SHIPPING_FROM = 105
SHIPPING = 7


def shipping(subtotal):
    return 0 if subtotal >= FREE_SHIPPING_FROM else SHIPPING


def total(subtotal):
    gross = subtotal * (100 + VAT_PERCENT) / 100
    return round(gross + shipping(subtotal), 2)
