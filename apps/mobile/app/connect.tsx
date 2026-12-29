/**
 * Pairing: scan the code the web app shows, paste its link, or type the address and the code and
 * compare the instance key by eye. The code is only sent once the instance proved its key. A link that
 * opened the app pairs nothing by itself: a page or a message may have made it, so the person sees where
 * it leads and accepts first.
 */
import { useEffect, useRef, useState } from "react";
import { Image, StyleSheet, View } from "react-native";
import { CameraView, useCameraPermissions } from "expo-camera";
import * as Device from "expo-device";
import { useLocalSearchParams, useRouter } from "expo-router";
import { useTranslations } from "use-intl";
import type { Discovery } from "@bragnan/sdk";
import {
  inspect,
  normalizeUrl,
  pairFromLink,
  PairingFailure,
  readLink,
  redeem,
  type Paired,
} from "@bragnan/client";
import { hasDemo } from "@/demo";
import { allowHttp, useApp } from "@/state";
import { Button, Card, Field, Note, Notice, Screen, Title } from "@/ui/kit";
import { useTheme } from "@/ui/theme";
import { Text } from "@/ui/Text";

type Mode = "menu" | "scan" | "paste" | "manual" | "opened";
type Found = { url: string; code: string; doc: Discovery };

export default function Connect() {
  const t = useTranslations("connect");
  const tc = useTranslations("common");
  const theme = useTheme();
  const router = useRouter();
  const { paired, demo, tryDemo } = useApp();
  const params = useLocalSearchParams<{ link?: string }>();
  const [mode, setMode] = useState<Mode>("menu");
  const [name, setName] = useState(Device.deviceName ?? Device.modelName ?? "Phone");
  const [link, setLink] = useState("");
  const [url, setUrl] = useState("");
  const [code, setCode] = useState("");
  const [found, setFound] = useState<Found | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [permission, requestPermission] = useCameraPermissions();
  const scanned = useRef(false);

  const fail = (e: unknown) => {
    setError(t(`errors.${e instanceof PairingFailure ? e.reason : "unreachable"}`));
    setBusy(false);
    scanned.current = false;
  };
  const done = async (p: Paired) => {
    await paired(p);
    router.replace("/chat");
  };

  const fromLink = async (text: string) => {
    const l = readLink(text);
    if (!l) return fail(new PairingFailure("invalid_link"));
    setBusy(true);
    setError(null);
    try {
      await done(await pairFromLink(l, name, fetch, allowHttp));
    } catch (e) {
      fail(e);
    }
  };

  // Opened from a bragnan://pair link (the phone's own camera app, or a tap on the link): it is asked first.
  useEffect(() => {
    if (!params.link) return;
    setMode("opened");
    setFound(null);
    const l = readLink(params.link);
    if (l) void check(l.url, l.code, l.fingerprint);
    else fail(new PairingFailure("invalid_link"));
  }, [params.link]); // once per link

  const check = async (address: string, withCode: string, fingerprint?: string) => {
    setBusy(true);
    setError(null);
    try {
      const u = normalizeUrl(address, allowHttp);
      setFound({ url: u, code: withCode, doc: await inspect(u, fetch, fingerprint) });
      setBusy(false);
    } catch (e) {
      fail(e);
    }
  };

  const confirm = async () => {
    if (!found) return;
    setBusy(true);
    try {
      await done(await redeem(found.url, found.code, found.doc, name, fetch));
    } catch (e) {
      fail(e);
    }
  };

  const [opening, setOpening] = useState(false);
  const openDemo = async () => {
    setOpening(true);
    setError(null);
    try {
      await tryDemo();
      router.replace("/chat");
    } catch (e) {
      if (__DEV__) console.warn(e);
      setError(tc("error"));
      setOpening(false);
    }
  };

  return (
    <Screen scroll={mode !== "scan"}>
      <Image
        source={require("../assets/splash-icon.png") as number}
        style={styles.logo}
        accessibilityIgnoresInvertColors
        accessible={false}
      />
      <Title>{t("title")}</Title>
      <Note>{t("intro")}</Note>
      <Field label={t("deviceName")} value={name} onChangeText={setName} maxLength={120} />
      {error && <Notice tone="danger">{error}</Notice>}
      {busy && <Note>{t("pairing")}</Note>}

      {mode === "menu" && (
        <View style={styles.stack}>
          <Button
            label={t("scan")}
            onPress={async () => {
              if (!permission?.granted && !(await requestPermission()).granted) {
                setError(t("cameraDenied"));
                return;
              }
              setMode("scan");
            }}
          />
          <Button kind="plain" label={t("paste")} onPress={() => setMode("paste")} />
          <Button kind="plain" label={t("manual")} onPress={() => setMode("manual")} />
          {hasDemo && !demo && (
            <View style={[styles.demo, { borderColor: theme.line }]}>
              <Note>{t("demoHint")}</Note>
              <Button kind="plain" label={t("demo")} busy={opening} onPress={() => void openDemo()} />
            </View>
          )}
        </View>
      )}

      {mode === "scan" && (
        <View style={styles.camera}>
          <CameraView
            style={StyleSheet.absoluteFill}
            facing="back"
            barcodeScannerSettings={{ barcodeTypes: ["qr"] }}
            onBarcodeScanned={({ data }) => {
              if (scanned.current || busy) return;
              scanned.current = true;
              void fromLink(data);
            }}
          />
          <Text style={[styles.overlay, { color: "#fff" }]}>{t("scanning")}</Text>
        </View>
      )}

      {mode === "paste" && (
        <View style={styles.stack}>
          <Field
            label={t("pasteLabel")}
            value={link}
            onChangeText={setLink}
            autoCapitalize="none"
            autoCorrect={false}
            placeholder="bragnan://pair?…"
          />
          <Button
            label={t("check")}
            busy={busy}
            disabled={!link.trim()}
            onPress={() => void fromLink(link)}
          />
        </View>
      )}

      {mode === "manual" && !found && (
        <View style={styles.stack}>
          <Field
            label={t("url")}
            value={url}
            onChangeText={setUrl}
            autoCapitalize="none"
            autoCorrect={false}
            keyboardType="url"
            placeholder="https://"
          />
          <Field
            label={t("code")}
            value={code}
            onChangeText={setCode}
            autoCapitalize="none"
            autoCorrect={false}
          />
          <Button
            label={t("check")}
            busy={busy}
            disabled={!url.trim() || !code.trim()}
            onPress={() => void check(url, code)}
          />
        </View>
      )}

      {found && (
        <Card>
          <Text accessibilityRole="header" style={[styles.h, { color: theme.text }]}>
            {t(mode === "opened" ? "linkTitle" : "fingerprintTitle")}
          </Text>
          {mode === "opened" && (
            <Text selectable style={[styles.address, { color: theme.text }]}>
              {found.url}
            </Text>
          )}
          <Note>{t(mode === "opened" ? "linkBody" : "fingerprintBody")}</Note>
          <Text selectable style={[styles.fp, { color: theme.text }]}>
            {found.doc.fingerprint}
          </Text>
          <Button
            label={t(mode === "opened" ? "linkConfirm" : "confirm")}
            busy={busy}
            onPress={() => void confirm()}
          />
        </Card>
      )}

      {mode !== "menu" && (
        <Button
          kind="plain"
          label={tc("back")}
          onPress={() => {
            setMode("menu");
            setFound(null);
            setError(null);
            scanned.current = false;
            router.setParams({ link: undefined });
          }}
        />
      )}
    </Screen>
  );
}

const styles = StyleSheet.create({
  logo: { width: 96, height: 96, alignSelf: "center" },
  stack: { gap: 10 },
  demo: { gap: 10, marginTop: 10, paddingTop: 18, borderTopWidth: StyleSheet.hairlineWidth },
  camera: { height: 360, borderRadius: 16, overflow: "hidden", justifyContent: "flex-end" },
  overlay: { textAlign: "center", padding: 12, backgroundColor: "rgba(0,0,0,0.45)" },
  h: { fontSize: 17, fontWeight: "600" },
  address: { fontSize: 16, fontWeight: "600" },
  fp: { fontFamily: "monospace", fontSize: 14 },
});
