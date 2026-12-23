"use client";

import { DirectionProvider, MantineProvider } from "@mantine/core";
import { Notifications } from "@mantine/notifications";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useState } from "react";
import { ConfirmHost } from "@/components/Confirm";
import { shouldRetry } from "@/lib/errors";
import { theme } from "@/lib/theme";

export function Providers({ dir, children }: { dir: "ltr" | "rtl"; children: React.ReactNode }) {
  const [client] = useState(
    () =>
      new QueryClient({
        defaultOptions: { queries: { refetchOnWindowFocus: false, staleTime: 10_000, retry: shouldRetry } },
      }),
  );
  return (
    <DirectionProvider initialDirection={dir}>
      <MantineProvider theme={theme} defaultColorScheme="auto">
        {/* What a notice or a question shows may ask the server: they are inside too. */}
        <QueryClientProvider client={client}>
          <Notifications position="bottom-right" containerWidth={360} zIndex={1000} />
          <ConfirmHost />
          {children}
        </QueryClientProvider>
      </MantineProvider>
    </DirectionProvider>
  );
}
