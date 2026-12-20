"use client";

import { useTranslations } from "next-intl";
import { administers } from "@/lib/access";
import { useMe } from "@/lib/api";
import { SectionsPanel } from "./SettingsPanel";
import { PanelSkeleton } from "./ui";

/**
 * Administration: what applies to everyone on this instance. Each section is for the roles that
 * allow it.
 */
export default function AdminPanel() {
  const t = useTranslations("admin");
  const { data: me } = useMe();
  if (!me) return <PanelSkeleton />;
  if (!administers(me.role)) return <p className="m-0 text-sm text-muted">{t("onlyAdmins")}</p>;
  return <SectionsPanel panel="admin" />;
}
