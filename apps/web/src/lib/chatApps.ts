import {
  IconBrandDiscord,
  IconBrandGoogle,
  IconBrandLine,
  IconBrandMatrix,
  IconBrandMessenger,
  IconBrandSlack,
  IconBrandTeams,
  IconBrandTelegram,
  IconBrandViber,
  IconBrandSignal,
  IconHash,
  IconAt,
  IconBrandNextcloud,
  IconBubbleText,
  IconFeather,
  IconBrandWechat,
  IconBrandDingtalk,
  IconBell,
  IconBellRinging,
  IconSend,
  IconWebhook,
  IconBrandWhatsapp,
  IconBrandZulip,
  IconDeviceMobileMessage,
  IconMessageCircle,
  IconMessages,
  IconRocket,
  type Icon,
} from "@tabler/icons-react";
import type { ChatApp } from "./api";

/** The logo of each chat app the server knows (`GET /chats/channels`); `OTHER_CHAT_ICON` otherwise. */
export const CHAT_ICONS: Partial<Record<string, Icon>> = {
  telegram: IconBrandTelegram,
  whatsapp: IconBrandWhatsapp,
  discord: IconBrandDiscord,
  slack: IconBrandSlack,
  // Mattermost and Rocket.Chat have no logo in the icon set.
  mattermost: IconMessages,
  rocket_chat: IconRocket,
  zulip: IconBrandZulip,
  matrix: IconBrandMatrix,
  teams: IconBrandTeams,
  google_chat: IconBrandGoogle,
  messenger: IconBrandMessenger,
  line: IconBrandLine,
  viber: IconBrandViber,
  sms: IconDeviceMobileMessage,
  signal: IconBrandSignal,
  irc: IconHash,
  xmpp: IconAt,
  nextcloud_talk: IconBrandNextcloud,
  // Zalo and Feishu have no logo in the icon set; WeCom is WeChat's app for organizations.
  zalo: IconBubbleText,
  feishu: IconFeather,
  wecom: IconBrandWechat,
  dingtalk: IconBrandDingtalk,
  // Apps that only receive notifications (ADR-0106); none of them has a logo in the icon set.
  ntfy: IconBell,
  gotify: IconBellRinging,
  pushover: IconSend,
  webhook: IconWebhook,
};

export const OTHER_CHAT_ICON: Icon = IconMessageCircle;

/** What to send in the chat to link it, with the code in place. */
export function linkText(app: Pick<ChatApp, "link">, code: string): string {
  return app.link.replace("{code}", code);
}

/**
 * The chat apps people can link here, the ones this server could still add, and the apps of this
 * server that only receive notifications, where people give a destination instead of a code.
 */
export function split(apps: ChatApp[]): { linkable: ChatApp[]; others: ChatApp[]; notifying: ChatApp[] } {
  const talking = apps.filter((a) => a.two_way);
  return {
    linkable: talking.filter((a) => a.configured),
    others: talking.filter((a) => !a.configured),
    notifying: apps.filter((a) => !a.two_way && a.configured),
  };
}

/** The apps whose destination has its own words; another one (a newer server) gets general ones. */
export const DESTINATION_APPS = ["ntfy", "gotify", "pushover", "webhook"] as const;

/** Destinations that are secrets in themselves (a topic anyone could read, a token) are hidden as typed. */
export const SECRET_DESTINATIONS: readonly string[] = ["ntfy", "gotify"];
