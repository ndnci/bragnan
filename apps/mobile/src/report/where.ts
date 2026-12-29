/** Where this build sends the reports of answers (app.config.ts); a build without it shows no way to report. */
import Constants from "expo-constants";

export const REPORTS = (Constants.expoConfig?.extra as { reports?: string } | undefined)?.reports;
