"use client";

import { useComputedColorScheme } from "@mantine/core";
import { useLocale, useTranslations } from "next-intl";
import { useEffect, useRef, useState } from "react";
import { isCheckSaid, type OutsideCheckId } from "@/lib/robotCheck";

/**
 * The check against robots of an outside service (ADR-0278), in a frame that may load that service and nothing else.
 * `onAnswer` gets null when the answer is too old to be used.
 */
export function OutsideCheck({
  service,
  siteKey,
  onAnswer,
  onFailed,
}: {
  service: OutsideCheckId;
  siteKey: string;
  onAnswer: (answer: string | null) => void;
  onFailed: () => void;
}) {
  const t = useTranslations("robotCheck");
  const locale = useLocale();
  const dark = useComputedColorScheme("dark") === "dark";
  const frame = useRef<HTMLIFrameElement>(null);
  const [height, setHeight] = useState(65);
  useEffect(() => {
    const heard = (e: MessageEvent) => {
      if (e.origin !== window.location.origin || e.source !== frame.current?.contentWindow) return;
      if (!isCheckSaid(e.data)) return;
      const said = e.data;
      if (said.bragnanCheck === "answer") onAnswer(said.answer);
      else if (said.bragnanCheck === "gone") onAnswer(null);
      else if (said.bragnanCheck === "size") setHeight(Math.min(Math.max(said.height, 65), 640));
      else onFailed();
    };
    window.addEventListener("message", heard);
    return () => window.removeEventListener("message", heard);
  }, [onAnswer, onFailed]);
  const asked = new URLSearchParams({ service, key: siteKey, lang: locale, dark: dark ? "1" : "0" });
  return (
    <iframe
      ref={frame}
      title={t("title")}
      src={`/robot-check?${asked}`}
      className="block w-full border-0"
      style={{ height, colorScheme: dark ? "dark" : "light" }}
    />
  );
}
