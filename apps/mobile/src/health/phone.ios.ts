/** Health, on an iPhone. It counts by day itself, and knows when a watch and the phone tell the same steps. */
import { Linking, TurboModuleRegistry } from "react-native";
import { Days, localDay, workoutNumbered } from "@bragnan/client/health";
import type { PhoneHealth } from "./phone";

type Kit = typeof import("@kingstinct/react-native-healthkit");

/** Loading the package without its native half throws: that half is asked for first. */
const native: Kit | null = TurboModuleRegistry.get("NitroModules")
  ? (require("@kingstinct/react-native-healthkit") as Kit)
  : null;

/** Reading something that was never asked for stops the app: this is all that is read. */
const READ = [
  "HKQuantityTypeIdentifierStepCount",
  "HKCategoryTypeIdentifierSleepAnalysis",
  "HKQuantityTypeIdentifierHeartRate",
  "HKQuantityTypeIdentifierRestingHeartRate",
  "HKQuantityTypeIdentifierBodyMass",
  "HKWorkoutTypeIdentifier",
] as const;
/** Samples of one kind read at most: far more than a month holds. */
const MOST = 5_000;

function health(kit: Kit): PhoneHealth {
  const Sleep = kit.CategoryValueSleepAnalysis;
  const ASLEEP: number[] = [Sleep.asleepUnspecified, Sleep.asleepCore, Sleep.asleepDeep, Sleep.asleepREM];
  const asked = async () =>
    kit.isHealthDataAvailable() &&
    (await kit.getRequestStatusForAuthorization({ toRead: READ })) ===
      kit.AuthorizationRequestStatus.unnecessary;
  return {
    source: "apple",
    state: async () => (kit.isHealthDataAvailable() ? "ready" : "missing"),
    ask: () => kit.requestAuthorization({ toRead: READ }),
    asked,
    async read(from, to) {
      if (!(await asked())) return [];
      const days = new Days();
      const first = new Date(from.getFullYear(), from.getMonth(), from.getDate());
      const filter = { date: { startDate: first, endDate: to } };
      const day = { day: 1 };
      const steps = await kit.queryStatisticsCollectionForQuantity(READ[0], ["cumulativeSum"], first, day, {
        filter,
        unit: "count",
      });
      for (const d of steps)
        if (d.startDate) days.set(localDay(d.startDate), "steps", d.sumQuantity?.quantity);
      const heart = await kit.queryStatisticsCollectionForQuantity(
        READ[2],
        ["discreteAverage", "discreteMin", "discreteMax"],
        first,
        day,
        { filter, unit: "count/min" },
      );
      for (const d of heart) {
        if (!d.startDate) continue;
        days.set(localDay(d.startDate), "heart_low", d.minimumQuantity?.quantity);
        days.set(localDay(d.startDate), "heart_high", d.maximumQuantity?.quantity);
        days.set(localDay(d.startDate), "heart_average", d.averageQuantity?.quantity);
      }
      const resting = await kit.queryStatisticsCollectionForQuantity(
        READ[3],
        ["discreteAverage"],
        first,
        day,
        { filter, unit: "count/min" },
      );
      for (const d of resting)
        if (d.startDate) days.set(localDay(d.startDate), "heart_resting", d.averageQuantity?.quantity);
      const weight = await kit.queryStatisticsCollectionForQuantity(
        READ[4],
        ["discreteAverage"],
        first,
        day,
        {
          filter,
          unit: "kg",
        },
      );
      for (const d of weight)
        if (d.startDate) days.set(localDay(d.startDate), "weight", d.averageQuantity?.quantity);
      const sleep = await kit.queryCategorySamples(READ[1], {
        // The first night began the evening before.
        filter: { date: { startDate: new Date(first.getTime() - 86_400_000), endDate: to } },
        limit: MOST,
      });
      days.sleep(
        sleep
          .filter((s) => ASLEEP.includes(s.value))
          .map((s) => ({ from: s.startDate.getTime(), to: s.endDate.getTime() })),
      );
      for (const w of await kit.queryWorkoutSamples({ filter, limit: MOST }))
        days.workout(
          w.startDate,
          workoutNumbered("apple", w.workoutActivityType),
          (w.endDate.getTime() - w.startDate.getTime()) / 60_000,
        );
      return days.between(localDay(first), localDay(to));
    },
    settings: () => void Linking.openURL("x-apple-health://").catch(() => undefined),
  };
}

export const phoneHealth: PhoneHealth | null = native && health(native);
