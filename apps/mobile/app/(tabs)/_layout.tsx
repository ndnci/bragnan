import { useColorScheme, View } from "react-native";
import { Tabs } from "expo-router";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { useTranslations } from "use-intl";
import { useInboxCount } from "@/board";
import { useChoices } from "@/phone";
import { Guide } from "@/ui/Guide";
import { places } from "@/ui/guideSteps";
import { NoticeBanner } from "@/ui/NoticeBanner";
import { Icon, type IconName } from "@/ui/icons";
import { useApp } from "@/state";
import { LeaveDemo } from "@/ui/Demo";
import { useTheme } from "@/ui/theme";
import { MORNING_FOOT } from "@/presence/Morning";
import { Text } from "@/ui/Text";
import { ZoneQuestion } from "@/ui/ZoneQuestion";

const tabs: IconName[] = ["chat", "inbox", "tasks", "files", "more"];

export default function TabsLayout() {
  const t = useTranslations("tabs");
  const theme = useTheme();
  const morning = useColorScheme() !== "dark";
  const { bottom } = useSafeAreaInsets();
  const { demo } = useApp();
  const inbox = useInboxCount().data;
  const waiting = (inbox?.pending_approvals ?? 0) + (inbox?.pending_proposals ?? 0) + (inbox?.unread ?? 0);
  // Icons alone, unless the person wants their names (Settings). A screen reader says them anyway.
  const named = useChoices()?.tabNames ?? false;
  // With names, high enough for two lines: some languages have no short word for a tab.
  const height = named ? 68 : 54;
  const bar = {
    backgroundColor: theme.bg,
    borderTopColor: theme.line,
    height: height + bottom,
    paddingTop: named ? 4 : 6,
  };
  return (
    <View style={{ flex: 1, backgroundColor: theme.bg }}>
      <NoticeBanner />
      <ZoneQuestion />
      <Tabs
        screenOptions={{
          headerStyle: { backgroundColor: theme.bg },
          headerShadowVisible: false,
          headerTintColor: theme.text,
          headerRight: demo
            ? () => (
                <View style={{ marginEnd: 12 }}>
                  <LeaveDemo />
                </View>
              )
            : undefined,
          tabBarShowLabel: named,
          // The keyboard leaves little room: it is for what the person writes about.
          tabBarHideOnKeyboard: true,
          tabBarStyle: bar,
          tabBarActiveTintColor: theme.accent,
          tabBarInactiveTintColor: theme.muted,
          sceneStyle: { backgroundColor: theme.bg },
        }}
      >
        {tabs.map((name) => (
          <Tabs.Screen
            key={name}
            name={name}
            options={{
              title: t(name),
              tabBarAccessibilityLabel: t(name),
              // The home screen is the sphere's from edge to edge.
              headerShown: name !== "chat",
              // Its sky goes on under the bar.
              ...(name === "chat" &&
                morning && {
                  tabBarStyle: { ...bar, backgroundColor: MORNING_FOOT, borderTopColor: MORNING_FOOT },
                }),
              tabBarBadge: name === "inbox" && waiting > 0 ? waiting : undefined,
              tabBarBadgeStyle: { backgroundColor: theme.accent, color: theme.accentText },
              tabBarIcon: ({ color }) => (
                <View ref={name === "inbox" ? places.inbox : undefined} collapsable={false}>
                  <Icon name={name} color={color} />
                </View>
              ),
              tabBarLabel: ({ color }) => (
                <Text
                  numberOfLines={2}
                  maxFontSizeMultiplier={1.2}
                  style={{ color, fontSize: 11, lineHeight: 13, fontWeight: "600", textAlign: "center" }}
                >
                  {t(name)}
                </Text>
              ),
            }}
          />
        ))}
      </Tabs>
      {/* Where the bar is, for the guide. */}
      <View
        ref={places.tabs}
        collapsable={false}
        pointerEvents="none"
        style={{ position: "absolute", left: 8, right: 8, bottom, height }}
      />
      <Guide />
    </View>
  );
}
