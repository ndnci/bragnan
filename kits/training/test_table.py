"""Tests of table.py, on tables made here: `python -m unittest discover -s kits/training`, with the packages of
the `ml` kit."""

import json
import os
import subprocess
import sys
import tempfile
import unittest

import numpy as np
import pandas as pd

SCRIPT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "table.py")


class Home(tempfile.TemporaryDirectory):
    """The home of one training."""

    def path(self, name):
        return os.path.join(self.name, name)

    def ask(self, word):
        done = subprocess.run([sys.executable, SCRIPT, word], cwd=self.name, capture_output=True, text=True)
        assert done.returncode == 0, done.stderr
        return json.loads(done.stdout.strip().splitlines()[-1])

    def give(self, table, **job):
        table.to_csv(self.path("data.csv"), index=False)
        with open(self.path("job.json"), "w", encoding="utf-8") as f:
            json.dump({"separator": ",", **job}, f)

    def train(self, table, **job):
        self.give(table, **job)
        for _ in range(5):
            answer = self.ask("step")
            if "refused" in answer:
                return answer
        assert answer["done"] and answer["part"] == answer["parts"], answer
        with open(self.path("report.json"), encoding="utf-8") as f:
            return json.load(f)

    def predict(self, table):
        table.to_csv(self.path("rows.csv"), index=False)
        return self.ask("predict"), pd.read_csv(self.path("predictions.csv"))


def flats(n=1200):
    draw = np.random.default_rng(1)
    size, town = draw.uniform(15, 150, n), draw.choice(["Lyon", "Paris", "Lille"], n)
    per = pd.Series(town).map({"Lyon": 14, "Paris": 30, "Lille": 11}).to_numpy()
    table = pd.DataFrame(
        {
            "id": range(1, n + 1),
            "size": np.round(size, 1),
            "town": town,
            "seen": pd.date_range("2024-01-01", periods=n, freq="D").strftime("%Y-%m-%d"),
            "empty": None,
            "note": [f"a flat with a view, number {i}, and a long text about it" for i in draw.permutation(n)],
            "rent": np.round(size * per + draw.normal(0, 40, n)),
        }
    )
    table.loc[::17, "size"] = None
    table.loc[::23, "town"] = None
    return table


class Table(unittest.TestCase):
    def home(self):
        home = Home()
        self.addCleanup(home.cleanup)
        return home

    def test_a_number(self):
        home = self.home()
        report = home.train(flats(), goal="number", target="rent")
        self.assertEqual(report["better"], "yes")
        self.assertGreater(report["measures"]["explained"], 0.85)
        self.assertLess(report["measures"]["mean_error"], report["baseline"]["mean_error"] / 2)
        why = {c["name"]: c["why"] for c in report["left_out"]}
        self.assertEqual(why, {"id": "identifier", "empty": "empty", "note": "text"})
        self.assertEqual({m["name"] for m in report["matters"][:2]}, {"size", "town"})
        # New rows: a town it never saw, a comma for the decimals, a column less.
        answer, said = home.predict(pd.DataFrame({"size": ["80,5", "20"], "town": ["Paris", "Nice"]}))
        self.assertEqual((answer["missing"], answer["column"]), (["seen"], "rent"))
        self.assertAlmostEqual(said["rent"][0], 80.5 * 30, delta=350)

    def test_a_category(self):
        home, draw, n = self.home(), np.random.default_rng(2), 900
        late, plan = draw.integers(0, 12, n), draw.choice(["month", "year"], n)
        leaves = (late + (plan == "month") * 3 + draw.normal(0, 2, n)) > 9
        table = pd.DataFrame({"late": late, "plan": plan, "left": np.where(leaves, "yes", "no")})
        table.loc[:3, "left"] = "perhaps"
        table["row"] = draw.normal(size=n)
        report = home.train(table, goal="category", target="left")
        self.assertEqual(report["better"], "yes")
        self.assertGreater(report["measures"]["balanced"], 0.75)
        self.assertEqual(report["notes"][0], {"code": "rare_values", "values": ["perhaps"], "count": 1})
        self.assertEqual(report["confusion"]["values"], ["no", "yes"])
        self.assertEqual(sum(map(sum, report["confusion"]["counts"])), report["rows"]["aside"])
        rows = pd.DataFrame({"late": [0, 11], "plan": ["year", "month"], "left": ["?", "?"]})
        answer, said = home.predict(rows)
        self.assertEqual(answer["column"], "left (predicted)")
        self.assertEqual(list(said["left (predicted)"]), ["no", "yes"])
        self.assertTrue((said["left (predicted) (confidence)"] > 0.5).all())

    def test_chance_is_not_called_a_model(self):
        draw = np.random.default_rng(3)
        table = pd.DataFrame({"a": draw.normal(size=400), "b": draw.choice(["x", "y"], 400)})
        table["coin"] = draw.choice(["heads", "tails"], 400)
        self.assertNotEqual(self.home().train(table, goal="category", target="coin")["better"], "yes")

    def test_the_last_rows_are_kept_aside_and_an_answer_given_away_is_said(self):
        table = flats()
        table["rent with tax"] = table["rent"] * 1.2
        report = self.home().train(table, goal="number", target="rent", order="seen", ignore=["note"])
        self.assertEqual(report["rows"]["by_time"], "seen")
        self.assertIn({"code": "too_good", "values": ["rent with tax"]}, report["notes"])
        self.assertIn({"name": "note", "why": "asked"}, report["left_out"])

    def test_a_table_of_a_spreadsheet(self):
        home, table = self.home(), flats(400)
        home.give(table, goal="number", target="rent", separator=";")
        lines = [";".join(table.columns)]
        for row in table.astype("object").where(table.notna(), "").itertuples(index=False):
            lines.append(";".join(str(v).replace(".", ",") if isinstance(v, float) else str(v) for v in row))
        with open(home.path("data.csv"), "w", encoding="cp1252") as f:
            f.write("\n".join(lines).replace("Lille", "Orl\u00e9ans"))
        while not home.ask("step")["done"]:
            pass
        with open(home.path("report.json"), encoding="utf-8") as f:
            self.assertEqual(json.load(f)["better"], "yes")

    def test_what_cannot_be_learned_is_refused(self):
        plain = flats(100)
        cases = {
            "no_target": (plain, "number", "price"),
            "too_few_rows": (flats(20), "number", "rent"),
            "target_not_a_number": (plain, "number", "town"),
            "too_many_values": (plain, "category", "id"),
            "target_constant": (plain.assign(same="x"), "category", "same"),
            "no_column": (plain[["empty", "note", "rent"]], "number", "rent"),
        }
        for code, (table, goal, target) in cases.items():
            with self.subTest(code):
                self.assertEqual(self.home().train(table, goal=goal, target=target), {"refused": code})

    def test_a_method_too_slow_is_left_out(self):
        home = self.home()
        home.give(flats(300), goal="number", target="rent")
        self.assertEqual(home.ask("skip"), {"refused": "too_slow"})
        home.ask("step")
        self.assertEqual(home.ask("skip")["tried"], [{"method": "linear", "score": None}])
        self.assertTrue([home.ask("step") for _ in range(3)][-1]["done"])


if __name__ == "__main__":
    unittest.main()
