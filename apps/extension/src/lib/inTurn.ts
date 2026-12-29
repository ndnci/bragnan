/** What is given to it runs one after the other, in the order it was given; one that fails does not stop those after it. */
export function inTurn(): <T>(what: () => Promise<T>) => Promise<T> {
  let before: Promise<unknown> = Promise.resolve();
  return (what) => {
    const mine = before.then(what);
    before = mine.catch(() => undefined);
    return mine;
  };
}
