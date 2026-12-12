# Expenses, written in Python: no build, the host runs it as it is (docs/apps/python.md).
# Each tool gets its arguments (checked against the manifest's JSON Schema) as keyword arguments
# and returns bragnan.output(content for the model, one line for Activity).
import datetime
from decimal import Decimal, InvalidOperation

import bragnan


def money(value):
    try:
        amount = Decimal(str(value)).quantize(Decimal("0.01"))
    except InvalidOperation:
        raise bragnan.Invalid("the amount must be a number, like 12.50") from None
    if amount <= 0:
        raise bragnan.Invalid("the amount must be more than zero")
    return amount


def month_of(value):
    if not value:
        return datetime.date.today().strftime("%Y-%m")
    try:
        return datetime.datetime.strptime(value, "%Y-%m").strftime("%Y-%m")
    except ValueError:
        raise bragnan.Invalid("the month is written YYYY-MM, like 2026-03") from None


@bragnan.tool
def add_expense(amount, category, note="", date=None):
    spent = money(amount)
    try:
        day = datetime.date.fromisoformat(date) if date else datetime.date.today()
    except ValueError:
        raise bragnan.Invalid("the date is written YYYY-MM-DD") from None
    clean = category.strip()
    if not clean:
        raise bragnan.Invalid("an expense needs a category")
    bragnan.db.execute(
        "INSERT INTO expenses (spent_on, amount, category, note) VALUES (?1, ?2, ?3, ?4)",
        [day.isoformat(), str(spent), clean, note.strip()],
    )
    return bragnan.output(
        {"date": day.isoformat(), "amount": str(spent), "category": clean},
        "Added %s to %s" % (spent, clean),
    )


@bragnan.tool
def list_expenses(month=None):
    m = month_of(month)
    rows = bragnan.db.query(
        "SELECT spent_on AS date, amount, category, note FROM expenses"
        " WHERE substr(spent_on, 1, 7) = ?1 ORDER BY spent_on, id",
        [m],
    )
    return bragnan.output(rows, "%d expense(s) in %s" % (len(rows), m))


@bragnan.tool
def month_summary(month=None):
    m = month_of(month)
    rows = bragnan.db.query(
        "SELECT category, amount FROM expenses WHERE substr(spent_on, 1, 7) = ?1", [m]
    )
    # Categories differ only by case ("Groceries", "groceries"): one total, the first name seen.
    names, totals = {}, {}
    for r in rows:
        key = r["category"].casefold()
        names.setdefault(key, r["category"])
        totals[key] = totals.get(key, Decimal("0")) + Decimal(r["amount"])
    total = sum(totals.values(), Decimal("0"))
    by_category = [
        {"category": names[k], "total": str(t)}
        for k, t in sorted(totals.items(), key=lambda kv: kv[1], reverse=True)
    ]
    return bragnan.output(
        {"month": m, "total": str(total), "by_category": by_category},
        "%s spent in %s" % (total, m),
    )
