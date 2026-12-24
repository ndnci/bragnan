import { describe, expect, it } from "vitest";
import contract from "../../../contracts/answer-apps.json";
import { apiPermission, appOfPlace, appPlace, canBeApp } from "./answerApp";

describe("an answer kept as an app", () => {
  it.each(contract.cases)("is offered when it does something once written: $answer", ({ app, answer }) => {
    expect(canBeApp(answer)).toBe(app);
  });

  it("is not offered while it is being written", () => {
    expect(canBeApp('```view:controls\n{"inputs": [{"name": "people"')).toBe(false);
  });

  it("tells its place from the request of an answer", () => {
    expect(appOfPlace(appPlace("app.mine.orders"))).toBe("app.mine.orders");
    expect(appOfPlace("0195c1e2-0000-7000-8000-000000000000")).toBe(null);
  });

  it("says what it reads and sends, whatever the address holds", () => {
    expect(apiPermission("api_read:shop:GraphQL: orders, shop")).toEqual({
      sends: false,
      api: "shop",
      asks: "GraphQL: orders, shop",
    });
    expect(apiPermission("api_send:shop:POST /orders/{id}/sent")?.sends).toBe(true);
    expect(apiPermission("network:example.org")).toBe(null);
  });
});
