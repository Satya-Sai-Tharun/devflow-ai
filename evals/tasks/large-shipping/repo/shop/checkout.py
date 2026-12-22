from importlib import import_module


def total(region, lines):
    rules = import_module(f"shop.regions.{region.lower()}")
    return rules.total(sum(price * quantity for price, quantity in lines))
