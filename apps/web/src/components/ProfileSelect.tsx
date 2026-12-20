"use client";

import { IconUsersGroup } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { type Profile, PROFILE_ICONS, PROFILES } from "@/lib/profiles";
import { Select, type SelectProps } from "./Select";

/** What stands for a profile, wherever it is named. */
export function ProfileIcon({ profile, size = 16 }: { profile: Profile; size?: number }) {
  const Icon = PROFILE_ICONS[profile];
  return <Icon size={size} stroke={1.8} className="shrink-0" aria-hidden="true" />;
}

type Props = Omit<SelectProps, "data" | "value" | "onChange" | "allowDeselect"> & {
  value: Profile | null;
  onChange: (profile: Profile | null) => void;
  /** The workspace's profile, where following it is a choice: that choice is `null`. */
  inherited?: Profile;
};

const INHERIT = "inherit";

/** The list of profiles: each with its icon and what it does. */
export function ProfileSelect({ value, onChange, inherited, ...rest }: Props) {
  const t = useTranslations("settings.profiles");
  return (
    <Select
      {...rest}
      allowDeselect={false}
      value={value ?? INHERIT}
      onChange={(v) => onChange(PROFILES.find((p) => p === v) ?? null)}
      data={[
        ...(inherited
          ? [
              {
                value: INHERIT,
                label: t("inherit", { profile: t(`names.${inherited}`) }),
                hint: t(`help.${inherited}`),
                icon: <IconUsersGroup size={16} stroke={1.8} className="shrink-0" aria-hidden="true" />,
              },
            ]
          : []),
        ...PROFILES.map((p) => ({
          value: p,
          label: t(`names.${p}`),
          hint: t(`help.${p}`),
          icon: <ProfileIcon profile={p} />,
        })),
      ]}
    />
  );
}
