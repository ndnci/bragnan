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
};

export const OTHER_CHAT_ICON: Icon = IconMessageCircle;

/** What to send in the chat to link it, with the code in place. */
export function linkText(app: Pick<ChatApp, "link">, code: string): string {
  return app.link.replace("{code}", code);
}

/** The chat apps people can link here, and the ones this server could still add. */
export function split(apps: ChatApp[]): { linkable: ChatApp[]; others: ChatApp[] } {
  const talking = apps.filter((a) => a.two_way);
  return {
    linkable: talking.filter((a) => a.configured),
    others: talking.filter((a) => !a.configured),
  };
}
