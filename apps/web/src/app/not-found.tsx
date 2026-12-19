import { IconMapPinOff } from "@tabler/icons-react";
import { getTranslations } from "next-intl/server";

const base = process.env.NEXT_PUBLIC_BASE_PATH ?? "";

/** An address the app does not have. */
export default async function NotFound() {
  const t = await getTranslations("notFound");
  return (
    <main className="grid min-h-dvh place-items-center px-5 text-center">
      <div className="flex max-w-sm flex-col items-center gap-3">
        <IconMapPinOff size={44} stroke={1.3} className="text-accent" aria-hidden="true" />
        <h1 className="m-0 text-2xl font-semibold tracking-tight">{t("title")}</h1>
        <p className="m-0 text-sm text-muted">{t("body")}</p>
        {/* A full load: this page may come from a server that knows nothing of the person. */}
        <a
          href={`${base}/`}
          className="mt-2 rounded-xl border border-line bg-surface px-4 py-2 text-sm font-medium text-ink no-underline hover:border-accent"
        >
          {t("home")}
        </a>
      </div>
    </main>
  );
}
