import { Badge, Kbd } from "@mantine/core";
import { IconArrowDown, IconArrowRight, IconArrowUp } from "@tabler/icons-react";
import type { ReactNode } from "react";

// Sized in em: an icon follows the text around it, whatever its size.
const icon = { size: "1.1em", stroke: 1.8, className: "mx-[0.15em] inline-block align-[-0.18em]" };

/**
 * Tags any message may use, for `t.rich(key, { ...rich, ...values })`:
 * `<arrow></arrow>`, `<up></up>`, `<down></down>`, `<kbd>Esc</kbd>`, `<badge>Beta</badge>`.
 * Catalogs never hold arrow characters (packages/i18n/src/messages.test.ts).
 */
export const rich = {
  arrow: () => <IconArrowRight {...icon} aria-hidden="true" />,
  up: () => <IconArrowUp {...icon} className="inline-block" aria-hidden="true" />,
  down: () => <IconArrowDown {...icon} className="inline-block" aria-hidden="true" />,
  kbd: (children: ReactNode) => <Kbd size="xs">{children}</Kbd>,
  badge: (children: ReactNode) => (
    <Badge component="span" size="xs" variant="light">
      {children}
    </Badge>
  ),
};
