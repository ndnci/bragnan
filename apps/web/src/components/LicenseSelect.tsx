"use client";

import { Anchor } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useMemo } from "react";
import {
  COMMON_LICENSES,
  commonLicense,
  type License,
  LICENSE_KINDS,
  licenseUrl,
  useLicenses,
} from "@/lib/licenses";
import type { Option, OptionData } from "@/lib/options";
import { InfoBadge } from "./Explain";
import { Select, type SelectProps } from "./Select";

/** What a license lets others do, in one sentence. */
function useAbout() {
  const t = useTranslations("licenses");
  return (l: License) => {
    const own = commonLicense(l.id);
    return own ? t(`of.${own}`) : t(`about.${l.kind}`);
  };
}

/**
 * Every license of the SPDX list, the most used first, then by what they allow: each with its
 * official name, its identifier and what others may do. The server refuses anything else.
 */
export function LicenseSelect({
  value,
  onChange,
  description,
  ...props
}: Omit<SelectProps, "data" | "value" | "onChange" | "allowDeselect" | "clearable" | "creatable"> & {
  value: string;
  onChange: (id: string) => void;
}) {
  const t = useTranslations("licenses");
  const about = useAbout();
  const licenses = useLicenses();
  const all = useMemo(() => licenses.data ?? [], [licenses.data]);
  const data: OptionData = useMemo(() => {
    const option = (l: License): Option => ({
      value: l.id,
      label: l.name,
      hint: `${l.id} · ${about(l)}`,
    });
    const common = Object.keys(COMMON_LICENSES).flatMap((id) => all.filter((l) => l.id === id));
    const listed = all.filter((l) => !l.old && !commonLicense(l.id));
    // Several licenses at once, or one SPDX renamed: what the app's manifest says stays.
    const own = value && !all.some((l) => l.id === value && !l.old) ? [{ value, label: value }] : [];
    return [
      ...own,
      { group: t("common"), items: common.map(option) },
      ...LICENSE_KINDS.map((k) => ({
        group: t(`kinds.${k}`),
        items: listed.filter((l) => l.kind === k).map(option),
      })),
    ].filter((g) => !("items" in g) || g.items.length > 0);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `about` only reads `t`
  }, [all, value, t]);
  const chosen = all.find((l) => l.id === value);
  return (
    <div className="flex flex-col gap-1">
      <Select
        {...props}
        description={description}
        data={data}
        value={value}
        allowDeselect={false}
        onChange={(v) => v && onChange(v)}
      />
      {chosen && (
        <p className="m-0 text-xs text-muted">
          {about(chosen)}{" "}
          <Anchor
            underline="always"
            href={licenseUrl(chosen.id)}
            target="_blank"
            rel="noopener noreferrer"
            size="xs"
          >
            {t("read")}
          </Anchor>
        </p>
      )}
    </div>
  );
}

/** The license of something published: its identifier, and on hover, focus or touch what it allows. */
export function LicenseBadge({ id }: { id: string }) {
  const about = useAbout();
  const licenses = useLicenses();
  const found = licenses.data?.find((l) => l.id === id);
  if (!found) return <span>{id}</span>;
  return (
    <InfoBadge
      info={
        <>
          <span className="block font-semibold">{found.name}</span>
          {about(found)}
        </>
      }
      size="xs"
      variant="outline"
      color="gray"
      tt="none"
    >
      {id}
    </InfoBadge>
  );
}
