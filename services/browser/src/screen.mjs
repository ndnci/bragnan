// @ts-check
// The screen the window of the browser is on (ADR-0151): a virtual one, in memory, that only this container
// sees. Xvfb chooses its number and says it when it is ready.
import { spawn } from "node:child_process";

/** The size of an ordinary screen; the window is smaller. */
export const SCREEN = { width: 1920, height: 1080 };
const PATIENCE = 15_000;

/** Starts the screen; returns its name (`:99`). @returns {Promise<string>} */
export function startScreen() {
  return new Promise((resolve, reject) => {
    const screen = spawn(
      "Xvfb",
      [
        "-displayfd",
        "3",
        "-screen",
        "0",
        `${SCREEN.width}x${SCREEN.height}x24`,
        "-nolisten",
        "tcp",
        "-noreset",
      ],
      { stdio: ["ignore", "ignore", "pipe", "pipe"] },
    );
    let said = "";
    screen.stderr?.on("data", (d) => (said = (said + d).slice(-2000)));
    const late = setTimeout(() => {
      screen.kill();
      reject(new Error(`The screen did not start in time. ${said}`));
    }, PATIENCE);
    screen.on("error", (e) => {
      clearTimeout(late);
      reject(e);
    });
    screen.on("exit", (code) => {
      clearTimeout(late);
      reject(new Error(`The screen stopped (${code}). ${said}`));
    });
    let number = "";
    /** @type {import("node:stream").Readable} */ (screen.stdio[3]).on("data", (d) => {
      number += d;
      if (!number.includes("\n")) return;
      clearTimeout(late);
      resolve(`:${number.trim()}`);
    });
  });
}
