import { describe, expect, it } from "vitest";
import { ApiError, createBragnanClient, unwrap } from "./index";

function fakeFetch(status: number, body: unknown, seen: Request[]): typeof fetch {
  return async (input) => {
    seen.push(input as Request);
    return new Response(body === undefined ? null : JSON.stringify(body), {
      status,
      headers: { "content-type": status >= 400 ? "application/problem+json" : "application/json" },
    });
  };
}

describe("sdk client", () => {
  it("sends bearer tokens for non-browser clients", async () => {
    const seen: Request[] = [];
    const client = createBragnanClient({
      baseUrl: "https://instance.test",
      token: () => "bgs_abc",
      fetch: fakeFetch(200, { initialized: true }, seen),
    });
    const data = await unwrap(client.GET("/api/v1/setup/status"));
    expect(data.initialized).toBe(true);
    expect(seen[0]?.headers.get("authorization")).toBe("Bearer bgs_abc");
  });

  it("maps problem+json errors to ApiError with stable codes", async () => {
    const client = createBragnanClient({
      baseUrl: "https://instance.test",
      fetch: fakeFetch(
        422,
        {
          type: "x",
          title: "invalid",
          status: 422,
          code: "validation_failed",
          fields: [{ field: "locale", code: "unsupported" }],
        },
        [],
      ),
    });
    const err = await unwrap(client.PATCH("/api/v1/me", { body: { locale: "pt" } })).catch((e: unknown) => e);
    expect(err).toBeInstanceOf(ApiError);
    expect((err as ApiError).code).toBe("validation_failed");
    expect((err as ApiError).fields[0]?.field).toBe("locale");
  });
});
