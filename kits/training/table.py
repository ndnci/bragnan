"""Trains a model on a table, in a workshop of its own, without network (ADR-0114).

Bragnan runs `python table.py step` again and again until it answers `"done": true`. Each step does one
thing (prepare, one method, the final measure) and keeps where it is in `state.json`, so that a command that
is stopped or a server that restarts costs one step. `python table.py skip` leaves out the method that took
too long. `python table.py predict` reads `model.onnx` and `rows.csv`, and writes `predictions.csv`.

The model that is delivered is the one that was measured, on rows it never saw. It is an ONNX file: numbers
and operations, never a program. Every answer is one line of JSON.
"""

import json
import math
import os
import sys
import warnings

import numpy as np
import pandas as pd

warnings.filterwarnings("ignore")

ROWS = 200_000
COLUMNS = 300
CLASSES = 50
FEW = 200
SEED = 7
METHODS = ["linear", "forest", "boosting"]
MISSING = "(missing)"


class Refused(Exception):
    """The data cannot give a model; the code is a text of the app."""


def load(name):
    with open(name, encoding="utf-8") as f:
        return json.load(f)


def save(name, value):
    with open(name + ".tmp", "w", encoding="utf-8") as f:
        json.dump(value, f, allow_nan=False)
    os.replace(name + ".tmp", name)


def read_table(path, separator):
    """Everything as text: what a column holds is decided here, the same way each time."""
    table = None
    for encoding in ("utf-8-sig", "cp1252"):
        try:
            table = pd.read_csv(path, sep=separator, dtype=str, encoding=encoding, nrows=ROWS + 1)
            break
        except UnicodeDecodeError:
            continue
        except Exception as e:
            raise Refused("unreadable") from e
    if table is None:
        raise Refused("unreadable")
    table.columns = [str(c).strip() for c in table.columns]
    if table.columns.duplicated().any():
        raise Refused("same_names")
    return table.apply(lambda c: c.str.strip()).replace("", None)


def numbers(column):
    """A column as numbers, with a comma or a point for the decimals."""
    text = column.astype("string").str.replace(r"[\s\u00a0\u202f]", "", regex=True)
    plain = pd.to_numeric(text, errors="coerce")
    if plain.notna().sum() < 0.95 * column.notna().sum():
        plain = pd.to_numeric(
            text.str.replace(".", "", regex=False).str.replace(",", ".", regex=False), errors="coerce"
        )
    return plain.astype("float64").replace([np.inf, -np.inf], np.nan)


def dates(column):
    return pd.to_datetime(column, errors="coerce", format="ISO8601", utc=True)


def mostly(read, column):
    return column.notna().any() and read.notna().sum() >= 0.95 * column.notna().sum()


def kind_of(column):
    """`number`, `date`, `category`, or why it is left out."""
    filled = column.dropna()
    different = filled.nunique()
    if different < 2:
        return "constant" if different else "empty"
    if mostly(numbers(column), column):
        return "number"
    if mostly(dates(column), column):
        return "date"
    if different <= 50 or different <= 0.05 * len(filled):
        return "category"
    return "identifier" if different > 0.95 * len(filled) and filled.str.len().max() <= 40 else "text"


def counts_rows(column):
    """A whole number that only goes up, with few gaps, says which row it is and nothing else."""
    whole = numbers(column)
    if whole.isna().any() or (whole % 1 != 0).any():
        return False
    return (whole.diff().dropna() > 0).all() and whole.max() - whole.min() < 3 * len(whole)


def inputs(table, columns):
    """The columns of the person as the inputs of the model, `x0`, `x1`… whatever the columns are called."""
    out = []
    for c in columns:
        name = c["name"]
        column = table[name] if name in table else pd.Series([None] * len(table), index=table.index, dtype="object")
        if c["kind"] == "number":
            out.append(numbers(column).astype("float32"))
        elif c["kind"] == "date":
            day = dates(column).dt
            out += [part.astype("float32") for part in (day.year, day.month, day.weekday)]
        else:
            out.append(column.astype("object").where(column.notna(), MISSING))
    return pd.DataFrame({f"x{i}": column for i, column in enumerate(out)}, index=table.index)


def sources(columns):
    """For each input of the model, the column it comes from, and the part of it."""
    parts = {"date": ["year", "month", "weekday"]}
    return [(c["name"], part) for c in columns for part in parts.get(c["kind"], [None])]


def is_figures(column):
    return column.dtype.kind in "fiu"


def finite(value):
    value = float(value)
    return value if math.isfinite(value) else None


def measures(goal, truth, said):
    from sklearn import metrics as m

    if goal == "category":
        return {
            "accuracy": finite(m.accuracy_score(truth, said)),
            "balanced": finite(m.balanced_accuracy_score(truth, said)),
            "f1": finite(m.f1_score(truth, said, average="macro", zero_division=0)),
        }
    return {
        "mean_error": finite(m.mean_absolute_error(truth, said)),
        "large_errors": finite(math.sqrt(m.mean_squared_error(truth, said))),
        "explained": finite(m.r2_score(truth, said)),
    }


def the_target(table, job, notes):
    """The rows that can be learned from, and what they say of the target."""
    target = job["target"]
    table = table[table[target].notna()].drop_duplicates()
    if job["goal"] == "number":
        truth = numbers(table[target])
        if not mostly(truth, table[target]):
            raise Refused("target_not_a_number")
        truth = truth[truth.notna()]
    else:
        truth = table[target].astype("object")
        counts = truth.value_counts()
        rare = counts[counts < 10].index
        if len(counts) - len(rare) > CLASSES or len(rare) == len(counts) > CLASSES:
            raise Refused("too_many_values")
        if len(rare):
            notes.append({"code": "rare_values", "values": [str(v)[:60] for v in rare[:10]], "count": len(rare)})
            truth = truth[~truth.isin(rare)]
    if len(truth) < 50:
        raise Refused("too_few_rows")
    if truth.nunique() < 2:
        raise Refused("target_constant")
    return table.loc[truth.index], truth


def apart(table, truth, job):
    """The rows to learn from, and a fifth kept aside. With a date, the last ones: what comes later is what a
    model must foresee."""
    from sklearn.model_selection import train_test_split

    category, order = job["goal"] == "category", job.get("order")
    if order and order in table and mostly(dates(table[order]), table[order]):
        by_time = dates(table[order]).sort_values(kind="stable").index
        cut = int(len(by_time) * 0.8)
        learn, aside = by_time[:cut], by_time[cut:]
        if category:
            aside = aside[truth[aside].isin(truth[learn].unique())]
            if truth[learn].value_counts().min() < 3 or truth[learn].nunique() < 2 or len(aside) < 10:
                raise Refused("target_changes")
        return learn, aside, order
    learn, aside = train_test_split(
        table.index, test_size=0.2, random_state=SEED, stratify=truth if category else None
    )
    return learn, aside, None


def prepare(job):
    from sklearn.dummy import DummyClassifier, DummyRegressor

    table, notes = read_table("data.csv", job["separator"]), []
    if job["target"] not in table:
        raise Refused("no_target")
    if len(table) > ROWS:
        table = table.iloc[:ROWS]
        notes.append({"code": "first_rows", "count": ROWS})
    table, truth = the_target(table, job, notes)
    if len(table) < FEW:
        notes.append({"code": "few_rows", "count": len(table)})

    learn, aside, order = apart(table, truth, job)
    columns, left_out = [], []
    for name in table.columns.drop(job["target"]):
        # Decided from the rows to learn from: the others are not looked at.
        kind = kind_of(table.loc[learn, name])
        if name in job.get("ignore", []):
            kind = "asked"
        elif kind == "number" and counts_rows(table[name]):
            kind = "identifier"
        if kind in ("number", "date", "category"):
            columns.append({"name": name, "kind": kind})
        else:
            left_out.append({"name": name, "why": kind})
    if len(columns) > COLUMNS:
        raise Refused("too_many_columns")
    if not columns:
        raise Refused("no_column")
    x = inputs(table, columns)
    # Kept for the steps that follow, in this home only.
    x.loc[learn].to_pickle("learn_x.pkl")
    x.loc[aside].to_pickle("aside_x.pkl")
    truth[learn].to_pickle("learn_y.pkl")
    truth[aside].to_pickle("aside_y.pkl")

    category = job["goal"] == "category"
    guess = DummyClassifier(strategy="most_frequent") if category else DummyRegressor(strategy="median")
    said = guess.fit(np.zeros((len(learn), 1)), truth[learn]).predict(np.zeros((len(aside), 1)))
    return {
        "rows": {"learned": len(learn), "aside": len(aside), "by_time": order},
        "columns": columns,
        "left_out": left_out,
        "notes": notes,
        "baseline": measures(job["goal"], truth[aside], said),
    }


def pipeline(method, goal, x):
    from sklearn import ensemble, linear_model
    from sklearn.compose import ColumnTransformer
    from sklearn.impute import SimpleImputer
    from sklearn.pipeline import make_pipeline
    from sklearn.preprocessing import OneHotEncoder, StandardScaler

    figures = [c for c in x if is_figures(x[c])]
    words = [c for c in x if c not in figures]
    parts = []
    if figures:
        fill = SimpleImputer(strategy="median", keep_empty_features=True)
        parts.append(("figures", make_pipeline(fill, StandardScaler()) if method == "linear" else fill, figures))
    if words:
        parts.append(("words", OneHotEncoder(handle_unknown="ignore", sparse_output=False), words))
    trees = {"n_estimators": 200, "max_depth": 16, "min_samples_leaf": 2, "n_jobs": -1, "random_state": SEED}
    rounds = {"max_iter": 200, "early_stopping": True, "random_state": SEED}
    category = goal == "category"
    if method == "linear":
        model = linear_model.LogisticRegression(max_iter=2000, class_weight="balanced") if category else (
            linear_model.Ridge()
        )
    elif method == "forest":
        model = ensemble.RandomForestClassifier(class_weight="balanced_subsample", **trees) if category else (
            ensemble.RandomForestRegressor(**trees)
        )
    else:
        model = ensemble.HistGradientBoostingClassifier(class_weight="balanced", **rounds) if category else (
            ensemble.HistGradientBoostingRegressor(**rounds)
        )
    return make_pipeline(ColumnTransformer(parts), model)


def compare(job, method):
    """How well a method does on the rows to learn from: three times, on a third it did not see."""
    from sklearn.model_selection import KFold, StratifiedKFold, cross_val_score

    x, y = pd.read_pickle("learn_x.pkl"), pd.read_pickle("learn_y.pkl")
    category = job["goal"] == "category"
    folds = (StratifiedKFold if category else KFold)(3, shuffle=True, random_state=SEED)
    scoring = "balanced_accuracy" if category else "neg_mean_absolute_error"
    scores = cross_val_score(pipeline(method, job["goal"], x), x, y, cv=folds, scoring=scoring)
    return finite(abs(scores.mean()))


def to_onnx(model, x, card):
    from skl2onnx import convert_sklearn
    from skl2onnx.common.data_types import FloatTensorType, StringTensorType

    kinds = [(c, (FloatTensorType if is_figures(x[c]) else StringTensorType)([None, 1])) for c in x]
    options = {id(model): {"zipmap": False}} if card["goal"] == "category" else None
    made = convert_sklearn(model, initial_types=kinds, options=options, target_opset=17)
    entry = made.metadata_props.add()
    entry.key, entry.value = "bragnan", json.dumps(card)
    return made.SerializeToString()


def ask(session, goal, x):
    """What the model says for each row, and how sure it is, from 0 to 1."""
    rows = {c: x[c].to_numpy(dtype="float32" if is_figures(x[c]) else "object").reshape(-1, 1) for c in x}
    said = session.run(None, rows)
    if goal == "category":
        return said[0].reshape(-1), said[1].max(axis=1)
    return said[0].reshape(-1), None


def is_better(goal, truth, said, guess):
    """Whether the model beats a guess when the rows kept aside are drawn again: `yes`, `unsure` or `no`."""
    from sklearn.metrics import recall_score

    draw, gains = np.random.default_rng(SEED), []
    for _ in range(200):
        rows = draw.integers(0, len(truth), len(truth))
        t, s = truth[rows], said[rows]
        if goal == "category":
            # A guess finds one value in all of them, whatever their number.
            values = np.unique(t)
            gains.append(recall_score(t, s, labels=values, average="macro", zero_division=0) - 1 / len(values))
        else:
            gains.append(np.abs(t - guess).mean() - np.abs(t - s).mean())
    low, high = np.percentile(gains, [2.5, 97.5])
    return "yes" if low > 0 else "no" if high <= 0 else "unsure"


def what_matters(model, x, y, goal, columns):
    """How much worse the model does when a column is shuffled, as a share of all of them."""
    from sklearn.inspection import permutation_importance

    sample = x.index[:2000]
    scoring = "balanced_accuracy" if goal == "category" else "neg_mean_absolute_error"
    found = permutation_importance(
        model, x.loc[sample], y.loc[sample], scoring=scoring, n_repeats=3, random_state=SEED
    )
    weights = {}
    for (name, _), weight in zip(sources(columns), found.importances_mean, strict=True):
        weights[name] = weights.get(name, 0) + max(float(weight), 0)
    total = sum(weights.values())
    shares = [{"name": n, "share": w / total} for n, w in weights.items() if total and w / total >= 0.005]
    return sorted(shares, key=lambda m: -m["share"])[:20]


def finish(job, state):
    import onnxruntime

    goal = job["goal"]
    tried = [t for t in state["tried"] if t["score"] is not None]
    if not tried:
        raise Refused("too_slow")
    best = (max if goal == "category" else min)(tried, key=lambda t: t["score"])["method"]
    x, y = pd.read_pickle("learn_x.pkl"), pd.read_pickle("learn_y.pkl")
    aside_x, aside_y = pd.read_pickle("aside_x.pkl"), pd.read_pickle("aside_y.pkl")
    columns = state["prepared"]["columns"]
    model = pipeline(best, goal, x).fit(x, y)
    card = {"format": 1, "goal": goal, "target": job["target"], "method": best, "columns": columns}
    # For whoever uses the file elsewhere: what each input is.
    card["inputs"] = [
        {"input": f"x{i}", "column": name} | ({"part": part} if part else {})
        for i, (name, part) in enumerate(sources(columns))
    ]
    if goal == "category":
        card["values"] = [str(v) for v in model.classes_]
    blob = to_onnx(model, x, card)
    with open("model.onnx", "wb") as f:
        f.write(blob)

    # Measured from the file itself: what is announced is what will be used.
    session = onnxruntime.InferenceSession(blob, providers=["CPUExecutionProvider"])
    said, _ = ask(session, goal, aside_x)
    truth = aside_y.to_numpy()
    report = dict(state["prepared"], card=card, method=best, tried=state["tried"])
    report["measures"] = measures(goal, truth, said)
    report["better"] = is_better(goal, truth, said, None if goal == "category" else float(y.median()))
    report["matters"] = what_matters(model, aside_x, aside_y, goal, columns)
    if goal == "category":
        from sklearn.metrics import confusion_matrix

        score = report["measures"]["balanced"]
        if len(card["values"]) <= 12:
            counts = confusion_matrix(truth, said, labels=model.classes_).tolist()
            report["confusion"] = {"values": card["values"], "counts": counts}
    else:
        score = report["measures"]["explained"]
        rows = np.random.default_rng(SEED).permutation(len(truth))[:200]
        report["pairs"] = [[finite(truth[i]), finite(said[i])] for i in rows]
    if score > 0.98 and report["matters"]:
        report["notes"].append({"code": "too_good", "values": [report["matters"][0]["name"]]})
    save("report.json", report)


def progress(state):
    return {
        "done": state.get("done", False),
        "part": ("prepared" in state) + len(state["tried"]) + state.get("done", False),
        "parts": len(METHODS) + 2,
        "tried": state["tried"],
    }


def the_state():
    return load("state.json") if os.path.exists("state.json") else {"tried": []}


def step():
    job, state = load("job.json"), the_state()
    if state.get("done"):
        return progress(state)
    if "prepared" not in state:
        state["prepared"] = prepare(job)
    elif len(state["tried"]) < len(METHODS):
        method = METHODS[len(state["tried"])]
        state["tried"].append({"method": method, "score": compare(job, method)})
    else:
        finish(job, state)
        state["done"] = True
    save("state.json", state)
    return progress(state)


def skip():
    state = the_state()
    if "prepared" not in state or len(state["tried"]) >= len(METHODS):
        raise Refused("too_slow")
    state["tried"].append({"method": METHODS[len(state["tried"])], "score": None})
    save("state.json", state)
    return progress(state)


def predict():
    import onnxruntime

    session = onnxruntime.InferenceSession("model.onnx", providers=["CPUExecutionProvider"])
    card = json.loads(session.get_modelmeta().custom_metadata_map["bragnan"])
    table = read_table("rows.csv", load("job.json")["separator"]).iloc[:ROWS]
    names = [c["name"] for c in card["columns"]]
    missing = [n for n in names if n not in table]
    if len(missing) == len(names):
        raise Refused("no_known_column")
    said, sure = ask(session, card["goal"], inputs(table, card["columns"]))
    # A column the table already has is kept beside.
    name = card["target"] + (" (predicted)" if card["target"] in table else "")
    table[name] = said
    if sure is not None:
        table[name + " (confidence)"] = np.round(sure.astype("float64"), 3)
    table.to_csv("predictions.csv", index=False)
    # A look at the result: long texts are cut there, never in the file.
    first = [{c: v[:200] if isinstance(v, str) else v for c, v in row.items()}
             for row in json.loads(table.iloc[:20].to_json(orient="records"))]
    return {"done": True, "rows": len(table), "column": name, "missing": missing, "first": first}


def main():
    work = {"step": step, "skip": skip, "predict": predict}[sys.argv[1]]
    try:
        answer = work()
    except Refused as e:
        answer = {"refused": str(e)}
    print("\n" + json.dumps(answer, allow_nan=False))


if __name__ == "__main__":
    main()
