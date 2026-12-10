import { Redirect, Tabs } from "expo-router";
import { useTranslations } from "use-intl";
import { NoticeBanner } from "@/ui/NoticeBanner";
import { useApp } from "@/state";
import { useTheme } from "@/ui/theme";

export default function TabsLayout() {
  const t = useTranslations("tabs");
  const theme = useTheme();
  const { ready, instance } = useApp();
  if (ready && !instance) return <Redirect href="/connect" />;
  return (
    <>
      <NoticeBanner />
      <Tabs
        screenOptions={{
          headerStyle: { backgroundColor: theme.surface },
          headerTintColor: theme.text,
          tabBarStyle: { backgroundColor: theme.surface, borderTopColor: theme.line },
          tabBarActiveTintColor: theme.accent,
          tabBarInactiveTintColor: theme.muted,
          tabBarIconStyle: { display: "none" },
          tabBarLabelStyle: { fontSize: 13, fontWeight: "600" },
          sceneStyle: { backgroundColor: theme.bg },
        }}
      >
        <Tabs.Screen name="chat" options={{ title: t("chat") }} />
        <Tabs.Screen name="inbox" options={{ title: t("inbox") }} />
        <Tabs.Screen name="tasks" options={{ title: t("tasks") }} />
        <Tabs.Screen name="files" options={{ title: t("files") }} />
        <Tabs.Screen name="more" options={{ title: t("more") }} />
      </Tabs>
    </>
  );
}
