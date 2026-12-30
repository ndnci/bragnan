"use client";

import { DirectionProvider, MantineProvider } from "@mantine/core";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useMemo, useState } from "react";
import type { Accent } from "@bragnan/client/accents";
import { Accented } from "@/lib/accent";
import { shouldRetry } from "@/lib/errors";
import { themeOf } from "@/lib/theme";

export function Providers({
  dir,
  accent,
  children,
}: {
  dir: "ltr" | "rtl";
  /** The colour this browser had last. */
  accent?: string;
  children: React.ReactNode;
}) {
  const [client] = useState(
    () =>
      new QueryClient({
        defaultOptions: {
          queries: {
            refetchOnWindowFocus: false,
            staleTime: 10_000,
            retry: shouldRetry,
            // Asked even without a connection: this device may have a copy (lib/offline). Tried again once it is back.
            networkMode: "offlineFirst",
          },
        },
      }),
  );
  return (
    <DirectionProvider initialDirection={dir}>
      <QueryClientProvider client={client}>
        <Accented first={accent}>{(shown) => <Themed accent={shown}>{children}</Themed>}</Accented>
      </QueryClientProvider>
    </DirectionProvider>
  );
}

function Themed({ accent, children }: { accent: Accent; children: React.ReactNode }) {
  const theme = useMemo(() => themeOf(accent), [accent]);
  return (
    <MantineProvider theme={theme} defaultColorScheme="auto">
      {children}
    </MantineProvider>
  );
}
