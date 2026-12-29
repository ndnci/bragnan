"use client";

import { Button } from "@mantine/core";
import { IconCloudOff } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { Component, useEffect, type ReactNode } from "react";
import { useOnline } from "@/lib/online";

/** Whether the files of a screen did not come, rather than the screen being wrong. */
export const isMissing = (error: unknown) =>
  error instanceof Error &&
  (error.name === "ChunkLoadError" || /^(?:Failed to load|Loading) chunk/.test(error.message));

/** A screen whose files cannot be read says so in its window; the rest of the app stays. */
export class Loaded extends Component<{ children: ReactNode }, { error: unknown }> {
  override state: { error: unknown } = { error: null };
  static getDerivedStateFromError(error: unknown) {
    return { error };
  }
  override render() {
    const { error } = this.state;
    if (error === null) return this.props.children;
    if (!isMissing(error)) throw error;
    return <NotLoaded />;
  }
}

function NotLoaded() {
  const t = useTranslations("panel.notLoaded");
  const online = useOnline();
  // The files are asked for again with the page: the browser remembers that they did not come.
  const reload = () => window.location.reload();
  useEffect(() => {
    window.addEventListener("online", reload);
    return () => window.removeEventListener("online", reload);
  }, []);
  return (
    <div className="flex flex-col items-center gap-3 px-6 py-12 text-center" role="status">
      <IconCloudOff size={40} stroke={1.3} className="text-accent" aria-hidden="true" />
      <h3 className="text-base font-semibold">{t(online ? "title" : "offlineTitle")}</h3>
      <p className="max-w-md text-sm text-muted">{t(online ? "body" : "offlineBody")}</p>
      {online && (
        <Button variant="light" onClick={reload}>
          {t("retry")}
        </Button>
      )}
    </div>
  );
}
