"use client";

import { Button } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { useTranslations } from "next-intl";
import { useEffect, useRef } from "react";
import { useCan } from "@/lib/access";
import { useLateWork, useStopWork, type ServerWork } from "@/lib/api";
import { useUi } from "@/lib/store";
import { useSure } from "@/lib/useSure";
import { useKindName } from "./panels/server/words";
import { useNotify } from "./panels/ui";

/** Tells who runs the server, once for each, that something takes far longer than it should (ADR-0124). */
export function LateWork() {
  return useCan("server") ? <Watch /> : null;
}

const MANY = "late-work";
const idOf = (w: ServerWork) => `${MANY}-${w.id}`;

function Watch() {
  const late = useLateWork().data;
  const t = useTranslations("work.told");
  const close = useTranslations("common")("close");
  const name = useKindName();
  const told = useRef(new Set<string>());
  useEffect(() => {
    const fresh = (late ?? []).filter((w) => !told.current.has(idOf(w)));
    for (const w of fresh) told.current.add(idOf(w));
    // When everything waits, one notice says it; a column of them would hide the page.
    if (fresh.length > 2) {
      notifications.show({
        id: MANY,
        color: "yellow",
        autoClose: false,
        closeButtonProps: { "aria-label": close },
        title: t("many", { count: fresh.length }),
        message: <Choices work={null} id={MANY} />,
      });
      return;
    }
    for (const w of fresh) {
      const id = idOf(w);
      notifications.show({
        id,
        color: "yellow",
        autoClose: false,
        closeButtonProps: { "aria-label": close },
        title: w.person
          ? t("titleOf", { what: name(w.kind), person: w.person })
          : t("title", { what: name(w.kind) }),
        message: <Choices work={w} id={id} />,
      });
    }
    // What ended is not late any more: its notice leaves too.
    if (late?.length === 0) notifications.hide(MANY);
    const still = new Set((late ?? []).map(idOf));
    for (const id of told.current) if (!still.has(id)) notifications.hide(id);
  }, [late, t, close, name]);
  return null;
}

/** `work`: the one it is about, `null` for several. */
function Choices({ work, id }: { work: ServerWork | null; id: string }) {
  const t = useTranslations("work");
  const openSettings = useUi((s) => s.openSettings);
  const sure = useSure();
  const stop = useStopWork();
  const notify = useNotify();
  return (
    <>
      <p className="m-0">
        {work ? t(work.state === "waiting" ? "lateWaiting" : "late") : t("told.manyBody")}
      </p>
      <div className="mt-2 flex flex-wrap gap-2">
        <Button
          size="compact-sm"
          variant="light"
          onClick={() => {
            openSettings("work");
            notifications.hide(id);
          }}
        >
          {t("told.see")}
        </Button>
        {work?.can_stop && (
          <Button
            size="compact-sm"
            variant="light"
            color="red"
            loading={stop.isPending}
            onClick={() =>
              void sure("lateWork", {}, () =>
                stop.mutate(work, { onSuccess: () => notifications.hide(id), onError: notify.error }),
              )
            }
          >
            {t("stop")}
          </Button>
        )}
      </div>
    </>
  );
}
