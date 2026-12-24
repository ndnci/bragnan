import type { Component } from "vue";
import {
  IconApi,
  IconBook,
  IconBrain,
  IconBrandGithub,
  IconCpu,
  IconDevices,
  IconListCheck,
  IconPackageImport,
  IconPlayerPlay,
  IconRocket,
  IconServer2,
  IconShieldLock,
} from "@tabler/icons-vue";

/** Tabler icons for Markdown pages (`<Icon name="…" />`), home feature cards and hero buttons. */
export const ICONS: Record<string, Component> = {
  api: IconApi,
  book: IconBook,
  brain: IconBrain,
  github: IconBrandGithub,
  cpu: IconCpu,
  devices: IconDevices,
  "list-check": IconListCheck,
  "package-import": IconPackageImport,
  play: IconPlayerPlay,
  rocket: IconRocket,
  server: IconServer2,
  "shield-lock": IconShieldLock,
};
