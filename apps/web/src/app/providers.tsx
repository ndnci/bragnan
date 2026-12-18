"use client";

import { MantineProvider, mergeThemeOverrides } from "@mantine/core";
import { Notifications } from "@mantine/notifications";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useTranslations } from "next-intl";
import { useMemo, useState } from "react";
import { ConfirmHost } from "@/components/Confirm";
import { shouldRetry } from "@/lib/errors";
import { theme } from "@/lib/theme";

export function Providers({ children }: { children: React.ReactNode }) {
  const t = useTranslations("common");
  const noMatch = t("noMatch");
  // A list people pick from is searched by typing, wherever it can get long (AGENTS.md, "Lists"):
  // the default for every Select and MultiSelect. A fixed list of a few options opts out with
  // searchable={false}, so that phones do not open their keyboard for three choices. The list
  // opens on a click, a key or typing, not on focus alone: a field a window focuses first would
  // otherwise cover that window's buttons as soon as it opens.
  const themed = useMemo(
    () =>
      mergeThemeOverrides(theme, {
        components: {
          Select: {
            defaultProps: {
              searchable: true,
              openOnFocus: false,
              nothingFoundMessage: noMatch,
              maxDropdownHeight: 280,
            },
          },
          MultiSelect: {
            defaultProps: {
              searchable: true,
              openOnFocus: false,
              nothingFoundMessage: noMatch,
              maxDropdownHeight: 280,
            },
          },
        },
      }),
    [noMatch],
  );
  const [client] = useState(
    () =>
      new QueryClient({
        defaultOptions: { queries: { refetchOnWindowFocus: false, staleTime: 10_000, retry: shouldRetry } },
      }),
  );
  return (
    <MantineProvider theme={themed} defaultColorScheme="auto">
      <Notifications position="bottom-right" containerWidth={360} zIndex={1000} />
      <ConfirmHost />
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    </MantineProvider>
  );
}
