import { beforeEach, describe, expect, it, vi } from "vitest";
import { forgetHosts, hostName, mainFor, redirectTarget } from "./hostRedirect";

describe("host redirect", () => {
  beforeEach(() => forgetHosts());

  it("reads the host name of a Host header", () => {
    expect(hostName("Old.Example.org:443")).toBe("old.example.org");
    expect(hostName("old.example.org.")).toBe("old.example.org");
    expect(hostName("[::1]:3000")).toBeNull();
    expect(hostName("bad host")).toBeNull();
    expect(hostName(null)).toBeNull();
  });

  it("keeps the path and the query, never another site", () => {
    expect(redirectTarget("https://main.example.org", "/chat?x=1")).toBe("https://main.example.org/chat?x=1");
    expect(redirectTarget("https://main.example.org/", "//evil.example/x")).toBe("https://main.example.org/");
    expect(redirectTarget("javascript:alert(1)", "/")).toBeNull();
    expect(redirectTarget("not a url", "/")).toBeNull();
  });

  it("asks the API once a minute per host and keeps no answer when it fails", async () => {
    const fetcher = vi.fn(async (url: string | URL | Request) => {
      const asked = String(url);
      if (asked.includes("old.example.org"))
        return new Response(JSON.stringify({ main: "https://main.example.org" }), { status: 200 });
      if (asked.includes("busy.example.org")) return new Response("", { status: 429 });
      return new Response("", { status: 404 });
    }) as unknown as typeof fetch;

    expect(await mainFor("old.example.org", "http://api", fetcher, 0)).toBe("https://main.example.org");
    expect(await mainFor("old.example.org", "http://api", fetcher, 1_000)).toBe("https://main.example.org");
    expect(await mainFor("other.example.org", "http://api", fetcher, 0)).toBeNull();
    expect(await mainFor("other.example.org", "http://api", fetcher, 1_000)).toBeNull();
    expect(fetcher).toHaveBeenCalledTimes(2);

    expect(await mainFor("busy.example.org", "http://api", fetcher, 0)).toBeNull();
    expect(await mainFor("busy.example.org", "http://api", fetcher, 1)).toBeNull();
    expect(fetcher).toHaveBeenCalledTimes(4);

    // A minute later the question is asked again.
    await mainFor("old.example.org", "http://api", fetcher, 61_000);
    expect(fetcher).toHaveBeenCalledTimes(5);
  });
});
