import { Text } from "react-native";
import { Tabs } from "expo-router";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { useTranslations } from "use-intl";
import { NoticeBanner } from "@/ui/NoticeBanner";
import { Icon, type IconName } from "@/ui/icons";
import { useTheme } from "@/ui/theme";

const tabs: IconName[] = ["chat", "inbox", "tasks", "files", "more"];

export default function TabsLayout() {
  const t = useTranslations("tabs");
  const theme = useTheme();
  const { bottom } = useSafeAreaInsets();
  return (
    <>
      <NoticeBanner />
      <Tabs
        screenOptions={{
          headerStyle: { backgroundColor: theme.surface },
          headerTintColor: theme.text,
          // High enough for a name on two lines: some languages have no short word for a tab.
          tabBarStyle: {
            backgroundColor: theme.surface,
            borderTopColor: theme.line,
            height: 68 + bottom,
            paddingTop: 4,
          },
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
              tabBarIcon: ({ color }) => <Icon name={name} color={color} />,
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
    </>
  );
}
