/** Everything that does not need a tab of its own. */
import { useRouter } from "expo-router";
import { useQuery } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import { usePagesHere } from "@/pages";
import { useMyInvitations } from "@/people";
import { useShared } from "@/spaces";
import { useApi, useApp } from "@/state";
import { useInMenus } from "@/ui/composer/message";
import { Icon } from "@/ui/icons";
import { Row, Screen } from "@/ui/kit";
import { useTheme } from "@/ui/theme";
import { Text } from "@/ui/Text";

export default function More() {
  const tm = useTranslations("memory");
  const ts = useTranslations("settings");
  const ti = useTranslations("shared.imports");
  const tw = useTranslations("shared.waysOut");
  const tb = useTranslations("shared.backups");
  const tn = useTranslations("shared.interpreter");
  const tt = useTranslations("shared.tables");
  const tf = useTranslations("shared.features");
  const tg = useTranslations("shared.pages");
  const te = useTranslations("shared.serverTerminal");
  const tq = useTranslations("shared.spaces");
  const th = useTranslations("shared.homes");
  const theme = useTheme();
  const router = useRouter();
  const api = useApi();
  const { instance } = useApp();
  const me = useQuery({ queryKey: ["me", instance?.id], queryFn: () => unwrap(api.GET("/api/v1/me")) });
  const hidden: string[] = me.data?.user.preferences.hidden_features ?? [];
  const waysOut = useInMenus("ways_out");
  const pages = usePagesHere();
  const shared = useShared();
  const invited = !!useMyInvitations().data?.length;
  const items = [
    ...(pages ? [{ icon: "pages" as const, label: tg("menu"), go: () => router.push("/pages") }] : []),
    // Somebody who is invited into their first space finds the invitation there.
    ...(shared?.spaces.length || invited
      ? [{ icon: "people" as const, label: tq("title"), go: () => router.push("/spaces") }]
      : []),
    // An older instance has none, and an administrator can turn them off.
    ...(me.data?.features?.includes("tables") && !hidden.includes("tables")
      ? [{ icon: "table" as const, label: tt("title"), go: () => router.push("/tables") }]
      : []),
    // Out of the menus until the person shows it, in their features.
    ...(me.data?.features?.includes("home") && !hidden.includes("home")
      ? [{ icon: "home" as const, label: th("title"), go: () => router.push("/home") }]
      : []),
    { icon: "memory", label: tm("title"), go: () => router.push("/memory") },
    ...(me.data?.features?.includes("interpreter") && !hidden.includes("interpreter")
      ? [{ icon: "language" as const, label: tn("title"), go: () => router.push("/interpreter") }]
      : []),
    { icon: "download", label: ti("title"), go: () => router.push("/import") },
    ...(waysOut ? [{ icon: "wayOut" as const, label: tw("title"), go: () => router.push("/ways-out") }] : []),
    { icon: "history", label: tb("title"), go: () => router.push("/backups") },
    // An older instance does not say what it can do to everybody.
    ...(me.data?.user.preferences.hidden_features
      ? [{ icon: "features" as const, label: tf("tab"), go: () => router.push("/features") }]
      : []),
    ...(me.data?.features?.includes("server_terminal") && me.data.role.capabilities.includes("server")
      ? [{ icon: "terminal" as const, label: te("title"), go: () => router.push("/terminal") }]
      : []),
    { icon: "settings", label: ts("title"), go: () => router.push("/settings") },
  ] as const;
  return (
    <Screen>
      {items.map((i) => (
        <Row key={i.label} onPress={i.go} accessibilityLabel={i.label}>
          <Icon name={i.icon} color={theme.accent} />
          <Text style={{ color: theme.text, fontSize: 17 }}>{i.label}</Text>
        </Row>
      ))}
    </Screen>
  );
}
