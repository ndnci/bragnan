// How the pages of the app are made.

export type Child = Node | string | null | false;

export function make<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  props: Partial<HTMLElementTagNameMap[K]> & { class?: string } = {},
  ...children: Child[]
): HTMLElementTagNameMap[K] {
  const el = document.createElement(tag);
  const { class: name, ...rest } = props;
  if (name) el.className = name;
  Object.assign(el, rest);
  // Texts are given as text: nothing from outside is ever read as HTML.
  el.append(...children.filter((c): c is Node | string => c !== null && c !== false));
  return el;
}
