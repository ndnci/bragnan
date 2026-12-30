import type { Scene } from "./scenes";
import { chance, during, HEIGHT, mix, WIDTH, type Pen, type Picture } from "./pen";

/** What a scene knows besides the time: never what a tool returned, but pictures made or watched. */
export interface Seen {
  /** The page the browser shows now, or the picture that was just made. */
  picture: Picture | null;
  /** Width over height of that picture. */
  ratio: number;
}

/** Draws one instant of a scene, `t` seconds after it began. */
type Draw = (p: Pen, t: number, seen: Seen) => void;

const TAU = Math.PI * 2;
const [CX, CY] = [WIDTH / 2, HEIGHT / 2];
/** The window most scenes happen in. */
const W = { x: 70, y: 36, w: 500, h: 328 } as const;
const loop = (t: number, seconds: number) => t % seconds;
const bob = (t: number, by = 4, speed = 1.6) => Math.sin(t * speed) * by;

/** A field one writes in, with what is written so far and its cursor. */
function field(p: Pen, x: number, y: number, w: number, written: number, t: number) {
  p.box(x, y, w, 34, 17, { line: 1.8, alpha: 0.7 });
  p.lens(x + 21, y + 15, 6.5, { alpha: 0.8 });
  p.words(x + 42, y + 14.5, w - 70, 1, { k: written * 0.9, gap: 0, seed: 5, alpha: 0.9 });
  const end = x + 44 + (w - 70) * 0.55 * written * 0.9;
  if (written < 1 || t % 1 < 0.5) p.box(end, y + 8, 2, 18, 1, { color: p.inks.accent });
}

/** The page a browser is on: the real one when it is watched, else one that could be. */
function page(p: Pen, w: number, h: number, seen: Seen, scroll = 0) {
  if (seen.picture) {
    const k = Math.max(w / seen.ratio / h, 1);
    p.with({ alpha: 0.92 }, () => p.c.drawImage(seen.picture!, 0, 0, w, h * k));
    return;
  }
  p.with({ at: [0, -scroll] }, () => {
    p.box(24, 20, w - 48, 84, 10, { alpha: 0.12 });
    p.words(44, 44, w * 0.42, 2, { gap: 20, seed: 3, alpha: 0.85 });
    p.box(w - 160, 48, 104, 30, 15, { color: p.inks.accent, alpha: 0.75 });
    for (const i of [0, 1, 2]) {
      const x = 24 + i * ((w - 36) / 3);
      const cw = (w - 36) / 3 - 12;
      p.box(x, 122, cw, 74, 9, { alpha: 0.16 });
      p.shape(
        [
          [x + 12, 186],
          [x + cw * 0.35, 152],
          [x + cw * 0.55, 172],
          [x + cw * 0.7, 158],
          [x + cw - 12, 186],
        ],
        { alpha: 0.28 },
      );
      p.words(x, 210, cw, 2, { gap: 13, seed: i + 7 });
    }
    p.words(24, 262, w - 48, 8, { gap: 16, seed: 21 });
  });
}

/** The bar of a browser: the address, and a page that loads. */
function browserBar(p: Pen, w: number, loaded: number) {
  p.line(
    [
      [22, 21],
      [15, 15],
      [22, 9],
    ],
    2,
    { alpha: 0.6 },
  );
  p.line(
    [
      [40, 9],
      [47, 15],
      [40, 21],
    ],
    2,
    { alpha: 0.35 },
  );
  p.box(64, 4, w - 96, 22, 11, { alpha: 0.13 });
  p.box(76, 10, 8, 8, 2, { color: p.inks.accent });
  p.words(92, 12.5, w * 0.36, 1, { seed: 9, alpha: 0.75 });
  if (loaded < 1) p.box(0, 31, w * loaded, 2.5, 1, { color: p.inks.accent });
  p.line(
    [
      [0, 33],
      [w, 33],
    ],
    1,
    { alpha: 0.2 },
  );
}

const browser: Draw = (p, t, seen) =>
  p.window(W.x, W.y, W.w, W.h, (w, h) => {
    const at = loop(t, 7);
    browserBar(p, w, seen.picture ? 1 : during(at, 0, 1.2));
    p.c.beginPath();
    p.c.rect(0, 34, w, h - 34);
    p.c.clip();
    p.with({ at: [0, 34], alpha: seen.picture ? 1 : during(at, 0.7, 1.5) }, () =>
      page(p, w, h - 34, seen, 130 * (during(at, 2.6, 3.8) - during(at, 5.4, 6.4))),
    );
    // The one who reads the page: a real one already moves by itself.
    if (!seen.picture) p.pointer(w * 0.7 + bob(t, 14, 0.9), h * 0.6 + bob(t, 10, 1.3), 0);
  });

const act: Draw = (p, t, seen) => {
  const at = loop(t, 6);
  let hand: [number, number] = [430, 300];
  const [form, button]: [number, number][] = [
    [260, 178],
    [452, 268],
  ];
  hand = [mix(hand[0], form![0], during(at, 0.3, 1.2)), mix(hand[1], form![1], during(at, 0.3, 1.2))];
  hand = [mix(hand[0], button![0], during(at, 3, 3.8)), mix(hand[1], button![1], during(at, 3, 3.8))];
  p.window(W.x, W.y, W.w, W.h, (w, h) => {
    browserBar(p, w, 1);
    if (seen.picture) {
      p.c.beginPath();
      p.c.rect(0, 34, w, h - 34);
      p.c.clip();
      p.with({ at: [0, 34] }, () => page(p, w, h - 34, seen));
      return;
    }
    p.words(100, 66, 240, 1, { seed: 4, alpha: 0.9 });
    for (const i of [0, 1]) {
      const on = i === 0 && at > 1.2 && at < 3;
      p.box(100, 92 + i * 52, 300, 34, 8, {
        line: on ? 2.4 : 1.4,
        alpha: on ? 1 : 0.5,
        color: on ? p.inks.accent : undefined,
      });
      p.words(114, 107 + i * 52, 270, 1, {
        k: i === 0 ? during(at, 1.4, 2.8) : 0.7,
        seed: 12 + i,
        alpha: 0.9,
      });
    }
    const pressed = during(at, 4, 4.2) - during(at, 4.3, 4.6);
    p.box(296 + pressed * 2, 206 + pressed, 104 - pressed * 4, 36 - pressed * 2, 10, {
      color: p.inks.accent,
      alpha: 0.9,
    });
    p.tick(348, 224, 18, during(at, 4.4, 4.9), { color: p.inks.ink });
  });
  p.pointer(...hand, at > 3.9 && at < 4.8 ? (at - 3.9) / 0.9 : at > 1.2 && at < 1.9 ? (at - 1.2) / 0.7 : 0);
};

const search: Draw = (p, t) => {
  const at = loop(t, 6.5);
  const typed = during(at, 0.2, 1.6);
  const found = during(at, 1.9, 2.4);
  p.window(W.x, W.y, W.w, W.h, (w) => {
    const y = mix(112, 24, found);
    field(p, mix(80, 28, found), y, mix(w - 160, w - 56, found), typed, t);
    for (let i = 0; i < 4; i++) {
      const k = during(at, 2.2 + i * 0.22, 2.7 + i * 0.22);
      p.with({ alpha: k, at: [0, (1 - k) * 18] }, () => {
        const top = 80 + i * 54;
        p.box(28, top, 30, 30, 8, { alpha: 0.2 });
        p.dot(43, top + 15, 6, { alpha: 0.6, color: i === 1 ? p.inks.accent : undefined });
        p.words(72, top + 2, 250, 1, { seed: i * 3 + 2, alpha: 0.95 });
        p.words(72, top + 18, w - 120, 1, { seed: i * 5 + 1, alpha: 0.4 });
      });
    }
    // One of them is chosen.
    const chosen = during(at, 4.1, 4.5);
    p.box(16, 126, w - 32, 46, 12, { color: p.inks.accent, alpha: 0.16 * chosen });
    p.box(16, 126, w - 32, 46, 12, { color: p.inks.accent, line: 2.4, alpha: chosen });
  });
  // The lens goes over what was found.
  if (at > 2.8 && at < 4.2)
    p.with({ alpha: during(at, 2.8, 3) - during(at, 3.9, 4.2) }, () =>
      p.lens(480, mix(150, 300, during(at, 2.9, 3.9)), 26, { color: p.inks.accent }),
    );
};

const papers: Draw = (p, t) => {
  const at = loop(t, 6);
  for (let i = 4; i >= 0; i--) {
    const k = during(at, i * 0.2, 0.7 + i * 0.2);
    const front = i === 0;
    p.with(
      {
        at: [CX + (i % 2 ? 1 : -1) * i * 52 * k, CY + 6 + i * 5],
        turn: (i % 2 ? 1 : -1) * i * 0.075 * k,
        scale: 1 - i * 0.05,
      },
      () => {
        p.document(-96, -146, 192, 268, { seed: i + 2 });
        p.words(-60, -128, 120, 1, { alpha: 0.95, seed: i });
        if (!front) return;
        // A figure of the paper, drawn as it is read.
        p.erase(-70, -20, 140, 72, 6);
        p.box(-70, -20, 140, 72, 6, { line: 1.2, alpha: 0.5 });
        p.line(
          [
            [-60, 40],
            [-36, 24],
            [-14, 30],
            [10, 4],
            [34, 10],
            [60, -10],
          ],
          3,
          { color: p.inks.accent, upTo: during(at, 1.6, 3.4) },
        );
      },
    );
  }
  const y = mix(80, 300, during(at, 2.2, 4.8));
  p.lens(mix(270, 350, 0.5 + 0.5 * Math.sin(at * 2.4)), y, 32, { color: p.inks.accent });
};

const read: Draw = (p, t) => {
  const at = loop(t, 5);
  p.document(CX - 124, 26, 248, 344, { seed: 6 });
  p.words(CX - 88, 52, 130, 1, { alpha: 1, seed: 2 });
  // A light goes down the page, line after line.
  const y = mix(98, 344, at / 5);
  p.box(CX - 140, y - 11, 280, 22, 6, { color: p.inks.accent, alpha: 0.28 });
  p.box(CX - 146, y - 1, 292, 2, 1, { color: p.inks.accent });
  // What is worth keeping leaves it.
  for (let i = 0; i < 6; i++) {
    const k = during(at, 0.5 + i * 0.65, 1.7 + i * 0.65);
    const side = i % 2 ? 1 : -1;
    if (k > 0 && k < 1)
      p.box(CX + side * mix(90, 270, k) - 18, mix(110 + i * 38, 80 + i * 42, k), 36, 6, 3, {
        alpha: 1 - k * 0.8,
        color: p.inks.accent,
      });
  }
};

const download: Draw = (p, t) => {
  const at = loop(t, 4.5);
  const k = during(at, 0.2, 3.2);
  for (let i = 0; i < 16; i++) {
    const fall = (t * (0.5 + chance(i) * 0.5) + chance(i + 40)) % 1;
    p.box(CX - 90 + chance(i + 9) * 180, 20 + fall * 200, 4, 14, 2, {
      alpha: 0.5 * Math.sin(fall * Math.PI),
    });
  }
  const y = bob(t, 9, 5) * (1 - during(at, 3.1, 3.4));
  p.with({ at: [CX, 130 + y] }, () => {
    p.line(
      [
        [0, -72],
        [0, 46],
      ],
      11,
      { color: p.inks.accent },
    );
    p.line(
      [
        [-40, 8],
        [0, 48],
        [40, 8],
      ],
      11,
      { color: p.inks.accent },
    );
  });
  p.line(
    [
      [CX - 110, 206],
      [CX - 110, 252],
      [CX + 110, 252],
      [CX + 110, 206],
    ],
    7,
    { alpha: 0.85 },
  );
  p.box(CX - 160, 304, 320, 16, 8, { alpha: 0.18 });
  p.box(CX - 160, 304, Math.max(16, 320 * k), 16, 8, { color: p.inks.accent });
  p.tick(CX, 350, 26, during(at, 3.3, 3.7));
};

const find: Draw = (p, t) => {
  const at = loop(t, 5.4);
  p.window(W.x, W.y, W.w, W.h, (w) => {
    for (let i = 0; i < 5; i++) p.words(20, 26 + i * 30, 76, 1, { seed: i + 30, alpha: i === 1 ? 1 : 0.4 });
    p.line(
      [
        [118, 0],
        [118, 300],
      ],
      1,
      { alpha: 0.25 },
    );
    for (let i = 0; i < 8; i++) {
      const [x, y] = [148 + (i % 4) * 86, 28 + Math.floor(i / 4) * 124];
      const on = Math.floor(at / 0.6) === i || (at > 4.6 && i === 6);
      p.with({ at: [x, y] }, () => {
        const look = { alpha: on ? 1 : 0.45, color: on ? p.inks.accent : undefined };
        if (i % 3 === 0) {
          p.shape(
            [
              [0, 8],
              [20, 8],
              [27, 16],
              [58, 16],
              [58, 62],
              [0, 62],
            ],
            { ...look, alpha: look.alpha * 0.5 },
          );
          p.shape(
            [
              [0, 8],
              [20, 8],
              [27, 16],
              [58, 16],
              [58, 62],
              [0, 62],
            ],
            { ...look, line: 2 },
          );
        } else {
          p.shape(
            [
              [8, 4],
              [38, 4],
              [50, 16],
              [50, 64],
              [8, 64],
            ],
            { ...look, line: 2 },
          );
          p.words(15, 26, 28, 3, { gap: 11, seed: i });
        }
        p.words(4, 78, 54, 1, { seed: i + 3, alpha: on ? 1 : 0.45 });
      });
    }
    p.tick(w - 172, 214, 22, during(at, 4.7, 5));
  });
};

const write: Draw = (p, t) => {
  const at = loop(t, 5.5);
  const k = Math.min(1, at / 4.4);
  const [x, y, w] = [CX - 130, 24, 260];
  p.document(x, y, w, 350, { k: k * 1, seed: 11 });
  const lines = Math.floor((350 - w * 0.24 - 14) / 13);
  const line = k * lines;
  const at_x = x + w * 0.14 + w * 0.7 * (line % 1);
  const at_y = y + w * 0.24 + 10 + Math.floor(line) * 13;
  p.with({ at: [at_x, at_y], turn: 0.12 + 0.06 * Math.sin(t * 16) }, () => {
    p.shape(
      [
        [0, 0],
        [7, -17],
        [62, -92],
        [76, -82],
        [21, -7],
      ],
      { color: p.inks.accent, alpha: 0.95 },
    );
    p.line(
      [
        [7, -17],
        [21, -7],
      ],
      2,
    );
    p.dot(0, 0, 3);
  });
};

/** Lines of a program, each with its indent, written one after the other. */
function program(p: Pen, x: number, y: number, w: number, k: number, lines = 9) {
  const indents = [0, 1, 1, 2, 2, 1, 0, 1, 2, 0];
  for (let i = 0; i < lines; i++) {
    const own = Math.min(1, Math.max(0, k * lines - i));
    if (own <= 0) break;
    p.words(x, y + i * 24, 14, 1, { alpha: 0.25, seed: 1 });
    const from = x + 32 + indents[i]! * 24;
    const first = 26 + chance(i + 3) * 26;
    p.box(from, y + i * 24, Math.min(first, own * 200), 6, 3, { color: p.inks.accent });
    if (own > 0.3)
      p.words(from + first + 9, y + i * 24, (w - 150) * (0.4 + chance(i) * 0.6), 1, {
        k: (own - 0.3) / 0.7,
        seed: i + 50,
        alpha: 0.65,
      });
  }
}

const code: Draw = (p, t) => {
  const at = loop(t, 6);
  const run = during(at, 3.3, 3.6);
  p.window(W.x, W.y, W.w, W.h, (w, h) => {
    program(p, 22, 24, w, at / 3.2);
    if (run <= 0) return;
    const top = mix(h, h - 96, run);
    p.erase(0, top, w, 100);
    p.box(0, top, w, 100, 0, { alpha: 0.1 });
    p.line(
      [
        [0, top],
        [w, top],
      ],
      1.5,
      { alpha: 0.5 },
    );
    p.line(
      [
        [22, top + 22],
        [32, top + 30],
        [22, top + 38],
      ],
      3,
      { color: p.inks.accent },
    );
    p.words(46, top + 28, 300, 3, { k: during(at, 3.8, 5), gap: 20, seed: 70, alpha: 0.85 });
    p.tick(w - 46, top + 48, 28, during(at, 5, 5.4));
  });
};

const workshop: Draw = (p, t) => {
  const at = loop(t, 6);
  p.window(W.x, W.y, W.w, W.h, (w) => {
    for (let i = 0; i < 6; i++) {
      const k = during(at, i * 0.55, 0.45 + i * 0.55);
      const y = 26 + i * 30;
      p.line(
        [
          [22, y - 6],
          [30, y],
          [22, y + 6],
        ],
        2.6,
        { color: p.inks.accent, alpha: k },
      );
      p.words(44, y - 2.5, 260, 1, { k, seed: i * 9 + 4, alpha: 0.85 });
    }
    p.box(22, 226, w - 44, 14, 7, { alpha: 0.16 });
    p.box(22, 226, Math.max(14, (w - 44) * during(at, 3.2, 5.4)), 14, 7, { color: p.inks.accent });
  });
  gear(p, 486, 110, 46, t * 0.9);
  gear(p, 542, 168, 30, -t * 1.38 + 0.2);
};

function gear(p: Pen, x: number, y: number, r: number, turn: number) {
  const teeth = Math.round(r / 5);
  p.with({ at: [x, y], turn }, () => {
    const edge = Array.from({ length: teeth * 4 }, (_, i): [number, number] => {
      const a = (i / (teeth * 4)) * TAU;
      const d = i % 4 < 2 ? r : r * 0.79;
      return [Math.cos(a) * d, Math.sin(a) * d];
    });
    p.c.save();
    p.c.globalCompositeOperation = "destination-out";
    p.shape(edge);
    p.c.restore();
    p.shape(edge, { alpha: 0.25 });
    p.shape(edge, { line: 2.4 });
    p.dot(0, 0, r * 0.34, { line: 2.4, color: p.inks.accent });
  });
}

/** A landscape that comes out of grains of light, or the picture that was made. */
const image: Draw = (p, t, seen) => {
  const at = loop(t, 6);
  const [x, y, w, h] = [CX - 200, 42, 400, 300];
  p.erase(x, y, w, h, 12);
  p.box(x, y, w, h, 12, { color: p.inks.pane });
  p.c.save();
  p.c.beginPath();
  p.c.roundRect(x, y, w, h, 12);
  p.c.clip();
  if (seen.picture) {
    const k = Math.max(w / seen.ratio / h, 1);
    p.c.drawImage(seen.picture, x, y - (h * k - h) / 2, h * k * seen.ratio, h * k);
  } else {
    const k = during(at, 0.4, 3.6);
    p.dot(x + 300, y + mix(190, 82, k), 34, { color: p.inks.accent, alpha: k });
    p.shape(
      [
        [x, y + 250],
        [x + 110, y + 120],
        [x + 175, y + 190],
        [x + 250, y + 104],
        [x + 400, y + 260],
        [x + 400, y + 300],
        [x, y + 300],
      ],
      { alpha: 0.5 * k },
    );
    p.shape(
      [
        [x, y + 280],
        [x + 150, y + 200],
        [x + 280, y + 262],
        [x + 400, y + 214],
        [x + 400, y + 300],
        [x, y + 300],
      ],
      { alpha: 0.85 * k },
    );
    for (let i = 0; i < 260; i++) {
      const on = chance(i + Math.floor(t * 12)) * (1 - k);
      p.box(x + chance(i) * w, y + chance(i + 999) * h, 7, 7, 1, { alpha: on });
    }
  }
  p.c.restore();
  p.box(x, y, w, h, 12, { line: 2, alpha: 0.85 });
  // A brush of light passes.
  const sweep = x + w * ((t * 0.4) % 1);
  p.box(sweep, y - 8, 3, h + 16, 1.5, { color: p.inks.accent, alpha: 0.8 });
  spark(p, x + w - 6, y + 4, 20 + bob(t, 4, 3));
  spark(p, x + 6, y + h - 8, 13 + bob(t + 1, 3, 3));
};

function spark(p: Pen, x: number, y: number, r: number) {
  const s = r * 0.24;
  p.shape(
    [
      [x, y - r],
      [x + s, y - s],
      [x + r, y],
      [x + s, y + s],
      [x, y + r],
      [x - s, y + s],
      [x - r, y],
      [x - s, y - s],
    ],
    { color: p.inks.accent },
  );
}

const video: Draw = (p, t, seen) => {
  const [x, y, w, h] = [CX - 200, 36, 400, 236];
  p.erase(x, y, w, h, 14);
  p.box(x, y, w, h, 14, { color: p.inks.pane });
  p.c.save();
  p.c.beginPath();
  p.c.roundRect(x, y, w, h, 14);
  p.c.clip();
  if (seen.picture) p.c.drawImage(seen.picture, x, y, w, h);
  else {
    // A ball that bounces over hills that go by.
    for (let i = -1; i < 4; i++) {
      const at = x + i * 160 - ((t * 60) % 160);
      p.shape(
        [
          [at, y + h],
          [at + 80, y + 150],
          [at + 160, y + h],
        ],
        { alpha: 0.35 },
      );
    }
    p.dot(CX, y + 184 - Math.abs(Math.sin(t * 3)) * 96, 22, { color: p.inks.accent });
  }
  p.c.restore();
  p.box(x, y, w, h, 14, { line: 2.2, alpha: 0.85 });
  // The film goes by under it.
  p.box(40, 296, 560, 66, 8, { alpha: 0.1 });
  for (let i = 0; i < 10; i++) {
    const at = 40 + ((((i * 62 - t * 42) % 620) + 620) % 620) - 30;
    const edge = Math.min(1, Math.max(0, Math.min(at - 34, 560 - at) / 40));
    p.box(at, 308, 52, 42, 4, { line: 1.6, alpha: 0.75 * edge });
    for (const d of [6, 23, 40])
      for (const top of [300, 354]) p.box(at + d, top, 7, 4, 1, { alpha: 0.6 * edge });
  }
  p.box(CX - 1.5, 288, 3, 82, 1.5, { color: p.inks.accent });
};

const sound: Draw = (p, t) => {
  for (let i = 0; i < 45; i++) {
    const near = 1 - Math.abs(i - 22) / 26;
    const loud = Math.abs(Math.sin(t * 3.1 + i * 0.55) * 0.6 + Math.sin(t * 5.3 + i * 0.23) * 0.4);
    const h = 10 + 210 * near * near * (0.15 + 0.85 * loud);
    p.box(56 + i * 12, CY - h / 2, 6, h, 3, {
      color: Math.abs(i - 22) < 8 ? p.inks.accent : undefined,
      alpha: 0.35 + 0.65 * near,
    });
  }
  for (let i = 0; i < 4; i++) {
    const k = (t * 0.22 + i / 4) % 1;
    p.with(
      {
        at: [mix(110, 560, k), 110 - Math.sin(k * Math.PI) * 60],
        alpha: Math.sin(k * Math.PI),
        turn: bob(t + i, 0.2, 2),
      },
      () => {
        p.dot(0, 20, 9);
        p.line(
          [
            [8, 20],
            [8, -18],
            [26, -12],
          ],
          4,
        );
      },
    );
  }
};

function envelope(p: Pen, w: number, h: number, open = 0) {
  const [x, y] = [-w / 2, -h / 2];
  p.erase(x, y, w, h, 10);
  p.box(x, y, w, h, 10, { color: p.inks.pane });
  p.box(x, y, w, h, 10, { line: 2.6 });
  p.line(
    [
      [x + 6, y + 8],
      [0, mix(h * 0.12, -h * 0.95, open)],
      [x + w - 6, y + 8],
    ],
    2.6,
    { color: p.inks.accent },
  );
}

const mail: Draw = (p, t) => {
  const at = loop(t, 5.5);
  for (const i of [2, 1])
    p.with({ at: [CX + i * 56, CY - i * 40 + 20], alpha: 0.6 - i * 0.16, scale: 0.86 }, () =>
      envelope(p, 280, 180),
    );
  const open = during(at, 0.6, 1.3) - during(at, 4.6, 5.2);
  const up = during(at, 1.2, 2.2) - during(at, 4, 4.7);
  p.with({ at: [CX - 40, CY + 56] }, () => {
    if (up > 0) {
      p.document(-112, mix(-70, -216, up), 224, 180, { k: during(at, 1.8, 3.4), seed: 14 });
      p.erase(-150, -6, 300, 110, 0);
    }
    envelope(p, 290, 188, open);
  });
};

const send: Draw = (p, t) => {
  const at = loop(t, 3.6);
  const k = during(at, 0.5, 2.6);
  const [x, y] = [mix(150, 520, k), mix(270, 96, k) + Math.sin(k * 7) * 14];
  for (let i = 1; i < 26; i++) {
    const b = Math.max(0, k - i * 0.026);
    p.dot(mix(150, 520, b), mix(270, 96, b) + Math.sin(b * 7) * 14, 2.6 - i * 0.07, {
      alpha: (1 - i / 26) * (k > 0.02 ? 1 : 0),
      color: p.inks.accent,
    });
  }
  p.with({ at: [x, y], turn: -0.32 + Math.cos(k * 7) * 0.16, scale: 1 - during(at, 2.6, 3.2) }, () => {
    p.shape([
      [58, -40],
      [-58, -4],
      [-16, 10],
    ]);
    p.shape(
      [
        [58, -40],
        [-16, 10],
        [-8, 46],
        [10, 18],
      ],
      { alpha: 0.6 },
    );
    p.shape(
      [
        [58, -40],
        [4, 16],
        [30, 34],
      ],
      { color: p.inks.accent },
    );
  });
  for (const d of [0, 0.2]) {
    const r = during(at, 2.6 + d, 3.5);
    if (r > 0) p.dot(520, 96, 60 * r, { line: 2.4, alpha: 1 - r, color: p.inks.accent });
  }
};

/** The days it chooses, one after the other. */
const DAYS = [16, 11, 27, 20, 8, 31] as const;

const calendar: Draw = (p, t) => {
  const at = loop(t, 5);
  const round = Math.floor(t / 5);
  const dayOf = (n: number) => DAYS[n % DAYS.length]!;
  const [x, y, w, h] = [CX - 190, 46, 380, 310];
  p.erase(x, y, w, h, 14);
  p.box(x, y, w, h, 14, { color: p.inks.pane });
  p.box(x, y, w, h, 14, { line: 2, alpha: 0.85 });
  p.box(x, y, w, 50, 14, { alpha: 0.2 });
  p.words(x + 24, y + 22, 130, 1, { seed: 3, alpha: 1 });
  for (const d of [90, 290]) p.box(x + d - 4, y - 14, 8, 28, 4);
  const chosen = dayOf(round);
  const place = (i: number) => [x + 38 + (i % 7) * 50.5, y + 82 + Math.floor(i / 7) * 48] as const;
  for (let i = 0; i < 35; i++) {
    const [cx, cy] = place(i);
    p.box(cx - 5, cy - 3, 10, 6, 3, { alpha: i < 3 ? 0.18 : 0.5 });
    if ([5, 9, 23, 24].includes(i)) p.dot(cx, cy + 14, 3.4, { alpha: 0.8 });
    if (i === chosen) {
      const left = 1 - during(at, 4.5, 4.95);
      const k = during(at, 1.6, 2.2) * left;
      p.box(cx - 21 * k, cy - 18 * k, 42 * k, 40 * k, 9, { color: p.inks.accent });
      p.tick(cx, cy + 2, 20, during(at, 2.3, 2.8) * left, { color: p.inks.ink });
    }
  }
  const [tx, ty] = place(chosen);
  // From the day it chose before.
  const [fx, fy] = round === 0 ? [514, 324] : place(dayOf(round - 1));
  const k = during(at, 0.4, 1.4);
  p.pointer(
    mix(fx + 6, tx + 6, k) + bob(t, 2, 1.1),
    mix(fy + 6, ty + 6, k) + bob(t, 2.5),
    at > 1.4 && at < 2.3 ? (at - 1.4) / 0.9 : 0,
  );
};

const tasks: Draw = (p, t) => {
  const at = loop(t, 5.4);
  for (let i = 0; i < 5; i++) {
    const [y, came] = [48 + i * 64, during(at, i * 0.14, 0.5 + i * 0.14)];
    const k = during(at, 1.1 + i * 0.7, 1.5 + i * 0.7);
    p.with({ at: [(1 - came) * 60, 0], alpha: came }, () => {
      p.box(120, y, 400, 50, 13, { color: p.inks.pane });
      p.box(120, y, 400, 50, 13, { line: 1.6, alpha: 0.6 });
      p.box(138, y + 12, 26, 26, 8, { line: 2.2, alpha: 0.9, color: k > 0 ? p.inks.accent : undefined });
      p.tick(151, y + 26, 20, k);
      p.words(184, y + 22, 290, 1, { seed: i * 4 + 2, alpha: 0.9 - 0.5 * k });
      p.line(
        [
          [182, y + 25],
          [420, y + 25],
        ],
        2,
        { upTo: k, alpha: 0.7 },
      );
    });
  }
};

/** Rows that come one after the other, and a state that changes in two of them. */
const table: Draw = (p, t) => {
  const at = loop(t, 5.6);
  const widths = [170, 130, 110];
  p.box(100, 44, 440, 318, 16, { color: p.inks.pane });
  p.box(100, 44, 440, 318, 16, { line: 1.8, alpha: 0.7 });
  for (let row = 0; row < 6; row++) {
    const y = 44 + row * 53;
    const came = row === 0 ? 1 : during(at, 0.2 + row * 0.42, 0.6 + row * 0.42);
    if (row > 0)
      p.line(
        [
          [100, y],
          [540, y],
        ],
        1.4,
        { alpha: 0.4 },
      );
    p.with({ at: [(1 - came) * 30, 0], alpha: came }, () => {
      let x = 120;
      widths.forEach((width, column) => {
        if (row === 0) p.box(x, y + 20, width * 0.55, 13, 6, { alpha: 0.95 });
        else if (column === 1) {
          const done = row === 3 ? during(at, 3.2, 3.7) : row === 4 ? during(at, 4.5, 5) : row % 2;
          p.box(x, y + 15, 92, 24, 12, {
            alpha: 0.25 + 0.3 * done,
            color: done > 0 ? p.inks.accent : undefined,
          });
          p.tick(x + 46, y + 27, 13, done);
        } else p.words(x, y + 23, width * 0.75, 1, { seed: row * 7 + column, alpha: 0.75 });
        x += width;
      });
    });
  }
  for (const x of [278, 408])
    p.line(
      [
        [x, 44],
        [x, 362],
      ],
      1.4,
      { alpha: 0.4 },
    );
};

const reminder: Draw = (p, t) => {
  const at = loop(t, 4);
  const rings = at > 2.2 && at < 3.6;
  p.with({ at: [CX, CY + 10], turn: rings ? Math.sin(t * 40) * 0.05 : 0 }, () => {
    for (const s of [-1, 1]) {
      p.arc(
        s * 78,
        -108,
        34,
        s > 0 ? -2.4 : Math.PI - 0.9 - 0.95,
        s > 0 ? 0.75 : Math.PI + 2.4 - 2.1 + 0.95,
        11,
        { alpha: 0.9 },
      );
      p.line(
        [
          [s * 74, 92],
          [s * 100, 130],
        ],
        10,
        { alpha: 0.9 },
      );
    }
    p.erase(-118, -118, 236, 236, 118);
    p.dot(0, 0, 118, { color: p.inks.pane });
    p.dot(0, 0, 118, { line: 6 });
    for (let i = 0; i < 12; i++) {
      const a = (i / 12) * TAU;
      p.line(
        [
          [Math.sin(a) * 98, -Math.cos(a) * 98],
          [Math.sin(a) * (i % 3 ? 90 : 82), -Math.cos(a) * (i % 3 ? 90 : 82)],
        ],
        4,
        { alpha: 0.7 },
      );
    }
    const m = mix(-2.4, 0, during(at, 0.2, 2.2));
    p.line(
      [
        [0, 0],
        [Math.sin(m) * 76, -Math.cos(m) * 76],
      ],
      6,
      { color: p.inks.accent },
    );
    p.line(
      [
        [0, 0],
        [Math.sin(2.1 + m / 12) * 50, -Math.cos(2.1 + m / 12) * 50],
      ],
      8,
    );
    p.dot(0, 0, 8);
  });
  if (rings)
    for (const s of [-1, 1])
      for (const r of [160, 184])
        p.arc(CX, CY, r, s > 0 ? -0.35 : Math.PI - 0.35, s > 0 ? 0.35 : Math.PI + 0.35, 5, {
          color: p.inks.accent,
          alpha: 0.5 + 0.5 * Math.sin(t * 20),
        });
};

/** Points tied together, that light up from one to the next. */
const memory: Draw = (p, t) => {
  const points = Array.from({ length: 22 }, (_, i): [number, number] => {
    const a = i * 2.4;
    const r = 26 + 32 * Math.sqrt(i + 1);
    return [CX + Math.cos(a) * r * 1.55 + bob(t + i, 4), CY + Math.sin(a) * r + bob(t + i * 2, 4, 1.2)];
  });
  const wave = (t * 0.45) % 1.3;
  const lit = (i: number) => Math.max(0, 1 - Math.abs(i / 22 - wave) * 6);
  points.forEach((a, i) => {
    for (const j of [i + 1, i + 3, i + 5])
      if (points[j])
        p.line([a, points[j]!], 1.4 + lit(i), {
          alpha: 0.22 + 0.7 * lit(i),
          color: lit(i) > 0.2 ? p.inks.accent : undefined,
        });
  });
  points.forEach(([x, y], i) => {
    const l = lit(i);
    p.dot(x, y, 10 + l * 12, { alpha: 0.12 + 0.25 * l, color: p.inks.accent });
    p.dot(x, y, 5 + chance(i) * 4 + l * 3, { color: l > 0.3 ? p.inks.accent : undefined });
  });
};

const talks: Draw = (p, t) => {
  const at = loop(t, 5);
  for (let i = 0; i < 4; i++) {
    const mine = i % 2 === 1;
    const k = during(at, i * 0.4, 0.5 + i * 0.4);
    const w = 220 + chance(i + 2) * 70;
    const [x, y] = [mine ? 540 - w : 100, 34 + i * 84];
    const on = Math.floor(at - 2) === i;
    p.with({ alpha: k, at: [0, (1 - k) * 20] }, () => {
      p.box(x, y, w, 62, 20, { color: p.inks.pane });
      p.box(x, y, w, 62, 20, {
        line: on ? 3 : 1.8,
        color: on || mine ? p.inks.accent : undefined,
        alpha: on ? 1 : 0.7,
      });
      p.words(x + 22, y + 20, w - 44, 2, { seed: i + 60, alpha: on ? 1 : 0.6 });
    });
  }
  if (at > 2)
    p.lens(mix(150, 470, 0.5 + 0.5 * Math.sin(at * 1.9)), mix(60, 330, (at - 2) / 3), 28, {
      color: p.inks.accent,
    });
};

const vault: Draw = (p, t) => {
  const at = loop(t, 4.6);
  const open = during(at, 1.6, 2.2) - during(at, 3.7, 4.2);
  p.with({ at: [CX, CY + 40] }, () => {
    p.with({ at: [0, -56 - open * 26] }, () => {
      p.arc(0, -20, 54, Math.PI, TAU, 16);
      p.line(
        [
          [-54, -20],
          [-54, 30],
        ],
        16,
      );
      p.line(
        [
          [54, -20],
          [54, 30 - open * 30],
        ],
        16,
      );
    });
    p.erase(-96, -56, 192, 160, 22);
    p.box(-96, -56, 192, 160, 22, { color: p.inks.pane });
    p.box(-96, -56, 192, 160, 22, { line: 4 });
    p.with({ turn: mix(0, 1.57, during(at, 1, 1.6)) - 1.57 * during(at, 4.1, 4.5), at: [0, 18] }, () => {
      p.dot(0, -8, 18, { color: p.inks.accent });
      p.shape(
        [
          [-8, 2],
          [8, 2],
          [12, 40],
          [-12, 40],
        ],
        { color: p.inks.accent },
      );
    });
  });
  // Never a value: dots.
  for (let i = 0; i < 8; i++)
    p.dot(CX - 84 + i * 24, 372, 6, { alpha: 0.35 + 0.65 * during(at, 2 + i * 0.12, 2.2 + i * 0.12) });
};

const card: Draw = (p, t) => {
  const turn = Math.cos(t * 0.9) * 0.24;
  p.with({ at: [CX, CY], turn }, () => {
    p.box(-190, -118, 380, 236, 24, { color: p.inks.pane });
    p.box(-190, -118, 380, 236, 24, { line: 3 });
    p.box(-158, -56, 58, 44, 8, { color: p.inks.accent });
    p.line(
      [
        [-158, -34],
        [-100, -34],
      ],
      1.5,
    );
    for (const r of [14, 24, 34]) p.arc(-74, -34, r, -0.6, 0.6, 4, { alpha: 0.7 });
    for (let g = 0; g < 4; g++)
      for (let i = 0; i < 4; i++) p.dot(-150 + g * 82 + i * 14, 30, 4.4, { alpha: 0.75 });
    p.words(-158, 76, 140, 1, { alpha: 0.8, seed: 8 });
    p.dot(132, 78, 22, { alpha: 0.5 });
    p.dot(156, 78, 22, { color: p.inks.accent, alpha: 0.75 });
    const shine = ((t * 0.5) % 1.6) * 480 - 260;
    p.c.beginPath();
    p.c.roundRect(-190, -118, 380, 236, 24);
    p.c.clip();
    p.shape(
      [
        [shine, -120],
        [shine + 46, -120],
        [shine - 34, 120],
        [shine - 80, 120],
      ],
      { alpha: 0.18 },
    );
  });
};

/** Branches that leave and come back, with a commit at each point. */
const github: Draw = (p, t) => {
  const at = loop(t, 6);
  const k = at / 4.4;
  const main: [number, number][] = [
    [70, 250],
    [570, 250],
  ];
  p.line(main, 5, { upTo: k, alpha: 0.85 });
  p.line(
    [
      [150, 250],
      [205, 160],
      [360, 160],
      [425, 250],
    ],
    5,
    { upTo: (k - 0.18) * 1.7, color: p.inks.accent },
  );
  p.line(
    [
      [260, 250],
      [305, 322],
      [450, 322],
    ],
    4,
    { upTo: (k - 0.4) * 2.2, alpha: 0.6 },
  );
  const commits: [number, number, number, boolean][] = [
    [90, 250, 0.05, false],
    [150, 250, 0.16, false],
    [222, 160, 0.34, true],
    [290, 160, 0.48, true],
    [260, 250, 0.4, false],
    [350, 160, 0.6, true],
    [340, 322, 0.62, false],
    [425, 250, 0.76, true],
    [430, 322, 0.8, false],
    [520, 250, 0.92, false],
  ];
  for (const [x, y, when, on] of commits) {
    const r = 13 * during(k, when, when + 0.08);
    p.c.save();
    p.c.globalCompositeOperation = "destination-out";
    p.dot(x, y, r);
    p.c.restore();
    p.dot(x, y, r, { line: 4, color: on ? p.inks.accent : undefined });
  }
  p.with({ at: [CX, 76], alpha: during(at, 4.3, 4.8) }, () => {
    p.box(-120, -24, 240, 48, 24, { line: 2.4, color: p.inks.accent });
    p.tick(-88, 0, 22, during(at, 4.5, 5));
    p.words(-58, -3, 140, 1, { seed: 6, alpha: 1 });
  });
};

/** The tiles of a page: each takes its place, then the last one comes among them. */
const TILES = [
  [0, 0, 2, 1],
  [2, 0, 1, 2],
  [0, 1, 1, 1],
  [3, 0, 1, 1],
  [1, 1, 1, 1],
  [3, 1, 1, 1],
] as const;
const pages: Draw = (p, t) => {
  const at = loop(t, 5.5);
  const [w, h, gap] = [112, 140, 14];
  TILES.forEach(([col, row, wide, tall], i) => {
    const last = i === TILES.length - 1;
    const from = last ? 1.9 : i * 0.14;
    const k = during(at, from, from + 0.7);
    if (k <= 0) return;
    const [tw, th] = [wide * w + (wide - 1) * gap, tall * h + (tall - 1) * gap];
    const x = W.x + 3 + col * (w + gap) + (1 - k) * (last ? 90 : 0);
    const y = W.y + 17 + row * (h + gap) + (1 - k) * 40;
    p.box(x, y, tw, th, 14, { color: last ? p.inks.accent : p.inks.pane, alpha: k * (last ? 0.35 : 1) });
    p.box(x, y, tw, th, 14, { line: 2, alpha: 0.8 * k });
    p.box(x + 14, y + 14, 44, 7, 3.5, { color: p.inks.accent, alpha: k });
    if (i === 0)
      for (let b = 0; b < 9; b++) {
        const up =
          (22 + 52 * chance(b * 7 + 3) + bob(t + b, 5, 2.2)) * during(at, 0.7 + b * 0.06, 1.4 + b * 0.06);
        p.box(x + 16 + b * 23, y + th - 16 - up, 14, up, 4, { alpha: 0.7 * k });
      }
    else if (i === 3)
      p.arc(x + tw / 2, y + 82, 32, -1.57, -1.57 + TAU * 0.72 * during(at, 0.9, 2), 6, { alpha: k });
    else p.words(x + 14, y + 38, tw - 28, tall === 2 ? 9 : 4, { alpha: 0.7 * k, seed: i + 2 });
  });
};

const apps: Draw = (p, t) => {
  const at = loop(t, 5);
  for (let i = 0; i < 12; i++) {
    const [x, y] = [CX - 186 + (i % 4) * 100, 34 + Math.floor(i / 3.999) * 116];
    const k = during(at, i * 0.07, 0.5 + i * 0.07);
    const fresh = i === 6;
    const up = fresh ? during(at, 1.6, 2.2) : 1;
    p.with({ at: [x + 36, y + 36], scale: k * (fresh ? mix(0.4, 1, up) : 1) }, () => {
      p.box(-36, -36, 72, 72, 20, {
        color: fresh ? p.inks.accent : undefined,
        alpha: fresh ? 0.85 * up + 0.1 : 0.16,
      });
      p.box(-36, -36, 72, 72, 20, { line: 2, alpha: 0.8 });
      if (i % 4 === 0) p.dot(0, 0, 15, { line: 4 });
      else if (i % 4 === 1) p.box(-14, -14, 28, 28, 6, { line: 4 });
      else if (i % 4 === 2) spark(p, 0, 0, 20);
      else
        p.line(
          [
            [-15, 10],
            [-4, -8],
            [5, 4],
            [16, -12],
          ],
          4,
        );
      if (fresh && at > 2.2) {
        p.arc(0, 0, 50, -1.57, -1.57 + TAU * during(at, 2.2, 3.8), 4, { color: p.inks.accent });
        p.tick(30, -30, 20, during(at, 3.9, 4.3));
      }
    });
  }
};

/** Boxes in a chain, that a spark goes through again and again. */
const automation: Draw = (p, t) => {
  const boxes: [number, number][] = [
    [120, 120],
    [320, 120],
    [520, 120],
    [520, 290],
    [320, 290],
    [120, 290],
  ];
  const k = (t * 0.17) % 1;
  const way = [...boxes, boxes[0]!];
  p.line(way, 3, { alpha: 0.4 });
  const now = k * 6;
  boxes.forEach(([x, y], i) => {
    const on = Math.max(0, 1 - Math.abs(((now - i + 9) % 6) - 3) * 1.6);
    p.erase(x - 48, y - 36, 96, 72, 16);
    p.box(x - 48, y - 36, 96, 72, 16, {
      color: on > 0.1 ? p.inks.accent : p.inks.pane,
      alpha: on > 0.1 ? 0.2 + 0.5 * on : 1,
    });
    p.box(x - 48, y - 36, 96, 72, 16, { line: 2 + on * 2, color: on > 0.4 ? p.inks.accent : undefined });
    if (i === 0) {
      p.dot(x, y, 18, { line: 3 });
      p.line(
        [
          [x, y - 10],
          [x, y],
          [x + 8, y + 4],
        ],
        3,
      );
    } else if (i === 1) p.lens(x - 3, y - 3, 13);
    else if (i === 2) gear(p, x, y, 21, t);
    else if (i === 3) p.words(x - 26, y - 14, 54, 3, { gap: 12, alpha: 0.9, seed: 4 });
    else if (i === 4) p.with({ at: [x, y], scale: 0.2 }, () => envelope(p, 250, 170));
    else p.tick(x, y, 32);
  });
  const i = Math.min(5, Math.floor(now));
  const [a, b] = [way[i]!, way[i + 1]!];
  p.dot(mix(a[0], b[0], now - i), mix(a[1], b[1], now - i), 9, { color: p.inks.accent });
};

/** A network that learns, and its error that goes down. */
const training: Draw = (p, t) => {
  const layers = [4, 6, 6, 3];
  const at = (l: number, i: number): [number, number] => [70 + l * 88, 200 + (i - (layers[l]! - 1) / 2) * 46];
  const wave = (t * 1.1) % 4;
  layers.forEach((n, l) => {
    for (let i = 0; i < n; i++)
      if (l < 3)
        for (let j = 0; j < layers[l + 1]!; j++) {
          const on =
            Math.max(0, 1 - Math.abs(wave - l - 0.5) * 1.6) *
            chance(l * 40 + i * 7 + j + Math.floor(t * 1.1));
          p.line([at(l, i), at(l + 1, j)], 1 + on * 1.6, {
            alpha: 0.14 + on * 0.8,
            color: on > 0.3 ? p.inks.accent : undefined,
          });
        }
  });
  layers.forEach((n, l) => {
    for (let i = 0; i < n; i++) {
      const on = Math.max(0, 1 - Math.abs(wave - l) * 1.7);
      p.dot(...at(l, i), 10 + on * 3, { color: on > 0.3 ? p.inks.accent : undefined });
    }
  });
  p.line(
    [
      [390, 90],
      [390, 310],
      [600, 310],
    ],
    3,
    { alpha: 0.6 },
  );
  const down = Array.from({ length: 40 }, (_, i): [number, number] => [
    396 + i * 5,
    104 + 190 * (1 - Math.exp(-i / 10)) + (chance(i) - 0.5) * 22 * Math.exp(-i / 16),
  ]);
  p.line(down, 4, { upTo: during(loop(t, 6), 0.2, 4.8), color: p.inks.accent });
};

/** An arm that takes a cube from one place to another. */
const robot: Draw = (p, t) => {
  const at = loop(t, 6);
  const go = during(at, 1.4, 3) - during(at, 4.6, 5.8);
  const down = during(at, 0.4, 1) - during(at, 1.2, 1.6) + during(at, 3, 3.5) - during(at, 3.8, 4.2);
  const held = at > 1.05 && at < 3.55;
  const reach: [number, number] = [mix(470, 190, go), mix(200, 282, down)];
  const base: [number, number] = [330, 330];
  const [dx, dy] = [reach[0] - base[0], reach[1] - base[1]];
  const d = Math.min(268, Math.hypot(dx, dy));
  const [a, b] = [150, 122];
  const up = Math.acos(Math.min(1, Math.max(-1, (a * a + d * d - b * b) / (2 * a * d))));
  const angle = Math.atan2(dy, dx) + (dx > 0 ? -up : up);
  const elbow: [number, number] = [base[0] + Math.cos(angle) * a, base[1] + Math.sin(angle) * a];
  p.line(
    [
      [60, 344],
      [580, 344],
    ],
    3,
    { alpha: 0.5 },
  );
  p.box(base[0] - 48, 322, 96, 22, 8, { alpha: 0.8 });
  p.line([base, elbow, reach], 20, { alpha: 0.35 });
  p.line([base, elbow, reach], 3);
  for (const j of [base, elbow]) p.dot(...j, 14, { color: p.inks.accent });
  const grip = held ? 15 : 22;
  for (const s of [-1, 1])
    p.line(
      [
        [reach[0], reach[1]],
        [reach[0] + s * grip, reach[1] + 12],
        [reach[0] + s * grip, reach[1] + 34],
      ],
      5,
    );
  const cube: [number, number] = held ? [reach[0], reach[1] + 36] : at <= 1.05 ? [470, 318] : [190, 318];
  p.box(cube[0] - 13, cube[1] - 1, 26, 26, 4, { color: p.inks.accent });
  p.box(cube[0] - 13, cube[1] - 1, 26, 26, 4, { line: 2 });
};

/** Two ends that talk: what is asked goes one way, what is answered the other. */
const service: Draw = (p, t) => {
  p.with({ at: [130, CY] }, () => {
    p.dot(0, 0, 58, { color: p.inks.pane });
    p.dot(0, 0, 58, { line: 3.5 });
    p.dot(0, 0, 26, { color: p.inks.accent, alpha: 0.8 + 0.2 * Math.sin(t * 3) });
  });
  for (const i of [0, 1, 2]) {
    p.box(448, 106 + i * 66, 132, 54, 12, { color: p.inks.pane });
    p.box(448, 106 + i * 66, 132, 54, 12, { line: 2.6 });
    p.dot(470, 133 + i * 66, 5, { color: Math.sin(t * 5 + i * 2) > 0 ? p.inks.accent : undefined });
    p.words(490, 130 + i * 66, 74, 1, { seed: i + 2, alpha: 0.7 });
  }
  for (const [y, way] of [
    [164, 1],
    [236, -1],
  ] as const) {
    p.line(
      [
        [200, y],
        [436, y],
      ],
      2,
      { alpha: 0.25 },
    );
    for (let i = 0; i < 4; i++) {
      const k = (t * 0.5 + i / 4) % 1;
      const x = mix(204, 432, way > 0 ? k : 1 - k);
      p.box(x - 11, y - 5, 22, 10, 5, {
        alpha: Math.sin(k * Math.PI),
        color: way > 0 ? p.inks.accent : undefined,
      });
    }
  }
};

const settings: Draw = (p, t) => {
  const at = loop(t, 5);
  p.window(W.x, W.y, W.w, W.h, (w) => {
    for (let i = 0; i < 4; i++) {
      const y = 30 + i * 64;
      p.words(26, y + 4, 190, 1, { seed: i + 12, alpha: 0.95 });
      p.words(26, y + 20, 250, 1, { seed: i + 22, alpha: 0.4 });
      if (i % 2 === 0) {
        const on = i === 0 ? during(at, 1.4, 1.8) : during(at, 3.6, 4);
        p.box(w - 92, y, 58, 30, 15, { color: p.inks.accent, alpha: 0.2 + 0.7 * on });
        p.box(w - 92, y, 58, 30, 15, { line: 2, alpha: 0.8 });
        p.dot(mix(w - 77, w - 49, on), y + 15, 10);
      } else {
        const k = i === 1 ? mix(0.25, 0.75, during(at, 2.3, 3.1)) : 0.4;
        p.box(w - 190, y + 12, 156, 6, 3, { alpha: 0.3 });
        p.box(w - 190, y + 12, 156 * k, 6, 3, { color: p.inks.accent });
        p.dot(w - 190 + 156 * k, y + 15, 10);
      }
    }
  });
  const k = [during(at, 0.4, 1.3), during(at, 1.9, 2.3), during(at, 2.3, 3.1), during(at, 3.2, 3.6)];
  let hand: [number, number] = [540, 330];
  const stops: [number, number][] = [
    [508, 122],
    [419, 182],
    [497, 182],
    [508, 250],
  ];
  stops.forEach((s, i) => (hand = [mix(hand[0], s[0], k[i]!), mix(hand[1], s[1], k[i]!)]));
  p.pointer(...hand, at > 1.3 && at < 2 ? (at - 1.3) / 0.7 : at > 3.5 && at < 4.2 ? (at - 3.5) / 0.7 : 0);
};

/** One light that becomes several, each with its own work. */
const helpers: Draw = (p, t) => {
  const at = loop(t, 5);
  for (let i = 0; i < 6; i++) {
    const a = -Math.PI + (i + 0.5) * (Math.PI / 6) + 0;
    const k = during(at, 0.2 + i * 0.12, 1.2 + i * 0.12);
    const [x, y] = [CX + Math.cos(a) * 240 * k, 330 + Math.sin(a) * 236 * k];
    p.line(
      [
        [CX, 330],
        [x, y],
      ],
      2,
      { alpha: 0.4 * k },
    );
    const back = (t * 0.7 + i * 0.17) % 1;
    p.dot(mix(x, CX, back), mix(y, 330, back), 4, {
      color: p.inks.accent,
      alpha: k * Math.sin(back * Math.PI),
    });
    p.with({ at: [x, y], scale: k }, () => {
      p.dot(0, 0, 30, { color: p.inks.pane });
      p.dot(0, 0, 30, { line: 2.6 });
      p.busy(0, 0, 18, t + i);
    });
  }
  p.dot(CX, 330, 34 + bob(t, 3, 3), { color: p.inks.accent, alpha: 0.85 });
  p.dot(CX, 330, 48 + bob(t, 4, 3), { line: 2, alpha: 0.5 });
};

/** Something an app brought: a cube of light that turns. */
const generic: Draw = (p, t) => {
  const s = 104;
  const [a, b] = [t * 0.8, 0.5 + 0.2 * Math.sin(t * 0.6)];
  const corner = (x: number, y: number, z: number): [number, number] => {
    const [x1, z1] = [x * Math.cos(a) - z * Math.sin(a), x * Math.sin(a) + z * Math.cos(a)];
    return [CX + x1 * s, CY + (y * Math.cos(b) - z1 * Math.sin(b)) * s];
  };
  const v = [-1, 1].flatMap((x) => [-1, 1].flatMap((y) => [-1, 1].map((z) => [x, y, z] as const)));
  for (const [i, m] of v.entries())
    for (const [j, n] of v.entries())
      if (j > i && m.filter((c, k) => c !== n[k]).length === 1)
        p.line([corner(...m), corner(...n)], 4, { alpha: 0.85 });
  v.forEach((c) => p.dot(...corner(...c), 8, { color: p.inks.accent }));
  p.dot(CX, CY, 24 + bob(t, 5, 3), { color: p.inks.accent, alpha: 0.7 });
  for (let i = 0; i < 8; i++) {
    const o = t * 0.9 + (i / 8) * TAU;
    p.dot(CX + Math.cos(o) * 220, CY + Math.sin(o) * 46, 4 + 2 * Math.sin(o), {
      alpha: 0.5 + 0.4 * Math.sin(o),
    });
  }
};

export const DRAW: Record<Scene, Draw> = {
  search,
  papers,
  read,
  browser,
  act,
  download,
  find,
  write,
  code,
  workshop,
  image,
  video,
  sound,
  mail,
  send,
  calendar,
  tasks,
  table,
  pages,
  reminder,
  memory,
  talks,
  vault,
  card,
  github,
  apps,
  automation,
  training,
  robot,
  service,
  settings,
  helpers,
  generic,
};

/** The moment of a scene that says the most, for a picture that does not move. */
export const STILL: Record<Scene, number> = {
  search: 3.6,
  papers: 3.4,
  read: 2.4,
  browser: 2.2,
  act: 4.2,
  download: 2,
  find: 4.8,
  write: 3.4,
  code: 5.4,
  workshop: 5.2,
  image: 3.9,
  video: 0.4,
  sound: 0.6,
  mail: 3,
  send: 1.7,
  calendar: 3,
  tasks: 3.4,
  pages: 4.2,
  table: 4.4,
  reminder: 2.9,
  memory: 1.2,
  talks: 3.4,
  vault: 3,
  card: 1,
  github: 5.2,
  apps: 4.4,
  automation: 1.6,
  training: 4.8,
  robot: 2.2,
  service: 0.7,
  settings: 3,
  helpers: 2,
  generic: 0.6,
};
