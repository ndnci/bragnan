import type { Schemas } from "@bragnan/sdk";
import { useTranslations } from "next-intl";
import { useMe } from "./api";
import { ADMINISTRATION, CAPABILITIES, type Capability } from "./capabilities";
import { menuOf, type MenuEntry } from "./menuPages";
import { settingsTabs, type SectionsPanelId, type SettingsTab } from "./settingsTabs";

export { ADMINISTRATION, CAPABILITIES, type Capability };

type Role = Pick<Schemas["MyRole"], "capabilities">;

/** Whether `role` allows `capability`; false while it is not known yet. */
export function can(role: Role | null | undefined, capability: Capability): boolean {
  return role?.capabilities.includes(capability) ?? false;
}

/** Whether `role` opens anything of Administration. */
export function administers(role: Role | null | undefined): boolean {
  return ADMINISTRATION.some((c) => can(role, c));
}

/** Whether a section of the settings is there for `role`. */
export function opens(role: Role | null | undefined, section: string): boolean {
  const needs = settingsTabs.find((t) => t.id === section)?.needs;
  return !needs || can(role, needs);
}

type Someone = {
  role: Role;
  hosting_subscription: boolean;
  features?: readonly string[];
  user?: { preferences?: { hidden_features?: readonly string[] } };
};

/** Whether this instance offers what a section is about: one of a feature that is off is not shown. */
export function offers(me: Pick<Someone, "features"> | null | undefined, section: string): boolean {
  const feature = settingsTabs.find((t) => t.id === section)?.offered;
  return !feature || (me?.features?.includes(feature) ?? false);
}

/** Whether somebody took a feature out of their own menus. */
export function hidesFeature(me: Pick<Someone, "user"> | null | undefined, feature: string): boolean {
  return me?.user?.preferences?.hidden_features?.includes(feature) ?? false;
}

/**
 * Whether somebody hid what a section of My Bragnan is about (ADR-0238): it is out of their menus, and still opens
 * from a link. Administration keeps everything: what it sets is for everyone.
 */
export function hides(me: Pick<Someone, "user"> | null | undefined, section: string): boolean {
  const tab = settingsTabs.find((t) => t.id === section);
  return tab?.panel === "account" && !!tab.offered && hidesFeature(me, tab.offered);
}

/** The menu of a space for somebody: its entries, with the sections each one opens. */
export function menuFor(me: Someone | null | undefined, panel: SectionsPanelId): MenuEntry[] {
  return menuOf(
    panel,
    sectionsFor(me).filter((t) => !hides(me, t.id)),
  );
}

/** The sections there are for somebody: those of their role, and of an instance hosted like this one. */
export function sectionsFor(me: Someone | null | undefined): SettingsTab[] {
  return settingsTabs.filter(
    (t) => opens(me?.role, t.id) && offers(me, t.id) && (!t.hosted || me?.hosting_subscription),
  );
}

/** Whether the person signed in may do `capability`. The server decides; this only shows it. */
export function useCan(capability: Capability): boolean {
  return can(useMe().data?.role, capability);
}

/** Whether this instance offers a feature with a switch of its own (ADR-0157). */
export function useOffered(feature: string): boolean {
  return useMe().data?.features?.includes(feature) ?? false;
}

/** The names of the roles Bragnan provides, in the catalogs; those of an instance are its own words. */
export const PROVIDED = ["owner", "administrator", "manager", "member", "restricted", "guest"] as const;

const provided = (key: string | null | undefined) => PROVIDED.find((k) => k === key);

/** The name of a role, in the person's language when Bragnan provides it. */
export function useRoleName(): (role: { key?: string | null; name: string }) => string {
  const t = useTranslations("roles.names");
  return (role) => {
    const key = provided(role.key);
    return key ? t(key) : role.name;
  };
}

/** What a role is for, in the person's language when Bragnan provides it. */
export function useRoleDescription(): (role: { key?: string | null; description: string }) => string {
  const t = useTranslations("roles.descriptions");
  return (role) => {
    const key = provided(role.key);
    return key ? t(key) : role.description;
  };
}
