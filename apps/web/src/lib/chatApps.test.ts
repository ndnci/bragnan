import { IconBrandTelegram, IconMessageCircle } from "@tabler/icons-react";
import { describe, expect, it } from "vitest";
import type { ChatApp } from "./api";
import { CHAT_ICONS, linkText, OTHER_CHAT_ICON, split } from "./chatApps";

const app = (id: string, configured: boolean, two_way = true): ChatApp => ({
  id,
  title: id,
  configured,
  two_way,
  confirmed: true,
  address: null,
  link: "/start {code}",
  stop: "/unlink",
  groups: false,
  topics: "",
  connect: "",
  window_hours: null,
  setting: id,
});

describe("chat apps", () => {
  it("have their logo, or a speech bubble", () => {
    expect(CHAT_ICONS.telegram).toBe(IconBrandTelegram);
    expect(CHAT_ICONS.carrier_pigeon ?? OTHER_CHAT_ICON).toBe(IconMessageCircle);
  });

  it("say what to send with the code in place", () => {
    expect(linkText(app("telegram", true), "ABCD2345")).toBe("/start ABCD2345");
    expect(linkText({ link: "link {code}" }, "ABCD2345")).toBe("link ABCD2345");
  });

  it("are linkable when set up here, and others are the ones the server could add", () => {
    const { linkable, others, notifying } = split([
      app("telegram", true),
      app("whatsapp", false),
      app("ntfy", true, false),
      app("gotify", false, false),
    ]);
    expect(linkable.map((a) => a.id)).toEqual(["telegram"]);
    expect(others.map((a) => a.id)).toEqual(["whatsapp"]);
    // Only receive notifications: a destination, never a code.
    expect(notifying.map((a) => a.id)).toEqual(["ntfy"]);
  });
});
