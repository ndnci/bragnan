/** A QR code on a page: an address or some words, drawn on the phone and sent nowhere. */
import { useMemo } from "react";
import { Linking, StyleSheet, View } from "react-native";
import Svg, { Path, Rect } from "react-native-svg";
import QRCode from "qrcode";
import { useTranslations } from "use-intl";
import { MOST_QR, siteAddress } from "@bragnan/client/pages";
import { siteOf } from "@bragnan/client/views";
import { Field, LinkText, Note } from "../kit";
import type { Part } from "./fields";

/** The white around it, in squares: a reader needs some. */
const QUIET = 2;

/** One path for all its squares, and how many there are on a side; nothing when it holds too much. */
function drawn(text: string): { side: number; path: string } | null {
  try {
    const { modules } = QRCode.create(text, {});
    let path = "";
    for (let y = 0; y < modules.size; y++)
      for (let x = 0; x < modules.size; x++) if (modules.get(y, x)) path += `M${x} ${y}h1v1h-1z`;
    return { side: modules.size, path };
  } catch {
    return null;
  }
}

export function QrTile({ text }: { text: string }) {
  const t = useTranslations("shared.pages.tile");
  const code = useMemo(() => drawn(text), [text]);
  const site = /^https?:/i.test(text) ? siteAddress(text) : null;
  return (
    <View style={styles.all}>
      {code && (
        <View accessible accessibilityRole="image" accessibilityLabel={t("qrAlt")} style={styles.code}>
          <Svg
            width="100%"
            height="100%"
            viewBox={`${-QUIET} ${-QUIET} ${code.side + 2 * QUIET} ${code.side + 2 * QUIET}`}
          >
            <Rect
              x={-QUIET}
              y={-QUIET}
              width={code.side + 2 * QUIET}
              height={code.side + 2 * QUIET}
              fill="#fff"
            />
            <Path d={code.path} fill="#000" />
          </Svg>
        </View>
      )}
      {site ? (
        <LinkText label={siteOf(site)} onPress={() => void Linking.openURL(site)} />
      ) : (
        <Note>{text}</Note>
      )}
    </View>
  );
}

export function QrField({ config, onChange }: Part) {
  const t = useTranslations("shared.pages.tile");
  return (
    <View style={{ gap: 6 }}>
      <Field
        multiline
        label={t("qr")}
        maxLength={MOST_QR}
        autoCapitalize="none"
        value={config.text ?? ""}
        onChangeText={(text) => onChange({ text })}
      />
      <Note>{t("qrAbout")}</Note>
    </View>
  );
}

const styles = StyleSheet.create({
  all: { alignItems: "center", gap: 8 },
  code: { width: 220, height: 220, borderRadius: 12, overflow: "hidden" },
});
