/**
 * The screens people look at without a connection too (ADR-0245). Each is loaded from here, whoever asks: another
 * `import()` of the same screen would come in other files, which this device would not have kept.
 */
export const EVERYDAY = {
  tasks: () => import("./TasksPanel"),
  requests: () => import("./RequestsPanel"),
  calendar: () => import("./CalendarPanel"),
  files: () => import("./FilesPanel"),
  automations: () => import("./AutomationsPanel"),
};
