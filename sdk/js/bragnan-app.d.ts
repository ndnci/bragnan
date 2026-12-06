// Types for bragnan-app.js, the interface bridge of Bragnan apps (host API 1).

export interface AppContext {
  appId: string;
  /** BCP 47 language of the person, e.g. "fr". */
  locale: string;
  theme: "light" | "dark";
}

export interface ToolResult {
  /** What the tool returned (text or JSON). */
  content: string;
  summary: string;
}

declare global {
  interface Window {
    bragnan: {
      /** Resolves once the host has sent the context (call before anything else). */
      ready(): Promise<AppContext>;
      /** Calls one of this app's tools. External tools ask the person to confirm. */
      call(tool: string, args?: Record<string, unknown>): Promise<ToolResult>;
      /** Asks the host to fit the frame to the page height. */
      resize(): void;
    };
  }
}
