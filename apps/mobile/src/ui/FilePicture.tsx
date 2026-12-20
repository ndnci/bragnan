import { useEffect, useState } from "react";
import { Image, StyleSheet, Text } from "react-native";
import { useApp } from "@/state";
import { useTheme } from "./theme";

/** A picture of Files: asked with this phone's access, which stays out of its address. */
export function FilePicture({ id, alt }: { id: string; alt: string }) {
  const theme = useTheme();
  const { session } = useApp();
  const [access, setAccess] = useState<string | null>(null);
  const [ratio, setRatio] = useState(1.5);
  const [gone, setGone] = useState(false);
  useEffect(() => {
    let here = true;
    void session?.accessToken().then(
      (token) => here && setAccess(token),
      () => here && setGone(true),
    );
    return () => {
      here = false;
    };
  }, [session]);
  if (gone) return <Text style={[styles.alt, { color: theme.muted }]}>{alt}</Text>;
  if (!session || !access) return null;
  return (
    <Image
      accessibilityLabel={alt}
      alt={alt}
      source={{
        uri: `${session.instance.url}/api/v1/files/${id}/content`,
        headers: { authorization: `Bearer ${access}` },
      }}
      resizeMode="contain"
      style={[styles.picture, { aspectRatio: ratio }]}
      onLoad={({ nativeEvent: { source } }) => {
        if (source.width > 0 && source.height > 0) setRatio(source.width / source.height);
      }}
      onError={() => setGone(true)}
    />
  );
}

const styles = StyleSheet.create({
  alt: { fontSize: 16, lineHeight: 23 },
  picture: { width: "100%", maxHeight: 420, borderRadius: 10 },
});
