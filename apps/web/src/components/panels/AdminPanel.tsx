"use client";

import { Loader } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useMe } from "@/lib/api";
import { SectionsPanel } from "./SettingsPanel";

/** Administration: what applies to everyone on this instance. Administrators only. */
export default function AdminPanel() {
  const t = useTranslations("admin");
  const { data: me } = useMe();
  if (!me) return <Loader size="sm" />;
  if (!me.user.is_instance_admin) return <p className="m-0 text-sm text-muted">{t("onlyAdmins")}</p>;
  return <SectionsPanel panel="admin" />;
}
