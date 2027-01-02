"use client";

import { Button, Switch, TextInput, UnstyledButton } from "@mantine/core";
import { IconDoor, IconEyeOff, IconPencil } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { createElement, useState } from "react";
import { roomNames, type HomeDevice } from "@bragnan/client/home";
import { useArrangeDevice } from "@/lib/home";
import { fieldErrors } from "@/lib/errors";
import { FormActions, FormModal } from "../FormModal";
import { useNotify } from "../panels/ui";
import { Select } from "../Select";
import { iconOf } from "./DeviceCard";

/** A device while the home is arranged: pressing it opens what can be changed, and commands nothing. */
export function ArrangeCard({ device, onOpen }: { device: HomeDevice; onOpen: () => void }) {
  const t = useTranslations("homes.device");
  return (
    <li data-testid="home-device" data-device={device.id} className="min-w-0">
      <UnstyledButton
        className={`flex h-full w-full items-center gap-2.5 rounded-xl border border-dashed border-line p-2.5 transition-colors hover:bg-[color-mix(in_srgb,var(--accent)_8%,transparent)] ${
          device.hidden ? "opacity-55" : ""
        }`}
        aria-label={t("open", { name: device.name })}
        onClick={onOpen}
      >
        <span className="grid size-8 shrink-0 place-items-center rounded-full bg-[color-mix(in_srgb,var(--accent)_14%,transparent)] text-accent">
          {createElement(iconOf(device), { size: 18, stroke: 1.7, "aria-hidden": true })}
        </span>
        <span className="flex min-w-0 flex-1 flex-col">
          <span className="line-clamp-2 text-sm font-medium [overflow-wrap:anywhere]" dir="auto">
            {device.name}
          </span>
          {device.hidden && <span className="text-xs text-muted">{t("hidden")}</span>}
        </span>
        {createElement(device.hidden ? IconEyeOff : IconPencil, {
          size: 15,
          className: "shrink-0 text-muted",
          "aria-hidden": true,
        })}
      </UnstyledButton>
    </li>
  );
}

/** How a device is called in this home, its room, and whether it is shown: nothing of it changes in its system. */
export function ArrangeWindow({
  home,
  device,
  devices,
  onClose,
}: {
  home: string;
  device: HomeDevice;
  devices: readonly HomeDevice[];
  onClose: () => void;
}) {
  const t = useTranslations("homes.device");
  const tc = useTranslations();
  const notify = useNotify();
  const save = useArrangeDevice(home);
  const systemName = device.own_name ?? device.name;
  // `own_room` is there when this home says the room: what its system says, or nothing.
  const systemRoom = (device.own_room ?? device.room) || null;
  const [name, setName] = useState(device.own_name ? device.name : "");
  const [room, setRoom] = useState(device.room ?? null);
  const [shown, setShown] = useState(!device.hidden);
  const wrong = save.error ? fieldErrors(save.error, tc) : {};
  const rooms = [
    ...new Set([...roomNames(devices), ...(systemRoom ? [systemRoom] : []), ...(room ? [room] : [])]),
  ];
  return (
    <FormModal opened onClose={onClose} title={device.name} size="md">
      <form
        className="flex flex-col gap-4"
        onSubmit={(e) => {
          e.preventDefault();
          const called = name.trim();
          save.mutate(
            {
              device: device.id,
              name: called && called !== systemName ? called : null,
              // As its system says: it then follows what changes there.
              room: room && room !== systemRoom ? room : null,
              hidden: !shown,
            },
            {
              onSuccess: onClose,
              onError: (err) => Object.keys(fieldErrors(err, tc)).length === 0 && notify.error(err),
            },
          );
        }}
      >
        <TextInput
          data-autofocus
          label={t("name")}
          description={t("nameAbout", { name: systemName })}
          placeholder={systemName}
          maxLength={80}
          value={name}
          error={wrong.name}
          onChange={(e) => setName(e.currentTarget.value)}
        />
        <Select
          label={t("room")}
          description={systemRoom ? t("roomAbout", { room: systemRoom }) : t("roomNone")}
          placeholder={t("roomChoose")}
          creatable
          clearable
          value={room}
          error={wrong.room}
          data={rooms.map((r) => ({
            value: r,
            label: r,
            icon: <IconDoor size={16} aria-hidden="true" />,
          }))}
          onChange={setRoom}
        />
        <Switch
          color="accent"
          label={t("shown")}
          description={t("shownAbout")}
          checked={shown}
          onChange={(e) => setShown(e.currentTarget.checked)}
        />
        <FormActions onCancel={onClose}>
          <Button type="submit" loading={save.isPending}>
            {tc("common.save")}
          </Button>
        </FormActions>
      </form>
    </FormModal>
  );
}
