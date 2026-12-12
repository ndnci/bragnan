// A shopping list, written in JavaScript: no build, the host runs it as it is (docs/apps/javascript.md).
// Each tool takes its arguments (checked against the manifest's JSON Schema) and returns
// bragnan.output(content for the model, one line for Activity).

const list = () => bragnan.db.query("SELECT name, quantity, done FROM items ORDER BY done, added_at, name");

const describe = (items) => {
  const left = items.filter((i) => !i.done);
  return left.length === 0 ? "Nothing left to buy" : `${left.length} item(s) left to buy`;
};

bragnan.tools({
  add_items({ items }) {
    for (const { name, quantity = "" } of items) {
      const clean = name.trim();
      if (!clean) throw bragnan.invalid("an item needs a name");
      bragnan.db.execute(
        `INSERT INTO items (name, quantity) VALUES (?1, ?2)
         ON CONFLICT (name) DO UPDATE SET quantity = excluded.quantity, done = 0`,
        [clean, quantity.trim()],
      );
    }
    const all = list();
    return bragnan.output(all, `Added ${items.length} item(s); ${describe(all).toLowerCase()}`);
  },

  list_items() {
    const all = list();
    return bragnan.output(all, describe(all));
  },

  tick_items({ names }) {
    const missing = [];
    for (const name of names) {
      const { changes } = bragnan.db.execute("UPDATE items SET done = 1 WHERE name = ?1", [name.trim()]);
      if (changes === 0) missing.push(name);
    }
    const all = list();
    return bragnan.output({ items: all, notOnTheList: missing }, describe(all));
  },

  clear_ticked() {
    const { changes } = bragnan.db.execute("DELETE FROM items WHERE done = 1");
    return bragnan.output(list(), `Removed ${changes} ticked item(s)`);
  },
});
