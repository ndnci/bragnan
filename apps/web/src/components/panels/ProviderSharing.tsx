"use client";

import { Button, Skeleton, Switch } from "@mantine/core";
import { ApiError, type Schemas } from "@bragnan/sdk";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { Notice } from "@/components/Notice";
import { useProviderSharing, useUpdateProvider } from "@/lib/api";
import { errorMessage, saidHere } from "@/lib/errors";
import { DisabledReason } from "../Explain";
import { FormModal } from "../FormModal";

const BLOCKED = ["memory_search", "private_address", "managed", "built_in"] as const;
const USES = ["by_default", "people", "workspaces", "voice"] as const;

/** Services whose terms keep a plan for its own subscriber. */
const PERSONAL = ["token_pass", "opencode_go"] as const;

const known = (code: string | null | undefined) => BLOCKED.find((b) => b === code);

/**
 * Shares a provider with everyone, or takes it back (administrators). Both are confirmed: one
 * lends the key, the other may leave people without a model, so it says who uses it first.
 */
export function ProviderSharing({
  provider: p,
  notice,
}: {
  provider: Schemas["ProviderDto"];
  /** What the service asks of those who use it (`notice` of its catalog entry). */
  notice?: string | null;
}) {
  const t = useTranslations("settings.models.sharing");
  const tNotice = useTranslations("settings.models.notice");
  const personal = PERSONAL.find((n) => n === notice);
  const tAll = useTranslations();
  const [open, setOpen] = useState(false);
  // What was asked, kept while the modal closes: the provider has already changed by then.
  const [taking, setTaking] = useState(p.shared);
  const usage = useProviderSharing(p.id, p.shared);
  const update = useUpdateProvider();
  const blocked = p.shared ? known(usage.data?.blocked) : undefined;
  const uses = USES.filter((k) => (usage.data?.[k] ?? 0) > 0);
  // The server checks again: something may have started using it since.
  const refused =
    update.error instanceof ApiError
      ? known(update.error.fields.find((f) => f.field === "shared")?.code)
      : undefined;

  if (refused) saidHere(update.error, "shared");

  const ask = () => {
    update.reset();
    setTaking(p.shared);
    if (p.shared) void usage.refetch();
    setOpen(true);
  };

  return (
    <>
      <DisabledReason reason={blocked ? t(`blocked.${blocked}`) : null}>
        <Switch label={t("label")} checked={p.shared} disabled={!!blocked} onChange={ask} />
      </DisabledReason>
      <FormModal
        opened={open}
        onClose={() => setOpen(false)}
        title={taking ? t("unshareTitle", { name: p.label }) : t("shareTitle", { name: p.label })}
        size="md"
      >
        <div className="flex flex-col gap-3 text-sm">
          <p className="m-0">{taking ? t("unshareIntro") : t("shareIntro")}</p>
          {!taking && personal && <Notice tone="warn">{tNotice(`${personal}_shared`)}</Notice>}
          {taking && usage.isFetching && <Skeleton h={48} radius="md" />}
          {taking && !usage.isFetching && usage.data && (
            <div className="rounded-xl border border-line px-4 py-3">
              <h5 className="m-0 text-xs font-semibold text-muted">{t("affected")}</h5>
              {uses.length === 0 ? (
                <p className="m-0 mt-1">{t("nobody")}</p>
              ) : (
                <>
                  <ul className="m-0 mt-1 flex list-disc flex-col gap-1 ps-4">
                    {uses.map((k) => (
                      <li key={k}>{t(k, { count: usage.data[k] })}</li>
                    ))}
                  </ul>
                  <p className="m-0 mt-2 text-xs text-muted">{t("fallback")}</p>
                </>
              )}
            </div>
          )}
          {(update.error || (taking && usage.error)) && (
            <Notice role="alert">
              {refused ? t(`blocked.${refused}`) : errorMessage(update.error ?? usage.error, tAll)}
            </Notice>
          )}
          <div className="flex justify-end gap-2">
            <Button variant="default" onClick={() => setOpen(false)}>
              {tAll("common.cancel")}
            </Button>
            <DisabledReason reason={blocked ? t(`blocked.${blocked}`) : null}>
              <Button
                // Never before the list of who is affected is on screen.
                disabled={taking && (usage.isFetching || !usage.data || !!blocked)}
                loading={update.isPending}
                onClick={() =>
                  update.mutate({ id: p.id, body: { shared: !taking } }, { onSuccess: () => setOpen(false) })
                }
              >
                {taking ? t("unshare") : t("share")}
              </Button>
            </DisabledReason>
          </div>
        </div>
      </FormModal>
    </>
  );
}
