/**
 * When what waits for the person is said again (ADR-0224): the same rule as `crates/notify/src/reminders.rs`,
 * so that the screen says it before it is saved.
 */
export const FIRST_REMINDER = [15, 30, 60, 120, 240];
export const REMINDER_COUNTS = [1, 2, 3, 4];
/** In times the first wait. */
const AFTER = [1, 4, 24, 72];
const LONGEST = 7 * 24 * 60;

/** The minutes after the notification at which it is said again. */
export function reminderTimes(first: number, count: number): number[] {
  return AFTER.slice(0, count).map((times) => Math.min(first * times, LONGEST));
}
