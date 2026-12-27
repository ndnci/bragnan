/**
 * Beats five times a second for a page that is behind another window (ADR-0215): browsers slow down the timers of a
 * page nobody sees, not those of its workers.
 */
setInterval(() => postMessage(0), 200);
