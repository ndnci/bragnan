"use client";

import { ActionIcon, Button, Group, HoverCard, Modal, Tooltip } from "@mantine/core";
import { useMediaQuery } from "@mantine/hooks";
import { IconEye, IconMaximize, IconMusic, IconPlus } from "@tabler/icons-react";
import { QueryClientProvider, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "next-intl";
import { useState, type ReactNode } from "react";
import { sizeOf, type TileKind } from "@bragnan/client/pages";
import type { Scene } from "@bragnan/client/scene";
import { SAMPLE, SAMPLE_PHOTOS, samplesOf, type Samples } from "@bragnan/client/tileSamples";
import type { Page, PageTile } from "@/lib/pages";
import type { WorkspaceLook } from "@/lib/workspaces";
import { useTimeZone } from "@/lib/zoned";
import { Explained, InfoBadge } from "../Explain";
import { useHoldsEscape } from "../FormModal";
import { SceneView } from "../scene/SceneView";
import { readyUrl } from "./Behind";
import { PageData } from "./data";
import { useTileName } from "./meta";
import { sampleClient } from "./samples";
import { TilePicture } from "./small";
import { InSpace } from "./SpaceTile";
import { TileBody, TileHead } from "./Tile";

/** Those that are tried out in the large window: nothing in them leads away from it. */
const TRIED: readonly TileKind[] = ["values", "currencies", "map", "scene"];
/** A column and a row of an example: beside the pointer, then as on a wide page. */
const SMALL = { w: 76, h: 56 };
const LARGE = { w: 120, h: 66 };

const PAGE: Page = {
  id: SAMPLE,
  name: "",
  access: "own",
  on_the_web: false,
  shared: false,
  spaces: [],
  tiles: [],
  updated_at: "",
};

/** A space nobody is in, for its conversations. */
const SPACE: WorkspaceLook = {
  id: SAMPLE,
  kind: "shared",
  name: "",
  role: "member",
  default_name: false,
  icon: { symbol: "home", color: "teal" },
};

/** What is under it, with an example of the widget beside it: under the pointer, and from the button with the eye. */
export function Previewed({
  kind,
  adding,
  onAdd,
  children,
}: {
  kind: TileKind;
  adding: boolean;
  onAdd: () => void;
  children: ReactNode;
}) {
  const t = useTranslations("pages");
  const tips = useTranslations("tips.pages");
  // A finger has no "over": it has the button with the eye.
  const hovers = useMediaQuery("(hover: hover) and (min-width: 64em)") ?? false;
  const [full, setFull] = useState(false);
  const name = t(`kinds.${kind}.name`);
  const [w, h] = sizeOf(kind);
  const size = { width: Math.min(w * SMALL.w, 470), height: Math.min(h * SMALL.h, 420) };
  return (
    <>
      <HoverCard
        disabled={!hovers || full}
        openDelay={350}
        closeDelay={140}
        position="right"
        offset={6}
        shadow="xl"
        radius="lg"
        withinPortal
        // On a small screen, over a part of the window rather than outside of it.
        middlewares={{ flip: true, shift: { padding: 12, crossAxis: true } }}
      >
        <HoverCard.Target>
          <div className="flex h-full items-start rounded-xl border border-line hover:border-accent">
            {children}
            <Tooltip label={t("preview.see", { name })}>
              <ActionIcon
                className="mt-2 me-2"
                variant="subtle"
                color="gray"
                aria-label={t("preview.see", { name })}
                onClick={() => setFull(true)}
              >
                <IconEye size={17} aria-hidden="true" />
              </ActionIcon>
            </Tooltip>
          </div>
        </HoverCard.Target>
        <HoverCard.Dropdown p={10} data-testid="tile-preview">
          <div className="flex flex-col gap-2" style={{ width: `min(${size.width}px, 33vw)` }}>
            <div className="flex items-center justify-between gap-2">
              <InfoBadge info={t("preview.about")} variant="light" color="gray" tt="none" fw={500}>
                {t("preview.example")}
              </InfoBadge>
              <Explained info={tips("previewFull")}>
                <Button
                  size="compact-xs"
                  variant="light"
                  leftSection={<IconMaximize size={13} aria-hidden="true" />}
                  onClick={() => setFull(true)}
                >
                  {t("preview.full")}
                </Button>
              </Explained>
            </div>
            <div style={{ height: size.height }}>
              <Sampled kind={kind} />
            </div>
          </div>
        </HoverCard.Dropdown>
      </HoverCard>
      {full && (
        <FullPreview
          kind={kind}
          name={name}
          adding={adding}
          onAdd={() => {
            setFull(false);
            onAdd();
          }}
          onClose={() => setFull(false)}
        />
      )}
    </>
  );
}

function FullPreview({
  kind,
  name,
  adding,
  onAdd,
  onClose,
}: {
  kind: TileKind;
  name: string;
  adding: boolean;
  onAdd: () => void;
  onClose: () => void;
}) {
  const t = useTranslations("pages");
  const tips = useTranslations("tips.pages");
  const tc = useTranslations("common");
  useHoldsEscape(true, onClose);
  const [w, h] = sizeOf(kind);
  return (
    <Modal
      opened
      fullScreen
      radius={0}
      onClose={onClose}
      closeOnEscape={false}
      closeButtonProps={{ "aria-label": tc("close") }}
      title={name}
      styles={{
        content: { display: "flex", flexDirection: "column" },
        body: { display: "flex", flex: 1, flexDirection: "column", minHeight: 0, gap: 16 },
      }}
    >
      <p className="m-0 text-sm text-muted">{t("preview.about")}</p>
      <div className="grid min-h-0 flex-1 place-items-center">
        <div
          style={{
            width: `min(100%, ${w * LARGE.w}px)`,
            height: `min(100%, ${h * LARGE.h}px)`,
          }}
        >
          <Sampled kind={kind} tried={TRIED.includes(kind)} />
        </div>
      </div>
      <Group justify="end">
        <Button variant="default" onClick={onClose}>
          {tc("close")}
        </Button>
        <Explained info={tips("previewAdd")}>
          <Button loading={adding} leftSection={<IconPlus size={16} aria-hidden="true" />} onClick={onAdd}>
            {t("tile.add")}
          </Button>
        </Explained>
      </Group>
    </Modal>
  );
}

/** The widget itself, with the examples in the place of what the server says. */
function Sampled({ kind, tried = false }: { kind: TileKind; tried?: boolean }) {
  const t = useTranslations("pages.samples");
  const zone = useTimeZone();
  const around = useQueryClient();
  const [samples] = useState(() => samplesOf(t, new Date(), zone));
  const [client] = useState(() => sampleClient(samples, around));
  const { title, config, marks = [] } = samples.tiles[kind];
  const [w, h] = sizeOf(kind);
  const tile = {
    id: SAMPLE,
    kind,
    title,
    marks,
    config: config as unknown as PageTile["config"],
    x: 0,
    y: 0,
    w,
    h,
  } satisfies PageTile;
  return (
    <QueryClientProvider client={client}>
      <PageData page={PAGE}>
        <Shown tile={tile} samples={samples} tried={tried} />
      </PageData>
    </QueryClientProvider>
  );
}

function Shown({ tile, samples, tried }: { tile: PageTile; samples: Samples; tried: boolean }) {
  const name = useTileName()(tile);
  return (
    <div className="page-tile h-full" data-kind={tile.kind} inert={!tried}>
      <TileHead tile={tile} name={name} arranging={false} />
      <div className="page-tile-body">
        {drawnOf(tile.kind as TileKind, samples) ?? <TileBody page={PAGE} tile={tile} />}
      </div>
    </div>
  );
}

/** Those whose widget shows a file, an app or another site: an example has none of them. */
function drawnOf(kind: TileKind, samples: Samples): ReactNode {
  switch (kind) {
    case "image":
      return <TilePicture src={readyUrl(SAMPLE_PHOTOS[0], true)} alt="" />;
    case "album":
      return (
        <div className="grid h-full grid-cols-3 gap-2">
          {SAMPLE_PHOTOS.map((photo) => (
            // eslint-disable-next-line @next/next/no-img-element -- a file of the app, already small
            <img
              key={photo}
              className="h-full min-h-0 w-full rounded-lg object-cover"
              src={readyUrl(photo, true)}
              alt=""
            />
          ))}
        </div>
      );
    case "memories":
      return <Once />;
    case "media":
      return <Song name={samples.files[2]!.name} />;
    case "scene":
      return (
        <div className="page-scene">
          <SceneView scene={samples.scene as Scene} />
        </div>
      );
    case "space":
      return <Together />;
    case "app":
      return <Habits />;
    case "site":
      return <Site />;
    case "html":
      return <Breathing />;
    case "terminal":
      return <Lines />;
    default:
      return null;
  }
}

const Together = () => (
  <InSpace space={{ ...SPACE, name: useTranslations("pages.samples")("home") }} onOpen={() => undefined} />
);

/** What was photographed on this day, two years of it. */
function Once() {
  const t = useTranslations("pages.memories");
  const year = new Date().getFullYear();
  return (
    <div className="flex h-full flex-col gap-3">
      {SAMPLE_PHOTOS.slice(0, 2).map((photo, i) => (
        <section key={photo} className="flex min-h-0 flex-1 flex-col gap-1.5">
          <h3 className="m-0 flex items-baseline gap-2 text-[13px] font-medium">
            {t("ago", { years: 2 * i + 1 })}
            <span className="text-xs font-normal tabular-nums text-muted">{year - 2 * i - 1}</span>
          </h3>
          {/* eslint-disable-next-line @next/next/no-img-element -- a file of the app, already small */}
          <img className="min-h-0 w-full flex-1 rounded-lg object-cover" src={readyUrl(photo, true)} alt="" />
        </section>
      ))}
    </div>
  );
}

const Song = ({ name }: { name: string }) => (
  <div className="flex h-full flex-col items-center justify-center gap-3">
    <span className="grid size-16 place-items-center rounded-2xl bg-[color-mix(in_srgb,var(--accent)_14%,transparent)] text-accent">
      <IconMusic size={32} stroke={1.5} aria-hidden="true" />
    </span>
    <p className="m-0 max-w-full truncate text-sm font-medium">{name}</p>
    <audio className="w-full" controls />
  </div>
);

/** The screen of an app that somebody could have installed. */
function Habits() {
  const t = useTranslations("pages.samples");
  const done = [
    { name: t("swimming"), days: [1, 0, 1, 0, 1, 0, 0] },
    { name: t("reading"), days: [1, 1, 1, 1, 0, 1, 1] },
    { name: t("plants"), days: [0, 0, 1, 0, 0, 0, 1] },
  ];
  return (
    <ul className="m-0 flex list-none flex-col gap-4 p-2">
      {done.map(({ name, days }) => (
        <li key={name} className="flex flex-col gap-1.5">
          <span className="text-sm font-medium">{name}</span>
          <span className="flex gap-1.5">
            {days.map((did, i) => (
              <span
                key={i}
                className={`h-6 flex-1 rounded-md ${did ? "bg-accent" : "bg-[color-mix(in_srgb,var(--accent)_14%,transparent)]"}`}
              />
            ))}
          </span>
        </li>
      ))}
    </ul>
  );
}

function Site() {
  const t = useTranslations("pages.samples");
  return (
    <div className="flex h-full flex-col overflow-hidden rounded-xl border border-line">
      {/* eslint-disable-next-line @next/next/no-img-element -- a file of the app, already small */}
      <img className="min-h-0 w-full flex-1 object-cover" src={readyUrl("coffee", true)} alt="" />
      <div className="flex flex-col gap-1 p-4">
        <span className="text-lg font-semibold">{t("siteTitle")}</span>
        <span className="text-sm text-muted">{t("siteText")}</span>
      </div>
    </div>
  );
}

const Breathing = () => (
  <div className="grid h-full place-items-center">
    <span className="page-breathing">{useTranslations("pages.samples")("breathe")}</span>
  </div>
);

const Lines = () => (
  <pre className="m-0 h-full overflow-hidden rounded-xl bg-[#12141a] p-3 text-[12.5px] leading-relaxed text-[#d7dae0]">
    {[
      "admin@server:~$ uptime -p",
      "up 3 weeks, 2 days",
      "admin@server:~$ df -h /",
      "Filesystem  Size  Used Avail Use%",
      "/dev/sda1   250G   92G  158G  37%",
      "admin@server:~$ ▌",
    ].join("\n")}
  </pre>
);
