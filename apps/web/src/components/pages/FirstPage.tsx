"use client";

import { IconHome } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useOffered } from "@/lib/access";
import { usePages } from "@/lib/pages";
import { useFirstPage } from "@/lib/preferences";
import { Select } from "../Select";
import { PageMark } from "./meta";

/** The home screen, among the pages: no page has this id. */
const HOME = "home";

/** My Bragnan → Profile → Home screen: what opens when the person comes to Bragnan. Without a page, there is nothing to choose. */
export function FirstPage() {
  const t = useTranslations("pages.first");
  const offered = useOffered("pages");
  const pages = usePages(offered).data ?? [];
  const [first, setFirst] = useFirstPage();
  if (!offered || pages.length === 0) return null;
  return (
    <Select
      className="mb-4"
      label={t("label")}
      description={t("about")}
      allowDeselect={false}
      value={pages.some((p) => p.id === first) ? first : HOME}
      onChange={(id) => id && setFirst(id === HOME ? "" : id)}
      data={[
        {
          value: HOME,
          label: t("home"),
          hint: t("homeHint"),
          icon: (
            <span className="grid size-6 shrink-0 place-items-center text-muted" aria-hidden="true">
              <IconHome size={17} />
            </span>
          ),
        },
        ...pages.map((page) => ({
          value: page.id,
          label: page.name,
          icon: <PageMark page={page} size={24} />,
        })),
      ]}
    />
  );
}
