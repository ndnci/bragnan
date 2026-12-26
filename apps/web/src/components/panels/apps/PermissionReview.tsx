"use client";

import { Button, Modal } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconReplace, IconShieldCheck } from "@tabler/icons-react";
import { useLocale, useTranslations } from "next-intl";
import type { AppStoreVersion } from "@/lib/api";
import { rich } from "@/lib/rich";
import { Markdown } from "@/components/Markdown";
import { describePermission, type ToolTitles } from "./text";

/**
 * What the app will be allowed to do, shown before it is installed, updated or rolled back. The
 * exact list shown is what is sent as accepted: the server refuses anything else.
 */
export function PermissionReview({
  opened,
  title,
  version,
  permissions,
  confirmLabel,
  busy,
  update,
  onConfirm,
  onClose,
}: {
  opened: boolean;
  title: string;
  /** Gives tool titles; absent for a draft, whose tools are named as they are. */
  version?: ToolTitles;
  permissions: string[];
  confirmLabel: string;
  busy: boolean;
  /** An update: `permissions` are those it adds, and these versions say what changed, newest first. */
  update?: { versions: Pick<AppStoreVersion, "version" | "changelog">[]; renamed: boolean };
  onConfirm: () => void;
  onClose: () => void;
}) {
  const t = useTranslations("apps");
  const tc = useTranslations("common");
  const locale = useLocale();
  return (
    <Modal
      opened={opened}
      onClose={onClose}
      title={title}
      centered
      closeButtonProps={{ "aria-label": tc("close") }}
    >
      <div className="flex flex-col gap-4">
        {update?.renamed && (
          <Alert color="accent" variant="light" icon={<IconReplace size={18} aria-hidden="true" />}>
            {t("review.renamed")}
          </Alert>
        )}
        {update && update.versions.some((v) => v.changelog) && (
          <section className="flex flex-col gap-2" aria-label={t("review.changes")}>
            <h3 className="m-0 text-sm font-semibold">{t("review.changes")}</h3>
            {/* A frame, so that notes cut by its edge are seen to go on below. */}
            <div
              className="flex max-h-[min(16rem,32dvh)] flex-col gap-3 overflow-y-auto rounded-lg border border-line p-3"
              tabIndex={0}
            >
              {update.versions
                .filter((v) => v.changelog)
                .map((v) => (
                  <div key={v.version}>
                    {update.versions.length > 1 && <p className="m-0 text-xs text-muted">{v.version}</p>}
                    <Markdown wrapped source={v.changelog} className="text-sm" />
                  </div>
                ))}
            </div>
          </section>
        )}
        {permissions.length === 0 ? (
          <p className="m-0 text-sm text-muted">{t(update ? "review.nothingNew" : "review.nothing")}</p>
        ) : (
          <>
            <p className="m-0 text-sm font-semibold">{t(update ? "page.updateAsks" : "review.intro")}</p>
            <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("review.listLabel")}>
              {permissions.map((p) => (
                <li key={p} className="flex items-start gap-2 text-sm">
                  <IconShieldCheck size={16} className="mt-0.5 shrink-0 text-accent" aria-hidden="true" />
                  <span>{describePermission(p, t, locale, version)}</span>
                </li>
              ))}
            </ul>
          </>
        )}
        <p className="m-0 text-xs text-muted">{t.rich("review.always", rich)}</p>
        <div className="flex justify-end gap-2">
          <Button variant="default" onClick={onClose}>
            {tc("cancel")}
          </Button>
          <Button loading={busy} onClick={onConfirm}>
            {confirmLabel}
          </Button>
        </div>
      </div>
    </Modal>
  );
}
