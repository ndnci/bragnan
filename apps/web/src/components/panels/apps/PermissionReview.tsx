"use client";

import { Button, Modal } from "@mantine/core";
import { IconShieldCheck } from "@tabler/icons-react";
import { useLocale, useTranslations } from "next-intl";
import type { AppVersion } from "@/lib/api";
import { rich } from "@/lib/rich";
import { describePermission } from "./text";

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
  onConfirm,
  onClose,
}: {
  opened: boolean;
  title: string;
  /** Gives tool titles; absent for a draft, whose tools are named as they are. */
  version?: AppVersion;
  permissions: string[];
  confirmLabel: string;
  busy: boolean;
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
        {permissions.length === 0 ? (
          <p className="m-0 text-sm text-muted">{t("review.nothing")}</p>
        ) : (
          <>
            <p className="m-0 text-sm">{t("review.intro")}</p>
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
