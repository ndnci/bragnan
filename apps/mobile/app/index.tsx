import { Redirect } from "expo-router";
import { useApp } from "@/state";

export default function Start() {
  const { instance } = useApp();
  return <Redirect href={instance ? "/chat" : "/connect"} />;
}
