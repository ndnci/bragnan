"use client";

import { Button, TextInput } from "@mantine/core";
import {
  IconCheck,
  IconHome,
  IconHomePlus,
  IconLayoutGrid,
  IconPlugConnected,
  IconSearch,
  IconSettings,
} from "@tabler/icons-react";
import { useLocale, useTranslations } from "next-intl";
import { useId, useState } from "react";
import {
  lit,
  mayIn,
  roomsOf,
  type ConnectedHome,
  type HomeDevice,
  type HomeRoom,
} from "@bragnan/client/home";
import { useCommandIn, useHomeDevices, useHomes } from "@/lib/home";
import { errorMessage } from "@/lib/errors";
import { usePanelRoute, useUi } from "@/lib/store";
import { Alert } from "../Alert";
import { Explained } from "../Explain";
import { ArrangeCard, ArrangeWindow } from "../home/Arrange";
import { ConnectWindow } from "../home/Connect";
import { DeviceCard, DEVICES, useSend } from "../home/DeviceCard";
import { HomeSettings, NewHome } from "../home/HomeSettings";
import { HubProblems } from "../home/HubProblems";
import { Notice } from "../Notice";
import { Select } from "../Select";
import { Unfold } from "../Unfold";
import { Empty, PanelSkeleton } from "./ui";

/** The homes the person can open, one at a time: its rooms, with the devices of each (ADR-0309). */
export default function HomePanel() {
  const t = useTranslations("homes");
  const tc = useTranslations();
  const { home: asked } = usePanelRoute("home");
  const homes = useHomes();
  if (homes.isError && !homes.data) return <Alert color="red">{errorMessage(homes.error, tc)}</Alert>;
  if (!homes.data) return <PanelSkeleton />;
  const home = homes.data.find((h) => h.id === asked) ?? homes.data[0];
  if (!home) return <NoHome />;
  return (
    <div className="flex flex-col gap-5">
      {asked && asked !== home.id && <Notice tone="warn">{t("notOpen")}</Notice>}
      <OneHome key={home.id} home={home} homes={homes.data} />
    </div>
  );
}

/** Nothing connected yet: what it is for, and the button that begins. */
function NoHome() {
  const t = useTranslations("homes");
  const tips = useTranslations("tips.home");
  const [connecting, setConnecting] = useState(false);
  return (
    <div className="mx-auto flex max-w-[520px] flex-col items-center gap-3 py-10 text-center">
      <span className="grid size-14 place-items-center rounded-2xl bg-[color-mix(in_srgb,var(--accent)_14%,transparent)] text-accent">
        <IconHome size={28} stroke={1.5} aria-hidden="true" />
      </span>
      <h3 className="m-0 text-base font-semibold">{t("empty.title")}</h3>
      <p className="m-0 text-sm text-muted">{t("empty.body")}</p>
      <Explained info={tips("connect")}>
        <Button
          leftSection={<IconPlugConnected size={16} aria-hidden="true" />}
          onClick={() => setConnecting(true)}
        >
          {t("empty.connect")}
        </Button>
      </Explained>
      <p className="m-0 text-xs text-muted">{t("empty.others")}</p>
      {connecting && <ConnectWindow home={null} onClose={() => setConnecting(false)} />}
    </div>
  );
}

function OneHome({ home, homes }: { home: ConnectedHome; homes: ConnectedHome[] }) {
  const t = useTranslations("homes");
  const tips = useTranslations("tips.home");
  const go = useUi((s) => s.go);
  const [arranging, setArranging] = useState(false);
  const [window, setWindow] = useState<"settings" | "connect" | "new" | null>(null);
  const manages = mayIn(home, "manage");
  return (
    <>
      <div className="flex flex-wrap items-end gap-2">
        <Select
          className="min-w-0 flex-[1_1_220px] sm:max-w-[320px]"
          label={t("which")}
          allowDeselect={false}
          value={home.id}
          data={homes.map((h) => ({
            value: h.id,
            label: h.name,
            hint: h.owner ? t("of", { name: h.owner }) : undefined,
            icon: <IconHome size={16} aria-hidden="true" />,
          }))}
          actions={[
            {
              label: t("another"),
              icon: <IconHomePlus size={16} aria-hidden="true" />,
              run: () => setWindow("new"),
            },
          ]}
          onChange={(id) => id && go({ panel: "home", home: id })}
        />
        <div className="ms-auto flex flex-wrap gap-2">
          {manages && home.hubs.length > 0 && (
            <Explained info={tips(arranging ? "arranged" : "arrange")}>
              <Button
                variant={arranging ? "filled" : "default"}
                leftSection={
                  arranging ? (
                    <IconCheck size={16} aria-hidden="true" />
                  ) : (
                    <IconLayoutGrid size={16} aria-hidden="true" />
                  )
                }
                onClick={() => setArranging((on) => !on)}
              >
                {t(arranging ? "arranged" : "arrange")}
              </Button>
            </Explained>
          )}
          <Explained info={tips("settings")}>
            <Button
              variant="default"
              leftSection={<IconSettings size={16} aria-hidden="true" />}
              onClick={() => setWindow("settings")}
            >
              {t("settings.open")}
            </Button>
          </Explained>
        </div>
      </div>
      {home.hubs.length === 0 ? (
        <div className="flex flex-col items-start gap-2 rounded-xl border border-dashed border-line p-4">
          <p className="m-0 text-sm text-muted">{t(manages ? "noSystem" : "noSystemSeen")}</p>
          {manages && (
            <Explained info={tips("connect")}>
              <Button
                size="sm"
                leftSection={<IconPlugConnected size={16} aria-hidden="true" />}
                onClick={() => setWindow("connect")}
              >
                {t("connect.open")}
              </Button>
            </Explained>
          )}
        </div>
      ) : (
        <Rooms home={home} arranging={arranging} />
      )}
      {window === "settings" && (
        <HomeSettings home={home} onConnect={() => setWindow("connect")} onClose={() => setWindow(null)} />
      )}
      {window === "connect" && <ConnectWindow home={home} onClose={() => setWindow(null)} />}
      {window === "new" && <NewHome onClose={() => setWindow(null)} />}
    </>
  );
}

function Rooms({ home, arranging }: { home: ConnectedHome; arranging: boolean }) {
  const t = useTranslations("homes");
  const tc = useTranslations();
  const locale = useLocale();
  const read = useHomeDevices(home.id, null, arranging);
  const send = useSend(useCommandIn(home.id));
  const [typed, setTyped] = useState("");
  const [arranged, setArranged] = useState<HomeDevice | null>(null);
  if (read.isError && !read.data) return <Alert color="red">{errorMessage(read.error, tc)}</Alert>;
  if (!read.data) return <PanelSkeleton />;
  const { devices, hubs } = read.data;
  const rooms = roomsOf(devices, typed, locale);
  const drawn = (d: HomeDevice) =>
    arranging ? (
      <ArrangeCard key={d.id} device={d} onOpen={() => setArranged(d)} />
    ) : (
      <DeviceCard key={d.id} device={d} off={null} onSend={(action, value) => send(d, action, value)} />
    );
  return (
    <>
      <HubProblems hubs={hubs} reading={read.isFetching} onAgain={() => void read.refetch()} />
      {arranging && <p className="m-0 text-sm text-muted">{t("arranging")}</p>}
      {devices.length > 0 && (
        <TextInput
          type="search"
          aria-label={t("search")}
          placeholder={t("search")}
          leftSection={<IconSearch size={16} aria-hidden="true" />}
          value={typed}
          onChange={(e) => setTyped(e.currentTarget.value)}
        />
      )}
      {/* Side by side when there is room for two: most rooms have few devices. */}
      <div className="@container">
        <div className={rooms.length > 1 ? "-mb-4 gap-4 @2xl:columns-2" : ""}>
          {rooms.map((room) => (
            <Room key={room.name ?? ""} room={room} alone={rooms.length === 1 && !room.name} draw={drawn} />
          ))}
        </div>
      </div>
      {rooms.length === 0 && hubs.some((h) => !h.problem) && (
        <Empty>{t(devices.length > 0 ? "noMatch" : "noDevice")}</Empty>
      )}
      {!mayIn(home, "command") && devices.length > 0 && (
        <p className="m-0 text-xs text-muted">{t("onlySee")}</p>
      )}
      {arranged && (
        <ArrangeWindow home={home.id} device={arranged} devices={devices} onClose={() => setArranged(null)} />
      )}
    </>
  );
}

function Room({
  room,
  alone,
  draw,
}: {
  room: HomeRoom;
  /** The only one, and it has no name: the devices need no title. */
  alone: boolean;
  draw: (device: HomeDevice) => React.ReactNode;
}) {
  const t = useTranslations("homes");
  const id = useId();
  const [open, setOpen] = useState(false);
  const on = lit(room.devices);
  return (
    <section
      className={`flex flex-col gap-2.5 ${alone ? "" : "mb-4 break-inside-avoid rounded-2xl border border-line p-3"}`}
      aria-labelledby={alone ? undefined : `${id}-title`}
    >
      {!alone && (
        <div className="flex items-baseline justify-between gap-2">
          <h3 id={`${id}-title`} className="m-0 text-[15px] font-semibold" dir="auto">
            {room.name ?? t("noRoom")}
          </h3>
          {on > 0 && <span className="text-xs text-muted">{t("lit", { count: on })}</span>}
        </div>
      )}
      {room.devices.length > 0 && <ul className={DEVICES}>{room.devices.map(draw)}</ul>}
      {room.more.length > 0 && (
        <>
          <Unfold
            className="self-start"
            open={open}
            onToggle={() => setOpen((o) => !o)}
            controls={`${id}-more`}
          >
            {t("moreSensors", { count: room.more.length })}
          </Unfold>
          {open && (
            <ul id={`${id}-more`} className={DEVICES}>
              {room.more.map(draw)}
            </ul>
          )}
        </>
      )}
    </section>
  );
}
