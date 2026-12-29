"use client";

import { DirectionProvider, MantineProvider } from "@mantine/core";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useState } from "react";
import { shouldRetry } from "@/lib/errors";
import { theme } from "@/lib/theme";

export function Providers({ dir, children }: { dir: "ltr" | "rtl"; children: React.ReactNode }) {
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
      <MantineProvider theme={theme} defaultColorScheme="auto">
        <QueryClientProvider client={client}>{children}</QueryClientProvider>
      </MantineProvider>
    </DirectionProvider>
  );
}
