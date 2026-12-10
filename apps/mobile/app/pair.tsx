/** `bragnan://pair?url=…&code=…&fp=…` opened from outside the app: pair from it. */
import { Redirect, useLocalSearchParams } from "expo-router";

export default function PairLink() {
  const p = useLocalSearchParams<{ url?: string; code?: string; fp?: string }>();
  const q = new URLSearchParams();
  if (p.url) q.set("url", p.url);
  if (p.code) q.set("code", p.code);
  if (p.fp) q.set("fp", p.fp);
  return <Redirect href={{ pathname: "/connect", params: { link: `bragnan://pair?${q.toString()}` } }} />;
}
