import { Redirect } from "expo-router";
import { useApp } from "@/state";
import { Loading, Screen } from "@/ui/kit";

export default function Start() {
  const { ready, instance } = useApp();
  if (!ready) {
    return (
      <Screen>
        <Loading />
      </Screen>
    );
  }
  return <Redirect href={instance ? "/chat" : "/connect"} />;
}
