"use client";

import { Alert } from "@/components/Alert";
import { IconLock } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { can, type Capability, useRoleName } from "@/lib/access";
import { useMe } from "@/lib/api";

/**
 * Said once at the top of a place the role of the person does not let them add to (ADR-0096): what
 * is there stays readable, and the server refuses the rest.
 */
export function RoleNotice({ capability }: { capability: Capability | undefined }) {
  const t = useTranslations("roles");
  const role = useMe().data?.role;
  const name = useRoleName();
  if (!capability || !role || can(role, capability)) return null;
  return (
    <Alert
      variant="light"
      color="gray"
      mb="md"
      icon={<IconLock size={18} aria-hidden="true" />}
      title={t("notice.title")}
      data-testid="role-notice"
    >
      {t("notice.body", { capability: t(`capabilities.${capability}.name`), role: name(role) })}
    </Alert>
  );
}
