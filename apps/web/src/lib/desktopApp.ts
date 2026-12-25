/**
 * The app for computers around this page, when there is one (ADR-0143). It gives the page a secret, which makes five words
 * understood: they are all that the page can say to it, and each one is a navigation that never happens.
 */
type Word = "heard" | "opens" | "listens" | "paused" | "off";

const secret = () => {
  const given = typeof window === "undefined" ? undefined : (window as { bragnanApp?: unknown }).bragnanApp;
  return typeof given === "string" ? given : null;
};

export const inDesktopApp = () => secret() !== null;

export function tellDesktop(word: Word) {
  const s = secret();
  if (s !== null) window.location.assign(`bragnan://window/${word}?s=${encodeURIComponent(s)}`);
}
