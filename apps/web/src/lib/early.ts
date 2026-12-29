// What a person does on a page that is shown and does not answer yet: the browser is still reading its code. React
// would put back the empty fields that the server wrote, and a form would load the page again. No React here:
// the server writes the script into the page (app/layout.tsx).

const HELD = "bragnanEarly";

type Held = { form: HTMLFormElement | null; hold: (e: Event) => void };
type Holder = Window & { [HELD]?: Held };

/** Runs before the page is drawn: a form that is sent too early waits for the page. */
export const earlyScript = `(function(){var h={form:null,hold:function(e){e.preventDefault();h.form=e.target}};window.${HELD}=h;document.addEventListener("submit",h.hold,true)})()`;

const FIELDS = "input:not([type=checkbox], [type=radio], [type=file], [type=hidden]), textarea";

type Field = HTMLInputElement | HTMLTextAreaElement;

/** Puts `value` in a field as if it had just been typed: React compares with the last value it saw. */
function type(field: Field, value: string) {
  const [start, end] = [field.selectionStart, field.selectionEnd];
  field.value = "";
  // Around React, which watches the property of the element itself.
  const own = field instanceof HTMLTextAreaElement ? HTMLTextAreaElement : HTMLInputElement;
  Object.getOwnPropertyDescriptor(own.prototype, "value")!.set!.call(field, value);
  if (start !== null && document.activeElement === field) field.setSelectionRange(start, end);
  field.dispatchEvent(new Event("input", { bubbles: true }));
}

/**
 * The page answers from now on: gives it what was typed before, then sends the form that waited. To be called
 * while React puts the page in place, before anything draws it again.
 */
export function takeEarly(): void {
  const typed = [...document.querySelectorAll<Field>(FIELDS)]
    .filter((field) => field.value !== field.defaultValue)
    .map((field) => [field, field.value] as const);
  const held = (window as Holder)[HELD];
  if (held) document.removeEventListener("submit", held.hold, true);
  const form = held?.form;
  if (held) held.form = null;
  if (!typed.length && !form) return;
  queueMicrotask(() => {
    for (const [field, value] of typed) if (field.isConnected) type(field, value);
    // Once the page knows what was typed.
    if (form) setTimeout(() => form.isConnected && form.requestSubmit(), 0);
  });
}
