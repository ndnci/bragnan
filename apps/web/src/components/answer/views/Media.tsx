"use client";

import "./views.css";
import { ActionIcon, Anchor, Button, Tooltip } from "@mantine/core";
import { playerOf, type Player } from "@bragnan/client/media";
import { siteOf, type MediaView } from "@bragnan/client/views";
import {
  IconBrandSoundcloud,
  IconBrandSpotify,
  IconBrandVimeo,
  IconBrandYoutube,
  IconExternalLink,
  IconMusic,
  IconPlayerPlayFilled,
  IconVideo,
  IconX,
  type Icon,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useContext, useState, type ReactNode } from "react";
import { useMe } from "@/lib/api";
import { Picture, webPicture } from "../../pictures/Picture";
import { Outside } from "../outside";
import { Line, useAnswer } from "./parts";

const ICONS: Record<string, Icon> = {
  youtube: IconBrandYoutube,
  vimeo: IconBrandVimeo,
  soundcloud: IconBrandSoundcloud,
  spotify: IconBrandSpotify,
};

/** The player of a link on this instance; null where it stays a link. */
function usePlayer(url: string): Player | null {
  const me = useMe().data;
  if (!me?.features?.includes("outside_media")) return null;
  const player = playerOf(url, { sites: me.video_sites });
  // A frame of this very site would be in the reach of the page.
  return player && player.origin !== window.location.origin ? player : null;
}

/**
 * A video or a sound of another platform (ADR-0180). Nothing is asked of it before the person presses: until then,
 * it learns neither who they are nor that they read this.
 */
export function Media(view: MediaView) {
  // Without an account, nobody says what this instance offers: a link.
  return useContext(Outside) ? <Drawn {...view} player={null} /> : <Known {...view} />;
}

function Known(view: MediaView) {
  return <Drawn {...view} player={usePlayer(view.url)} />;
}

/** A link alone on its line: its player, or the line as it was written. */
export function MediaLink({ instead, ...view }: { url: string; title?: string; instead: ReactNode }) {
  const player = usePlayer(view.url);
  return player ? <Drawn {...view} player={player} /> : instead;
}

function Drawn({ url, title, text, image, player }: MediaView & { player: Player | null }) {
  const t = useTranslations("views.media");
  const { id } = useAnswer();
  const [playing, setPlaying] = useState(false);
  const name = player?.name ?? siteOf(url);
  const said = title ?? t(player?.kind ?? "link", { name });
  const Mark = (player && ICONS[player.platform]) ?? (player?.kind === "sound" ? IconMusic : IconVideo);
  const elsewhere = (
    <Anchor
      href={url}
      target="_blank"
      rel="noopener noreferrer nofollow"
      className="inline-flex items-center gap-1 text-xs"
    >
      {t("open", { name })}
      <IconExternalLink size={13} aria-hidden="true" />
    </Anchor>
  );
  return (
    <section className="view view-framed" data-media={player?.platform ?? "link"}>
      <div className="view-media-head">
        <Mark size={22} stroke={1.6} className="shrink-0 text-muted" aria-hidden="true" />
        <div className="flex min-w-0 flex-1 flex-col">
          <h4 className="m-0 text-sm font-semibold [overflow-wrap:anywhere]">
            <Line>{said}</Line>
          </h4>
          {title && <span className="text-xs text-muted">{name}</span>}
        </div>
        {playing && (
          <Tooltip label={t("stop")}>
            <ActionIcon
              variant="subtle"
              color="gray"
              aria-label={t("stop")}
              onClick={() => setPlaying(false)}
            >
              <IconX size={18} />
            </ActionIcon>
          </Tooltip>
        )}
      </div>
      {text && (
        <p className="m-0 mt-2 text-sm">
          <Line>{text}</Line>
        </p>
      )}
      {player && playing ? (
        <iframe
          className="view-media-frame"
          style={player.height ? { height: player.height } : { aspectRatio: "16 / 9" }}
          src={player.frame}
          title={said}
          // Its own pages, away from this one: it runs there, and can open its site in a tab.
          sandbox="allow-scripts allow-same-origin allow-popups allow-popups-to-escape-sandbox allow-presentation allow-forms"
          allow="autoplay; encrypted-media; fullscreen; picture-in-picture"
          // YouTube refuses to play for a page that does not say its address (error 153).
          referrerPolicy="strict-origin-when-cross-origin"
        />
      ) : (
        image &&
        id && (
          <div className="mt-3 max-w-[420px] overflow-hidden rounded-xl">
            <Picture picture={{ src: webPicture(id, image) }} />
          </div>
        )
      )}
      <div className="mt-3 flex flex-wrap items-center gap-x-4 gap-y-2">
        {player && !playing && (
          <Button
            size="xs"
            variant="light"
            leftSection={<IconPlayerPlayFilled size={14} aria-hidden="true" />}
            onClick={() => setPlaying(true)}
          >
            {t("play")}
          </Button>
        )}
        {elsewhere}
      </div>
      {player && !playing && (
        <p className="m-0 mt-2 text-xs text-muted">{t("before", { name, play: t("play") })}</p>
      )}
    </section>
  );
}
