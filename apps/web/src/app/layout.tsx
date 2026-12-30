import type { Metadata, Viewport } from "next";
import { ColorSchemeScript, mantineHtmlProps } from "@mantine/core";
import { direction, type Locale } from "@bragnan/i18n";
import { NextIntlClientProvider } from "next-intl";
import { getLocale, getTimeZone } from "next-intl/server";
import { cookies, headers } from "next/headers";
import { BrowserFormats } from "@/components/BrowserFormats";
import { DemoGate } from "@/components/demo/DemoGate";
import { Hosts } from "@/components/Hosts";
import { Texts } from "@/components/Texts";
import { accentOf } from "@bragnan/client/accents";
import { ACCENT_COOKIE, accentVars } from "@/lib/accentVars";
import { earlyScript } from "@/lib/early";
import { cursorPreloads, cursorImages, pointerScript } from "@/lib/pointer";
import { Providers } from "./providers";
import "./globals.css";

const demo = process.env.NEXT_PUBLIC_BRAGNAN_DEMO === "1";
const base = process.env.NEXT_PUBLIC_BASE_PATH ?? "";

export const metadata: Metadata = {
  title: "Bragnan",
  description:
    "An open-source personal AI that remembers, works, learns and lives on your own infrastructure.",
  applicationName: "Bragnan",
  // Added to the home screen of an iPhone: a full screen of its own, under this name.
  appleWebApp: { capable: true, title: "Bragnan", statusBarStyle: "default" },
  robots: { index: false, follow: false },
};

export const viewport: Viewport = {
  width: "device-width",
  initialScale: 1,
  viewportFit: "cover",
  themeColor: [
    { media: "(prefers-color-scheme: dark)", color: "#0b0d13" },
    { media: "(prefers-color-scheme: light)", color: "#f4f3f9" },
  ],
};

export default async function RootLayout({ children }: { children: React.ReactNode }) {
  const locale = (await getLocale()) as Locale;
  // Set by the proxy with the page's Content-Security-Policy (no proxy in the static demo).
  const nonce = demo ? undefined : ((await headers()).get("x-nonce") ?? undefined);
  const accent = demo ? undefined : (await cookies()).get(ACCENT_COOKIE)?.value;
  return (
    <html
      lang={locale}
      dir={direction(locale)}
      {...mantineHtmlProps}
      style={{ ...cursorImages(base), ...accentVars(accentOf(accent)) } as React.CSSProperties}
    >
      <head>
        <ColorSchemeScript defaultColorScheme="auto" nonce={nonce} />
        <script nonce={nonce} dangerouslySetInnerHTML={{ __html: pointerScript }} />
        {!demo && <script nonce={nonce} dangerouslySetInnerHTML={{ __html: earlyScript }} />}
        {cursorPreloads(base).map((p) => (
          <link key={p.href} rel="preload" as="image" href={p.href} imageSrcSet={p.srcSet} />
        ))}
      </head>
      <body>
        <BrowserFormats locale={locale}>
          {demo ? (
            <NextIntlClientProvider>
              <Providers dir={direction(locale)}>
                <DemoGate>{children}</DemoGate>
              </Providers>
            </NextIntlClientProvider>
          ) : (
            <Texts locale={locale} timeZone={await getTimeZone()}>
              <Providers dir={direction(locale)} accent={accent}>
                <Hosts />
                {children}
              </Providers>
            </Texts>
          )}
        </BrowserFormats>
      </body>
    </html>
  );
}
