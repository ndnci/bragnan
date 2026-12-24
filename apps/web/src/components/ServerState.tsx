"use client";

import { Button, Loader, Modal } from "@mantine/core";
import { IconRefresh } from "@tabler/icons-react";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "next-intl";
import { useEffect, useRef, useState } from "react";
import { shownOf, useInstanceState, type Maintenance } from "@/lib/instanceState";

const KINDS = ["update", "restart", "reboot"] as const;

const kindOf = (m: Maintenance | null | undefined) => KINDS.find((k) => k === m?.kind) ?? "restart";

/** Something typed that a new page would lose. The message box keeps its own text. */
function writing(): boolean {
  if (document.querySelector("[data-holds-files]")) return true;
  const fields = document.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>(
    "[role=dialog] input:not([type=checkbox], [type=radio]), [role=dialog] textarea, [role=dialog] [contenteditable=true]",
  );
  return [...fields].some((f) => !f.readOnly && (f.value ?? f.textContent ?? "").trim() !== "");
}

/**
 * What the server is about to do, on every screen (ADR-0121): a line while work under way finishes, a window
 * while it is away, and the new version's page as soon as it answers.
 */
export function ServerState() {
  const t = useTranslations("maintenance");
  const qc = useQueryClient();
  const state = useInstanceState().data;
  const shown = state ? shownOf(state) : "nothing";
  const [kept, setKept] = useState(false);
  const wasAway = useRef(false);

  useEffect(() => {
    if (shown === "stopped" || shown === "silent") wasAway.current = true;
    else if (wasAway.current && shown !== "renewed") {
      // The same version is back: what the screens show may have changed meanwhile.
      wasAway.current = false;
      void qc.invalidateQueries({ predicate: (q) => q.queryKey[0] !== "instance-state" });
    }
    if (shown !== "renewed") return;
    let left = false;
    // The page comes from another service than the answer: both have to be there.
    const renew = async () => {
      const page = await fetch(window.location.pathname, { method: "HEAD", cache: "no-store" }).catch(
        () => null,
      );
      if (left || !page?.ok) return;
      if (writing()) setKept(true);
      else window.location.reload();
    };
    void renew();
    const again = setInterval(() => void renew(), 3_000);
    return () => {
      left = true;
      clearInterval(again);
    };
  }, [shown, qc]);

  const kind = kindOf(state?.maintenance);
  const version = state?.maintenance?.version ?? "";
  const line =
    shown === "finishing"
      ? t(`${kind}.soon`, { version })
      : shown === "silent"
        ? t("silent")
        : shown === "renewed" && kept
          ? t("renewed", { version: state?.version ?? "" })
          : null;

  return (
    <>
      {line && (
        // Under the windows, whose title it would hide; below the buttons of the top where they would touch.
        <div
          role="status"
          data-testid="server-state"
          className="fixed inset-x-0 top-[calc(var(--bar-top)+64px)] z-[190] mx-auto flex w-[min(92vw,560px)] items-center gap-3 rounded-2xl border border-line bg-surface px-4 py-3 text-sm shadow-lg xl:top-3"
        >
          {shown === "renewed" ? (
            <IconRefresh size={18} className="shrink-0 text-accent" aria-hidden="true" />
          ) : (
            <Loader size={18} className="shrink-0" aria-hidden="true" />
          )}
          <span className="min-w-0 flex-1">{line}</span>
          {shown === "renewed" && (
            <Button size="xs" onClick={() => window.location.reload()}>
              {t("reload")}
            </Button>
          )}
        </div>
      )}
      <Modal
        opened={shown === "stopped"}
        onClose={() => undefined}
        withCloseButton={false}
        closeOnEscape={false}
        closeOnClickOutside={false}
        centered
        size="sm"
        zIndex={1100}
        aria-labelledby="server-away"
        overlayProps={{ blur: 6 }}
      >
        <div
          className="flex flex-col items-center gap-4 py-4 text-center"
          role="status"
          data-testid="server-away"
          data-autofocus
          tabIndex={-1}
          style={{ outline: "none" }}
        >
          <Loader size={36} aria-hidden="true" />
          <h2 id="server-away" className="m-0 text-lg font-semibold">
            {t(`${kind}.title`, { version })}
          </h2>
          <p className="m-0 text-sm text-muted">{t(`${kind}.away`)}</p>
          <p className="m-0 text-sm text-muted">{t("kept")}</p>
        </div>
      </Modal>
    </>
  );
}
