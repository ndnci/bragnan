/** Health Connect. Steps, heart and weight come already counted by day: it knows when two apps tell the same steps. */
import { TurboModuleRegistry } from "react-native";
import { Days, localDay, without, workoutNumbered, type Span } from "@bragnan/client/health";
import type { PhoneHealth } from "./phone";

type Connect = typeof import("react-native-health-connect");

/** Loading the package without its native half throws: that half is asked for first. */
const native: Connect | null = TurboModuleRegistry.get("HealthConnect")
  ? (require("react-native-health-connect") as Connect)
  : null;

const READ = ["Steps", "SleepSession", "HeartRate", "RestingHeartRate", "Weight", "ExerciseSession"] as const;
const PAGE = 500;
/** Pages of one kind read at most: far more than a month holds. */
const PAGES = 10;

function healthConnect(hc: Connect): PhoneHealth {
  const { SdkAvailabilityStatus: Status, SleepStageType: Stage } = hc;
  const AWAKE: number[] = [Stage.AWAKE, Stage.OUT_OF_BED];
  const ready = async () => (await hc.getSdkStatus()) === Status.SDK_AVAILABLE && (await hc.initialize());
  const given = async () => {
    const all = await hc.getGrantedPermissions();
    return new Set(
      all.flatMap((p) => (p.accessType === "read" && "recordType" in p ? [p.recordType as string] : [])),
    );
  };

  async function records<T extends "SleepSession" | "ExerciseSession">(kind: T, from: Date, to: Date) {
    const found = [];
    let pageToken: string | undefined;
    for (let page = 0; page < PAGES; page++) {
      const got = await hc.readRecords(kind, {
        timeRangeFilter: { operator: "between", startTime: from.toISOString(), endTime: to.toISOString() },
        pageSize: PAGE,
        pageToken,
      });
      found.push(...got.records);
      pageToken = got.pageToken;
      if (!pageToken) break;
    }
    return found;
  }

  return {
    source: "android",
    async state() {
      const status = await hc.getSdkStatus();
      if (status === Status.SDK_AVAILABLE) return "ready";
      return status === Status.SDK_UNAVAILABLE_PROVIDER_UPDATE_REQUIRED ? "update" : "missing";
    },
    async ask() {
      if (!(await ready())) return false;
      await hc.requestPermission(READ.map((recordType) => ({ accessType: "read", recordType })));
      return (await given()).size > 0;
    },
    asked: async () => (await ready()) && (await given()).size > 0,
    async read(from, to) {
      const days = new Days();
      if (!(await ready())) return [];
      const may = await given();
      const byDay = {
        timeRangeFilter: {
          operator: "between",
          startTime: from.toISOString(),
          endTime: to.toISOString(),
        },
        timeRangeSlicer: { period: "DAYS", length: 1 },
      } as const;
      // The phone's own day and hour, without a zone.
      const dayOf = (startTime: string) => startTime.slice(0, 10);
      if (may.has("Steps"))
        for (const d of await hc.aggregateGroupByPeriod({ recordType: "Steps", ...byDay }))
          // Nothing counted is not a day without a step.
          if (d.result.COUNT_TOTAL > 0) days.set(dayOf(d.startTime), "steps", d.result.COUNT_TOTAL);
      if (may.has("HeartRate"))
        for (const d of await hc.aggregateGroupByPeriod({ recordType: "HeartRate", ...byDay })) {
          days.set(dayOf(d.startTime), "heart_low", d.result.BPM_MIN);
          days.set(dayOf(d.startTime), "heart_high", d.result.BPM_MAX);
          days.set(dayOf(d.startTime), "heart_average", d.result.BPM_AVG);
        }
      if (may.has("RestingHeartRate"))
        for (const d of await hc.aggregateGroupByPeriod({ recordType: "RestingHeartRate", ...byDay }))
          days.set(dayOf(d.startTime), "heart_resting", d.result.BPM_AVG);
      if (may.has("Weight"))
        for (const d of await hc.aggregateGroupByPeriod({ recordType: "Weight", ...byDay }))
          days.set(dayOf(d.startTime), "weight", d.result.WEIGHT_AVG?.inKilograms);
      if (may.has("SleepSession")) {
        const span = (r: { startTime: string; endTime: string }): Span => ({
          from: Date.parse(r.startTime),
          to: Date.parse(r.endTime),
        });
        // The first night began the evening before.
        const nights = await records("SleepSession", new Date(from.getTime() - 86_400_000), to);
        days.sleep(
          nights.flatMap((n) =>
            without(span(n), (n.stages ?? []).filter((s) => AWAKE.includes(s.stage)).map(span)),
          ),
        );
      }
      if (may.has("ExerciseSession"))
        for (const w of await records("ExerciseSession", from, to)) {
          const minutes = (Date.parse(w.endTime) - Date.parse(w.startTime)) / 60_000;
          days.workout(new Date(w.startTime), workoutNumbered("android", w.exerciseType), minutes);
        }
      return days.between(localDay(from), localDay(to));
    },
    settings: () => hc.openHealthConnectSettings(),
  };
}

export const phoneHealth: PhoneHealth | null = native && healthConnect(native);
