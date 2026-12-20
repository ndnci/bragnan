"use client";

import { IconUsersGroup } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { MODEL_USES, type ModelUse, modelUse, USE_ICONS } from "@/lib/modelUses";
import { type Profile, PROFILE_ICONS, PROFILES } from "@/lib/profiles";
import type { Option } from "@/lib/options";
import { Select, type SelectProps } from "./Select";

/** What stands for a profile, wherever it is named. */
export function ProfileIcon({ profile, size = 16 }: { profile: Profile; size?: number }) {
  const Icon = PROFILE_ICONS[profile];
  return <Icon size={size} stroke={1.8} className="shrink-0" aria-hidden="true" />;
}

type Field = Omit<SelectProps, "data" | "value" | "onChange" | "allowDeselect">;

type Props = Field & {
  value: Profile | null;
  onChange: (profile: Profile | null) => void;
  /** The workspace's profile, where following it is a choice: that choice is `null`. */
  inherited?: Profile;
};

const INHERIT = "inherit";

function useProfileOptions(): Option[] {
  const t = useTranslations("settings.profiles");
  return PROFILES.map((p) => ({
    value: p,
    label: t(`names.${p}`),
    hint: t(`help.${p}`),
    icon: <ProfileIcon profile={p} />,
  }));
}

/** The list of profiles: each with its icon and what it does. */
export function ProfileSelect({ value, onChange, inherited, ...rest }: Props) {
  const t = useTranslations("settings.profiles");
  const options = useProfileOptions();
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
        ...options,
      ]}
    />
  );
}

type ForProps = Field & {
  value: Profile | ModelUse;
  onChange: (value: Profile | ModelUse) => void;
};

/** What models are chosen for: thinking, by profile, or creating an image, a video, a sound. */
export function ModelsForSelect({ value, onChange, ...rest }: ForProps) {
  const t = useTranslations("settings.profiles");
  const profiles = useProfileOptions();
  return (
    <Select
      {...rest}
      allowDeselect={false}
      value={value}
      onChange={(v) => {
        const chosen = modelUse(v) ?? PROFILES.find((p) => p === v);
        if (chosen) onChange(chosen);
      }}
      data={[
        { group: t("groups.thinking"), items: profiles },
        {
          group: t("groups.creating"),
          items: MODEL_USES.map((u) => {
            const Icon = USE_ICONS[u];
            return {
              value: u,
              label: t(`uses.${u}.name`),
              hint: t(`uses.${u}.help`),
              icon: <Icon size={16} stroke={1.8} className="shrink-0" aria-hidden="true" />,
            };
          }),
        },
      ]}
    />
  );
}
