"use client";

import { Button } from "@mantine/core";
import { IconCompass, IconFileImport } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { can } from "@/lib/access";
import { useAgentImports, useMe } from "@/lib/api";
import { useCssSize } from "@/lib/cssSize";
import { useNoTopic } from "@/lib/requests";
import { useUi } from "@/lib/store";

/**
 * Under the greeting of someone who never asked anything: a first conversation, and the way in for who
 * comes from another assistant. Both leave by themselves, with the first request and the first import.
 */
export function FirstWays({ ready, busy, onStart }: { ready: boolean; busy: boolean; onStart: () => void }) {
  const t = useTranslations("presence");
  const role = useMe().data?.role;
  const nothing = useNoTopic(can(role, "ask") || can(role, "write"));
  // An import needs no model: it is offered before one is connected.
  const comes = nothing && can(role, "write");
  const imports = useAgentImports(comes);
  const openSettings = useUi((s) => s.openSettings);
  const menuOpen = useUi((s) => s.menuOpen);
  // The sphere leaves them their room: on a laptop, they were half under the composer.
  const room = useCssSize("--first-ways", "offsetHeight");
  const start = nothing && ready && can(role, "ask");
  const bring = comes && imports.data?.length === 0;
  // The open menu needs the whole circle, and a click that misses one of its places starts nothing here.
  if (menuOpen || (!start && !bring)) return null;
  return (
    <div ref={room} className="first-talk flex flex-wrap justify-center gap-2 px-4 pt-4">
      {start && (
        <Button
          variant="default"
          radius="xl"
          leftSection={<IconCompass size={17} stroke={1.6} aria-hidden="true" />}
          loading={busy}
          onClick={onStart}
        >
          {t("start")}
        </Button>
      )}
      {bring && (
        <Button
          variant="default"
          radius="xl"
          leftSection={<IconFileImport size={17} stroke={1.6} aria-hidden="true" />}
          onClick={() => openSettings("import")}
        >
          {t("fromAnother")}
        </Button>
      )}
    </div>
  );
}
