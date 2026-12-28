import { readFileSync } from "node:fs";
import { join } from "node:path";
import { NextIntlClientProvider } from "next-intl";
import { createElement, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { MantineProvider } from "@mantine/core";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it } from "vitest";
import {
  readView,
  viewContract,
  viewNames,
  type ChartView,
  type ViewName,
  type Views,
} from "@bragnan/client/views";
import { withLimits } from "@bragnan/i18n/limits";
import catalog from "@bragnan/i18n/messages/en.json";
import colors from "../../../../../../contracts/answer-colors.json";
import { modelChoiceKeys } from "@/lib/api";
import { Markdown } from "../../Markdown";
import { AnswerValues } from "../context";
import { Chart } from "./Chart";
import { Shown } from "./index";

const messages = withLimits(catalog, "en");

const html = (content: ReactNode, ask?: (text: string) => void) => {
  const answer = createElement(
    AnswerValues,
    { id: "r1", ask, asking: false, written: true } as never,
    content,
  );
  const missing: string[] = [];
  const intl = createElement(
    NextIntlClientProvider,
    {
      locale: "en",
      messages,
      timeZone: "UTC",
      onError: (e: Error) => missing.push(e.message),
    } as never,
    answer,
  );
  const client = new QueryClient();
  // The model that would answer can think longer: this is proposed only then.
  client.setQueryData(modelChoiceKeys.place(null), {
    allowed: true,
    models: [],
    thinking: { allowed: true, usual: { quick: true, deep: true } },
  } as never);
  const page = createElement(QueryClientProvider, { client }, intl);
  const out = renderToStaticMarkup(createElement(MantineProvider, null, page));
  expect(missing).toEqual([]);
  return out.replace(/<style[^>]*>.*?<\/style>/gs, "");
};
const view = <N extends ViewName>(name: N, data: Views[N]) =>
  html(createElement(Shown<N>, { name, data, instead: "BROKEN" }), () => undefined);
const words = (markup: string) => markup.replace(/<[^>]+>/g, " ").replace(/\s+/g, " ");

describe("views of an answer", () => {
  it.each(viewNames.map((n) => [n]))("the guide shows how %s is written", (name) => {
    const guide = readFileSync(join(__dirname, "../../../../../../docs/guide/answers.md"), "utf8");
    const [, written = ""] = guide.split("```view:" + name + "\n");
    const block = {
      kind: "code",
      lang: `view:${name}`,
      text: written.split("\n```")[0]!,
      closed: true,
    } as const;
    expect(readView(block)?.state).toBe("ready");
  });

  it.each(viewNames.map((n) => [n]))("draws the example of %s, and every one of its texts exists", (name) => {
    const out = view(name, viewContract[name].example as never);
    expect(out.length).toBeGreaterThan(60);
    expect(out).not.toContain("BROKEN");
    expect(out).not.toMatch(/undefined|NaN|\[object/);
  });

  it("a button that sends to an API is off where the answer is not known to the server", () => {
    const form = {
      title: "Book",
      fields: [{ name: "email", label: "Email", type: "text" }],
      actions: [{ label: "Book it", call: { api: "crm" } }, { label: "Ask first" }],
    } as const;
    // Drawn outside of a block of the answer, there is nothing the server could find it by.
    const alone = view("form", form as never);
    expect(alone).toContain("Book it");
    expect(alone.match(/disabled=""/g)?.length).toBeGreaterThan(0);
    // The person sees the words of the button, never where it goes before they press.
    expect(alone).not.toContain("crm");
  });

  it("never asks an address outside of the instance for a picture, whatever is written", () => {
    const outside = `https://evil.example/a.png?"onerror="alert(1)`;
    for (const layout of ["grid", "carousel"] as const) {
      const out = view("gallery", { layout, items: [{ image: outside, caption: `"><script>x</script>` }] });
      const sources = [...out.matchAll(/ (?:src|srcset|href|poster)="([^"]*)"/g)].map((m) => m[1]!);
      expect(sources).toEqual([`/api/v1/runs/r1/picture?url=${encodeURIComponent(outside)}`]);
      expect(out).not.toMatch(/<script|<[^>]* onerror=/);
    }
    // An address that is not one of the web is no view at all: it stays as text.
    for (const image of [
      "javascript:alert(1)",
      "data:text/html,<script>x</script>",
      "//evil.example/a.png",
      "/x",
    ])
      for (const item of [{ image }, { file: "0190b5a0-0000-7000-8000-000000000001", link: image }]) {
        const text = JSON.stringify({ items: [item] });
        const block = { kind: "code", lang: "view:gallery", text, closed: true } as const;
        expect(readView(block)?.state).toBe("unknown");
      }
  });

  it.each([
    ["line"],
    ["area"],
    ["bar"],
    ["stacked"],
    ["pie"],
    ["donut"],
    ["funnel"],
    ["scatter"],
    ["radar"],
    ["heatmap"],
  ])("draws a %s chart", (type) => {
    const chart = {
      type,
      title: "Visits",
      labels: ["Mon", "Tue", "Wed"],
      series: [
        { name: "Porto", values: [3, 5, 8] },
        { name: "Lisbon", values: [4, null, 6] },
      ],
    } as ChartView;
    const out = html(createElement(Chart, chart));
    expect(out).toContain("Show the numbers");
    expect(out).not.toMatch(/NaN|undefined/);
  });

  it("sums the columns of numbers, formulas included", () => {
    const out = view("table", {
      columns: [{ label: "What" }, { label: "Cost", type: "number", unit: "EUR" }],
      rows: [
        ["Train", 40],
        ["Hotel", "= 3 * 80"],
      ],
      total: true,
    });
    expect(words(out)).toContain("Total €280");
  });

  it("says what cannot be computed with a dash, never with a wrong number", () => {
    const out = view("stats", { items: [{ label: "Each", value: "= total / people" }] });
    expect(words(out)).toContain("Each –");
  });

  it("adds up the quantities of cards, and keeps the place of a picture that is missing", () => {
    const out = view("cards", {
      items: [
        { title: "Milk", quantity: { name: "milk", value: 2 }, image: "https://i.example/m.jpg?a=1&b=2" },
        { title: "Flour", quantity: { name: "flour", value: 1.5, unit: "kg" } },
      ],
      total: { value: "= 2 * 1.2 + 3", unit: "EUR" },
    });
    expect(out).toContain('data-layout="list"');
    expect(out).toContain("/api/v1/runs/r1/picture?url=https%3A%2F%2Fi.example%2Fm.jpg%3Fa%3D1%26b%3D2");
    expect(out.match(/view-card-picture/g)).toHaveLength(2);
    expect(words(out)).toContain("1.5 kg");
    expect(words(out)).toContain("Total €5.40");
    expect(words(out)).toContain("Send my choice");
  });

  it("writes the formulas of a table in a page, unit and all", () => {
    const text = "| What | Price |\n| --- | ---: |\n| Milk | {= 2 * 1.2 | EUR} |";
    expect(words(view("document", { title: "List", text }))).toContain("Milk €2.40");
  });

  it("offers nothing to send where an answer is only read", () => {
    const out = html(
      createElement(Shown<"choices">, {
        name: "choices",
        data: { question: "Which day?", options: [{ label: "Friday" }, { label: "Sunday" }] },
        instead: "",
      }),
    );
    expect(out.match(/data-off/g)).toHaveLength(2);
  });

  it("leaves formulas as they were written outside of an answer", () => {
    expect(html(createElement(Markdown, { source: "Pay {= 2 * 3}" }))).toContain("{= 2 * 3}");
    expect(html(createElement(Markdown, { source: "Pay {= 2 * 3}", views: true }))).toContain("Pay 6");
  });

  it("uses the checked colours, in their order", () => {
    const css = readFileSync(new URL("./views.css", import.meta.url), "utf8");
    const [dark, light] = css.split('[data-mantine-color-scheme="light"]');
    const listed = (part: string) => [...part.matchAll(/--chart-\d: (#\w+)/g)].map((m) => m[1]);
    expect(listed(dark!)).toEqual(colors.dark);
    expect(listed(light!)).toEqual(colors.light);
  });
});
