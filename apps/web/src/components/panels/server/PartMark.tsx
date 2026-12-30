import type { Schemas } from "@bragnan/sdk";
import {
  IconAppWindow,
  IconAt,
  IconBrandSignal,
  IconCpu2,
  IconMicrophone,
  IconRouteAltLeft,
  IconServer,
  IconSettingsAutomation,
  IconShieldCheck,
  IconTerminal2,
  type Icon,
} from "@tabler/icons-react";
import { BrandLogo } from "../../BrandLogo";

type Service = Schemas["ServerService"] | Schemas["ServerComponent"];

/** `null`: it has a logo of its own. */
const ICONS: Record<Service, Icon | null> = {
  api: IconServer,
  worker: IconSettingsAutomation,
  web: IconAppWindow,
  antivirus: IconShieldCheck,
  voice: IconMicrophone,
  models: IconCpu2,
  sandbox: IconTerminal2,
  relaynest: IconAt,
  search: null,
  signal: IconBrandSignal,
  tunnels: IconRouteAltLeft,
};

/** What stands for a service of this server, the same wherever it is listed. */
export function PartMark({ of }: { of: Service }) {
  const Glyph = ICONS[of];
  return (
    <span
      aria-hidden="true"
      className="grid size-9 shrink-0 place-items-center rounded-lg border border-line bg-bg text-accent"
    >
      {Glyph ? <Glyph size={20} stroke={1.6} /> : <BrandLogo brand="searxng" size={19} />}
    </span>
  );
}
