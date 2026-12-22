import csv
import io


def adults(people):
    return [p for p in people if p["age"] >= 18]


def export_csv(people):
    out = io.StringIO()
    writer = csv.DictWriter(out, ["name", "age"])
    writer.writeheader()
    writer.writerows(people)
    return out.getvalue()
