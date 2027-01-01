/** Files of the phone for the server, where its terminal is (ADR-0284): chosen, sent one after the other, and where each landed. */
import { useEffect, useRef, useState } from "react";
import { StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import { ApiError, type Schemas } from "@bragnan/sdk";
import { forget, pickPhotos, sendToTerminal, takePicture, type PhoneFile } from "@/attach";
import { useApp } from "@/state";
import { Bar } from "@/ui/Bar";
import { useFailure } from "@/ui/failure";
import { GiveSheet } from "@/ui/files/Choose";
import { Button, Note, Notice } from "@/ui/kit";
import { Text } from "@/ui/Text";
import { useTheme } from "@/ui/theme";

export function TerminalFiles({ id, onThere }: { id: string; onThere: (path: string) => void }) {
  const t = useTranslations("shared.serverTerminal.files");
  const tc = useTranslations("chat");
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
      <GiveSheet
        many
        open={open}
        title={t("send")}
        tiles={[
          { icon: "photo", label: tc("photos"), run: () => void send(pickPhotos) },
          { icon: "camera", label: tc("camera"), run: () => void send(takePicture, true) },
        ]}
        onClose={() => setOpen(false)}
        onGive={(bring) => void send(bring)}
      >
        <Note>{t("where")}</Note>
      </GiveSheet>
    </View>
  );
}

const styles = StyleSheet.create({
  all: { gap: 6 },
  going: { gap: 6 },
  path: { fontSize: 13 },
});
