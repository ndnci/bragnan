/** Files of the phone for the server, where its terminal is (ADR-0284): chosen, sent one after the other, and where each landed. */
import { useEffect, useRef, useState } from "react";
import { StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import { ApiError, type Schemas } from "@bragnan/sdk";
import { forget, pickFiles, pickPhotos, sendToTerminal, takePicture, type PhoneFile } from "@/attach";
import { useApp } from "@/state";
import { Bar } from "@/ui/Bar";
import { Tile } from "@/ui/composer/More";
import { useFailure } from "@/ui/failure";
import { Button, Note, Notice } from "@/ui/kit";
import { Sheet } from "@/ui/Sheet";
import { Text } from "@/ui/Text";
import { useTheme } from "@/ui/theme";

export function TerminalFiles({ id, onThere }: { id: string; onThere: (path: string) => void }) {
  const t = useTranslations("shared.serverTerminal.files");
  const tc = useTranslations("chat");
  const tf = useTranslations("files");
  const tp = useTranslations("pick");
  const theme = useTheme();
  const failure = useFailure();
  const { session } = useApp();
  const [open, setOpen] = useState(false);
  const [going, setGoing] = useState<{ name: string; part: number } | null>(null);
  const [got, setGot] = useState<Schemas["ServerTerminalFile"][]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  const here = useRef(true);
  useEffect(() => {
    here.current = true;
    return () => {
      here.current = false;
    };
  }, []);

  const why = (e: unknown) => {
    if (!(e instanceof ApiError)) return failure(e);
    if (e.status === 413) return t("tooLarge");
    const code = e.fields.find((f) => f.field === "file")?.code;
    return code === "no_room" || code === "no_folder" || code === "cut" ? t(code) : failure(e);
  };
  const send = async (pick: () => Promise<PhoneFile[] | null>, apart = false) => {
    setProblem(null);
    setGot([]);
    let files: PhoneFile[] | null = [];
    try {
      files = await pick();
      if (!files) return setProblem(tc("cameraDenied"));
      for (const file of files) {
        // Left: what was not sent yet stays on the phone.
        if (!here.current || !session) return;
        setGoing({ name: file.name, part: 0 });
        try {
          const one = await sendToTerminal(session, id, file, apart, (part) =>
            setGoing({ name: file.name, part }),
          );
          setGot((now) => [...now, one]);
          onThere(one.path);
        } catch (e) {
          return setProblem(t("failed", { name: file.name, why: why(e) }));
        }
      }
    } catch (e) {
      setProblem(failure(e));
    } finally {
      setGoing(null);
      if (files) forget(files);
    }
  };
  /** The phone's own pickers open once the sheet is gone. */
  const after = useRef<(() => void) | null>(null);
  const choose = (then: () => void) => () => {
    after.current = then;
    setOpen(false);
  };

  return (
    <View style={styles.all}>
      {going ? (
        <View style={styles.going}>
          <Note>{t("sending", { name: going.name })}</Note>
          <Bar part={going.part} label={t("sending", { name: going.name })} />
        </View>
      ) : (
        <Button small kind="light" icon="attach" label={t("send")} onPress={() => setOpen(true)} />
      )}
      {got.map((f) => (
        <Text key={f.path} selectable style={[styles.path, { color: theme.muted }]}>
          {t(f.landed, { path: f.path })}
        </Text>
      ))}
      {problem && <Notice tone="danger">{problem}</Notice>}
      <Sheet
        scrolls
        open={open}
        title={t("send")}
        close={tp("close")}
        onClose={() => setOpen(false)}
        onGone={() => {
          after.current?.();
          after.current = null;
        }}
      >
        <View style={styles.tiles}>
          <Tile icon="photo" label={tc("photos")} onPress={choose(() => void send(pickPhotos))} />
          <Tile icon="camera" label={tc("camera")} onPress={choose(() => void send(takePicture, true))} />
          <Tile icon="files" label={tf("root")} onPress={choose(() => void send(pickFiles))} />
        </View>
        <Note>{t("where")}</Note>
      </Sheet>
    </View>
  );
}

const styles = StyleSheet.create({
  all: { gap: 6 },
  going: { gap: 6 },
  path: { fontSize: 13 },
  tiles: { flexDirection: "row", gap: 10 },
});
