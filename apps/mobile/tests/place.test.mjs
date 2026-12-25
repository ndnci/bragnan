// The sphere, its hologram and the words never cover one another, whatever the phone.
import assert from "node:assert/strict";
import { test } from "node:test";
import { placesOf } from "../src/presence/place.ts";

const phones = {
  small: { width: 320, height: 569, top: 24, composer: 120 },
  usual: { width: 390, height: 844, top: 47, composer: 150 },
  large: { width: 440, height: 956, top: 62, composer: 150 },
  keyboard: { width: 390, height: 844, top: 47, composer: 470 },
  lying: { width: 844, height: 390, top: 0, composer: 120 },
};
const bottom = (b) => b.top + b.height;

for (const [name, screen] of Object.entries(phones))
  test(`places on a phone: ${name}`, () => {
    for (const [talking, projecting, offering] of [
      [false, false],
      [false, false, true],
      [true, false],
      [true, true],
    ]) {
      const { orb, hologram, words } = placesOf(screen, talking, projecting, offering);
      for (const box of [orb, hologram].filter(Boolean)) {
        assert.ok(box.left >= 0 && box.left + box.width <= screen.width, "within the sides");
        assert.ok(box.top >= screen.top, "under the clock");
      }
      if (hologram) assert.ok(bottom(hologram) <= orb.top, "the hologram is above the sphere");
      assert.ok(words >= bottom(orb), "the words are under the sphere");
      if (talking || offering) assert.ok(words < screen.height - screen.composer, "the words have room");
    }
  });

test("the arrangements read as a conversation keep the sphere small, or have none", () => {
  for (const screen of Object.values(phones)) {
    const { orb, hologram, words } = placesOf(screen, true, true, { small: true });
    assert.equal(orb.width, 44);
    assert.equal(hologram, null);
    assert.ok(words >= bottom(orb));
    const talking = placesOf(screen, true, true, { small: true, bare: true });
    assert.equal(talking.orb.width, 0);
    assert.equal(talking.words, words, "the words start at the same place without it");
    const rest = placesOf(screen, false, false, { bare: true });
    assert.ok(rest.words >= screen.top && rest.words < screen.height - screen.composer);
  }
});

test("the hologram needs room, and something to show", () => {
  assert.ok(placesOf(phones.usual, true, true).hologram);
  assert.equal(placesOf(phones.usual, true, false).hologram, null);
  assert.equal(placesOf(phones.usual, false, true).hologram, null);
  assert.equal(placesOf(phones.keyboard, true, true).hologram, null);
});
