def seconds(text):
    units = {"s": 1, "m": 60, "h": 3600}
    if len(text) < 2 or text[-1] not in units or not text[:-1].isdigit():
        raise ValueError(text)
    return int(text[:-1]) * units[text[-1]]
