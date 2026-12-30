import { useEffect, useState } from "react";
import { View } from "react-native";
import { Redirect, useRouter } from "expo-router";
import { useFirstPage } from "@/layout";
import { usePagesHere } from "@/pages";
import { useChoices } from "@/phone";
import { useApp } from "@/state";
import { useTheme } from "@/ui/theme";

/** How long the instance has to say which page opens first: after that, the home screen opens as for everyone. */
const PATIENCE_MS = 2500;

export default function Start() {
  const { instance } = useApp();
  const choices = useChoices();
  if (!instance) return <Redirect href="/connect" />;
  if (!choices) return <Nothing />;
  return choices.firstPages.includes(instance.id) ? <OnAPage /> : <Redirect href="/chat" />;
}

/** The page the person chose to open first (ADR-0260), over the home screen: going back shows it. */
function OnAPage() {
  const router = useRouter();
  const { first, known } = useFirstPage();
  const offered = usePagesHere();
  const [late, setLate] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => setLate(true), PATIENCE_MS);
    return () => clearTimeout(timer);
  }, []);
  useEffect(() => {
    if (!known && !late) return;
    router.replace("/chat");
    if (known && first && offered) router.push({ pathname: "/page/[id]", params: { id: first } });
  }, [known, late, first, offered, router]);
  return <Nothing />;
}

function Nothing() {
  return <View style={{ flex: 1, backgroundColor: useTheme().bg }} />;
}
