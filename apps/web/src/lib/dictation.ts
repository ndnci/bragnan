/**
 * Whether the speech recognition of this device can be counted on. Since iOS 27 the one that a page gets on an iPhone or an
 * iPad understands the first dictation, then starts and says nothing, or never starts, until the browser or the app of the
 * home screen is closed: https://bugs.webkit.org/show_bug.cgi?id=321436. Every browser there uses it, Chrome included.
 */
export function recognitionFalters(nav: { userAgent: string; maxTouchPoints?: number }): boolean {
  const { userAgent } = nav;
  // An iPad says that it is a Mac, which has no touch screen.
  const iPad = /\bMacintosh\b/.test(userAgent) && (nav.maxTouchPoints ?? 0) > 1;
  if (!iPad && !/\b(iPhone|iPad|iPod)\b/.test(userAgent)) return false;
  // Safari keeps an old system in its name and gives its own version, which is that of the system.
  const [, version] = /\bVersion\/(\d+)/.exec(userAgent) ?? /\bOS (\d+)_/.exec(userAgent) ?? [];
  return Number(version ?? 0) >= 27;
}
