import "@/intl"; // first: the texts need it
import { useEffect, useState, type ReactNode } from "react";
import { View } from "react-native";
import { Stack, useRouter } from "expo-router";
import { NavigationBar } from "expo-navigation-bar";
import { StatusBar } from "expo-status-bar";
import { useFonts } from "expo-font";
import * as Notifications from "expo-notifications";
import { QueryClient, QueryClientProvider, useQuery } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import { Accented } from "@/accent";
import { useLive } from "@/board";
import { useFirstPageKept } from "@/layout";
import { AppProvider, useApp } from "@/state";
import { I18n } from "@/i18n";
import { LeaveDemo } from "@/ui/Demo";
import { INTER } from "@/ui/fonts";
import { useTheme } from "@/ui/theme";
import { GlanceKeeper } from "@/glance/GlanceKeeper";
import { HealthSender } from "@/health/HealthSender";
import { WakeWatcher } from "@/ui/wake/WakeWatcher";

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

// Notifications that arrive while the app is open are shown too; they carry no content anyway.
Notifications.setNotificationHandler({
  handleNotification: async () => ({
    shouldShowBanner: true,
    shouldShowList: true,
    shouldPlaySound: false,
    shouldSetBadge: false,
  }),
});

export default function Root() {
  const [qc] = useState(
    () => new QueryClient({ defaultOptions: { queries: { retry: 1, staleTime: 15_000 } } }),
  );
  return (
    <QueryClientProvider client={qc}>
      <AppProvider>
        <Accented>
          <Localized>
            <Navigation />
          </Localized>
        </Accented>
      </AppProvider>
    </QueryClientProvider>
  );
}

/** The person's language on the instance, once known. */
function Localized({ children }: { children: ReactNode }) {
  const { api, instance } = useApp();
  const me = useQuery({
    queryKey: ["me", instance?.id],
    queryFn: () => unwrap(api!.GET("/api/v1/me")),
    enabled: !!api,
  });
  return <I18n locale={me.data?.user.locale}>{children}</I18n>;
}

function Navigation() {
  const t = useTranslations();
  const theme = useTheme();
  const router = useRouter();
  const { ready, instance, instances, use, demo } = useApp();

  // Opening a notification: switch to its instance and show its subject (ADR-0068), or the inbox
  // when it names none (an older instance).
  useEffect(() => {
    const sub = Notifications.addNotificationResponseReceivedListener((r) => {
      const data = r.notification.request.content.data as
        { instance?: unknown; subject?: unknown } | undefined;
      const target = instances.find((i) => i.id === data?.instance);
      const subject = typeof data?.subject === "string" && UUID.test(data.subject) ? data.subject : null;
      void (target ? use(target.id) : Promise.resolve()).then(() => {
        router.push("/inbox");
        if (subject) router.push({ pathname: "/subject/[id]", params: { id: subject } });
      });
    });
    return () => sub.remove();
  }, [instances, use, router]);

  // They are in the app: read in a moment. Without them, the phone's own font does.
  const [fonts, noFonts] = useFonts(INTER);
  // A link can open any screen: none is shown before the phone knows its instances.
  if (!ready || !(fonts || noFonts)) {
    return <View style={{ flex: 1, backgroundColor: theme.bg }} />;
  }
  return (
    <>
      <StatusBar style="auto" />
      <NavigationBar style="auto" />
      <Stack
        screenOptions={{
          headerStyle: { backgroundColor: theme.bg },
          headerShadowVisible: false,
          headerTintColor: theme.text,
          headerTitleStyle: { fontFamily: "Inter-SemiBold" },
          contentStyle: { backgroundColor: theme.bg },
          // On every screen, at the same place.
          headerRight: demo ? () => <LeaveDemo /> : undefined,
        }}
      >
        <Stack.Screen name="index" options={{ headerShown: false }} />
        <Stack.Screen name="connect" options={{ title: t("connect.title") }} />
        <Stack.Screen name="privacy" options={{ title: t("privacy.title") }} />
        {/* These read an instance: without one, also right after the last is forgotten, pair first. */}
        <Stack.Protected guard={!!instance} redirectTo="connect">
          <Stack.Screen name="(tabs)" options={{ headerShown: false }} />
          <Stack.Screen name="memory" options={{ title: t("memory.title") }} />
          <Stack.Screen name="tables" options={{ title: t("shared.tables.title") }} />
          <Stack.Screen name="table/[id]" options={{ title: "" }} />
          <Stack.Screen name="home" options={{ title: t("shared.homes.title") }} />
          <Stack.Screen name="pages" options={{ title: t("shared.pages.title") }} />
          <Stack.Screen name="page/[id]" options={{ title: "" }} />
          <Stack.Screen name="spaces" options={{ title: t("shared.spaces.title") }} />
          <Stack.Screen name="thread/[id]" options={{ title: "" }} />
          <Stack.Screen name="backups" options={{ title: t("shared.backups.title") }} />
          <Stack.Screen name="terminal" options={{ title: t("shared.serverTerminal.title") }} />
          <Stack.Screen name="settings" options={{ title: t("settings.title") }} />
          <Stack.Screen name="layouts" options={{ title: t("shared.layout.label") }} />
          <Stack.Screen name="layout-make" options={{ title: t("shared.layout.make.title") }} />
          <Stack.Screen name="interpreter" options={{ title: t("shared.interpreter.title") }} />
          <Stack.Screen name="import" options={{ title: t("shared.imports.tab") }} />
          <Stack.Screen name="health" options={{ title: t("shared.health.title") }} />
          <Stack.Screen name="outside" options={{ title: t("outside.title") }} />
          <Stack.Screen name="features" options={{ title: t("shared.features.tab") }} />
          <Stack.Screen name="ways-out" options={{ title: t("shared.waysOut.title") }} />
          <Stack.Screen name="file/[id]" options={{ title: "" }} />
          <Stack.Screen name="file/notes/[id]" options={{ title: "" }} />
          <Stack.Screen name="answer/[id]" options={{ title: "" }} />
          <Stack.Screen name="subject/[id]" options={{ title: "" }} />
        </Stack.Protected>
      </Stack>
      {instance && <Live />}
      {instance && !demo && <WakeWatcher />}
      {instance && !demo && <HealthSender />}
      {instance && !demo && <GlanceKeeper />}
    </>
  );
}

/** One stream for every screen of the instance in use. */
function Live() {
  useLive();
  useFirstPageKept();
  return null;
}
