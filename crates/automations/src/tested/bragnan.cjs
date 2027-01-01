// Bragnan, while the tests of a program run: nothing answers, a test gives its own answers.
class Refused extends Error {}

function use(tool) {
  throw new Error(`no test answers for ${tool}: use mock.method(bragnan, "use", () => ...) before the call`);
}

module.exports = { use, Refused };
