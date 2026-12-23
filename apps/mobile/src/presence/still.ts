import { useEffect, useState } from "react";
import { AccessibilityInfo } from "react-native";

/** Whether the person asked their phone for less movement. */
export function useStill(): boolean {
  const [still, setStill] = useState(false);
  useEffect(() => {
    void AccessibilityInfo.isReduceMotionEnabled().then(setStill, () => undefined);
    const said = AccessibilityInfo.addEventListener("reduceMotionChanged", setStill);
    return () => said.remove();
  }, []);
  return still;
}
