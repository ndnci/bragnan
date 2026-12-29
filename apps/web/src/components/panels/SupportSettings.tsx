"use client";

import { FOLLOW, SUPPORT } from "@bragnan/client/support";
import { Anchor, Button } from "@mantine/core";
import {
  IconBrandDiscord,
  IconBrandFacebook,
  IconBrandGithub,
  IconBrandReddit,
  IconBrandX,
  IconBrandYoutube,
  IconExternalLink,
  IconHeart,
  type Icon,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { Card } from "./ui";

const PLACES: { id: "discord" | "issues"; icon: Icon; color: string }[] = [
  { id: "discord", icon: IconBrandDiscord, color: "#5865f2" },
  { id: "issues", icon: IconBrandGithub, color: "var(--ink)" },
];

const NEWS: Record<(typeof FOLLOW)[number]["id"], { icon: Icon; color: string }> = {
  reddit: { icon: IconBrandReddit, color: "#ff4500" },
  x: { icon: IconBrandX, color: "var(--ink)" },
  facebook: { icon: IconBrandFacebook, color: "#0866ff" },
  youtube: { icon: IconBrandYoutube, color: "#ff0000" },
};

/** My Bragnan → Support: where to ask, where to say that something is wrong, and where to give. */
export function SupportSettings() {
  const t = useTranslations("support");
  return (
    <div className="flex flex-col gap-4">
      <Card id="support-title" title={t("title")} intro={t("intro")}>
        <ul className="m-0 grid list-none grid-cols-1 gap-3 p-0 sm:grid-cols-2">
          {PLACES.map(({ id, icon: Logo, color }) => (
            <li key={id} className="flex flex-col gap-2 rounded-xl border border-line bg-surface p-4">
              <div className="flex items-center gap-2.5 text-sm font-semibold">
                <Logo size={24} stroke={1.6} color={color} aria-hidden="true" />
                {t(`${id}.name`)}
              </div>
              <p className="m-0 flex-1 text-xs text-muted">{t(`${id}.about`)}</p>
              <Button
                component="a"
                href={SUPPORT[id]}
                target="_blank"
                rel="noreferrer"
                size="xs"
                variant={id === "discord" ? "filled" : "default"}
                rightSection={<IconExternalLink size={14} aria-hidden="true" />}
                className="self-start"
              >
                {t(`${id}.open`)}
              </Button>
            </li>
          ))}
        </ul>
        <p className="m-0 text-xs text-muted">
          {t.rich("careful", {
            private: (words) => (
              <Anchor href={SUPPORT.security} target="_blank" rel="noreferrer" size="xs">
                {words}
              </Anchor>
            ),
          })}
        </p>
      </Card>
      <Card id="follow-title" title={t("follow.title")} intro={t("follow.intro")}>
        <div className="flex flex-wrap gap-2">
          {FOLLOW.map(({ id, name, url }) => {
            const { icon: Logo, color } = NEWS[id];
            return (
              <Button
                key={id}
                component="a"
                href={url}
                target="_blank"
                rel="noreferrer"
                size="xs"
                variant="default"
                leftSection={<Logo size={16} stroke={1.6} color={color} aria-hidden="true" />}
                rightSection={<IconExternalLink size={14} aria-hidden="true" />}
              >
                {name}
              </Button>
            );
          })}
        </div>
      </Card>
      <Card
        id="sponsor-title"
        title={t("sponsor.title")}
        intro={t("sponsor.intro")}
        actions={
          <Button
            component="a"
            href={SUPPORT.sponsor}
            target="_blank"
            rel="noreferrer"
            size="xs"
            variant="default"
            leftSection={<IconHeart size={14} color="#db61a2" aria-hidden="true" />}
            rightSection={<IconExternalLink size={14} aria-hidden="true" />}
          >
            {t("sponsor.open")}
          </Button>
        }
      />
    </div>
  );
}
