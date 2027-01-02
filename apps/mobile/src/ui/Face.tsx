/** A person, as everywhere on the web: their picture, else their drawn avatar, else their initials. Their name is next to it. */
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { Image, StyleSheet, View } from "react-native";
import { SvgXml } from "react-native-svg";
import { initials, isDrawn } from "@bragnan/client/faces";
import type { PersonLook } from "@bragnan/client/turns";
import { useApp } from "@/state";
import { FACES } from "./faces";
import { Text } from "./Text";
import { mix, useTheme } from "./theme";

/** The access of this phone lasts a few minutes: it is asked for again before that. */
const ACCESS_MS = 2 * 60_000;

export function Face({ name, look, size = 32 }: { name: string; look?: PersonLook | null; size?: number }) {
  const theme = useTheme();
  const { instance, session } = useApp();
  /** A picture that cannot be read falls back to the initials. */
  const [broken, setBroken] = useState<string | null>(null);
  const picture =
    session && look?.picture_url?.startsWith("/") && look.picture_url !== broken ? look.picture_url : null;
  // In what is asked, never in the address, and never kept.
  const access = useQuery({
    queryKey: ["pictures", instance?.id, "access"],
    enabled: !!picture,
    staleTime: ACCESS_MS,
    gcTime: 0,
    queryFn: () => session!.accessToken(),
  });
  const round = { width: size, height: size, borderRadius: size / 2 };
  const hidden = {
    accessibilityElementsHidden: true,
    importantForAccessibility: "no-hide-descendants",
  } as const;
  if (picture && access.data)
    return (
      <Image
        {...hidden}
        source={{
          // Always an address of the instance: the access goes nowhere else.
          uri: `${session!.instance.url}${picture}`,
          headers: { authorization: `Bearer ${access.data}` },
        }}
        onError={() => setBroken(picture)}
        style={round}
      />
    );
  if (!picture && isDrawn(look?.drawn))
    return (
      <View {...hidden} style={[round, styles.drawn]}>
        <SvgXml xml={FACES[look.drawn]!} width={size} height={size} />
      </View>
    );
  return (
    <View
      {...hidden}
      style={[round, styles.letters, { backgroundColor: mix(theme.accent, theme.surface, 0.16) }]}
    >
      <Text
        allowFontScaling={false}
        style={{
          color: theme.accent,
          fontSize: Math.max(10, Math.round(size * 0.4)),
          lineHeight: Math.round(size * 0.6),
          fontWeight: "600",
        }}
      >
        {initials(name)}
      </Text>
    </View>
  );
}

const styles = StyleSheet.create({
  drawn: { overflow: "hidden" },
  letters: { alignItems: "center", justifyContent: "center" },
});
