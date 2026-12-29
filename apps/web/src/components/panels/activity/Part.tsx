import type { ReactNode } from "react";

/** A part under the two columns, over the whole width. */
export function Part({
  title,
  note,
  children,
}: {
  title: string;
  /** Said beside its title: how many there are. */
  note?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section aria-label={title} className="run-part">
      <h4>
        {title}
        {note && <span>{note}</span>}
      </h4>
      {children}
    </section>
  );
}
