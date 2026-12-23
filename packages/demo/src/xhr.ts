// `XMLHttpRequest` for the demo: the app sends files with it, for their progress. Without this a
// visitor's file would leave for the site that hosts the demo.

import type { DemoApi } from "./api";

/** Answers our requests from the demo, and leaves the others to the browser. */
export function demoXhr(api: DemoApi, ours: (url: URL) => boolean): typeof XMLHttpRequest {
  return class DemoXhr extends XMLHttpRequest {
    private asked: { method: string; url: URL } | null = null;
    private answer: { status: number; text: string } | null = null;

    override open(method: string, url: string | URL, ...rest: unknown[]) {
      const to = new URL(url, window.location.href);
      this.asked = ours(to) ? { method, url: to } : null;
      (super.open as (...args: unknown[]) => void)(method, url, ...(rest.length > 0 ? rest : [true]));
    }

    override send(body?: Document | XMLHttpRequestBodyInit | null) {
      const { asked } = this;
      if (!asked) {
        super.send(body);
        return;
      }
      // Only a text saved from the editor is read: a file someone sends is refused as it is.
      const saved = asked.url.searchParams.has("base") && body instanceof Blob ? body.text() : null;
      const told = async () => {
        const answer = api.handle(asked.method, asked.url, await saved);
        return { status: answer.status, text: await answer.text() };
      };
      void told().then((answer) => {
        this.answer = answer;
        this.dispatchEvent(new ProgressEvent("load"));
        this.dispatchEvent(new ProgressEvent("loadend"));
      });
    }

    override get status() {
      return this.answer?.status ?? super.status;
    }

    override get responseText() {
      return this.answer?.text ?? super.responseText;
    }
  };
}
