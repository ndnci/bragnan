import { describe, expect, it } from "vitest";
import {
  type EmbeddingsView,
  type LocalModelView,
  firstTab,
  hostOf,
  installBlocked,
  modelName,
  ordered,
  percent,
  pollEvery,
  removeBlocked,
} from "./embeddingModels";

const model = (over: Partial<LocalModelView> = {}): LocalModelView => ({
  id: "m",
  tier: "small",
  size: 1000,
  state: "available",
  received: 0,
  in_use: false,
  ...over,
});

const view = (over: Partial<EmbeddingsView> = {}, models: LocalModelView[] = []): EmbeddingsView => ({
  mode: "off",
  model: null,
  local: { engine: "ready", takes_next: true, models },
  state: { model: null, active: null },
  ...over,
});

describe("models on this server", () => {
  it("shows how much of a download has arrived, and nothing before or after", () => {
    expect(percent(model({ state: "downloading", received: 255 }))).toBe(25);
    expect(percent(model({ state: "waiting", received: 0 }))).toBe(0);
    expect(percent(model({ state: "downloading", received: 5000 }))).toBe(100);
    expect(percent(model({ state: "installed", received: 1000 }))).toBeNull();
    expect(percent(model({ state: "downloading", size: 0 }))).toBeNull();
  });

  it("asks again often while a model downloads, slowly while texts are indexed again", () => {
    expect(pollEvery(undefined)).toBe(false);
    expect(pollEvery(view({}, [model()]))).toBe(false);
    expect(pollEvery(view({}, [model({ state: "waiting" })]))).toBe(2000);
    expect(pollEvery(view({ state: { model: "b", active: "a" } }))).toBe(5000);
    expect(pollEvery(view({ state: { model: "a", active: "a" } }))).toBe(false);
  });

  it("opens on this server while nothing is chosen", () => {
    expect(firstTab(view())).toBe("local");
    expect(firstTab(view({ mode: "provider" }))).toBe("provider");
    expect(firstTab(view({ mode: "local" }))).toBe("local");
    // Words only was chosen on purpose, while a model was there.
    expect(firstTab(view({ mode: "off", state: { model: "a" } }))).toBe("off");
  });

  it("says why a model stays", () => {
    // The one in use can go too: its window says that search then uses words only.
    expect(removeBlocked(model({ state: "installed", in_use: true }))).toBeNull();
    expect(removeBlocked(model({ state: "downloading" }))).toBe("installing");
    expect(removeBlocked(model({ state: "installed" }))).toBeNull();
  });

  it("refuses to install only when this server's build cannot run models", () => {
    expect(installBlocked(view())).toBeNull();
    expect(installBlocked(view({ local: { engine: "worker", takes_next: true, models: [] } }))).toBeNull();
    expect(installBlocked(view({ local: { engine: "build", takes_next: true, models: [] } }))).toBe("build");
    expect(installBlocked(view({ local: { engine: "library", takes_next: true, models: [] } }))).toBe(
      "library",
    );
  });

  it("puts the recommended model first and keeps the rest in order", () => {
    const list = [model({ id: "a" }), model({ id: "b", tier: "recommended" }), model({ id: "c" })];
    expect(ordered(list).map((m) => m.id)).toEqual(["b", "a", "c"]);
  });

  it("names the host a model comes from", () => {
    expect(hostOf("https://huggingface.co/intfloat/multilingual-e5-small")).toBe("huggingface.co");
    expect(hostOf("not a url")).toBe("not a url");
    expect(hostOf(null)).toBe("");
  });

  it("names a local model by its catalog name, and anything else by its id", () => {
    const models = [{ id: "multilingual-e5-small", name: "Multilingual E5 small" }];
    expect(modelName("local:multilingual-e5-small@614241f622f5", models)).toBe("Multilingual E5 small");
    expect(modelName("local:hand-made@1", models)).toBe("local:hand-made@1");
    expect(modelName("nomic-embed-text", models)).toBe("nomic-embed-text");
  });
});
