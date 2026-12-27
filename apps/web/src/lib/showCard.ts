import { useUi } from "./store";

const LONGEST_WAIT = 4_000;

/** Brings a card of the screen that is opening into view, once it is there: it may still be loading. */
export function showCard(id: string) {
  const until = performance.now() + LONGEST_WAIT;
  const look = () => {
    const card = document.getElementById(id);
    if (card) card.scrollIntoView({ block: "center" });
    else if (performance.now() < until) requestAnimationFrame(look);
  };
  requestAnimationFrame(look);
}

/** My Bragnan → Assistant, at the card that says how often a request goes on by itself at a limit. */
export function openGoOnAlone() {
  useUi.getState().openSettings("agent");
  showCard("go-on-alone");
}

/** Administration → Shared models, at the card that says how far one request goes. */
export function openRequestLimits() {
  useUi.getState().openSettings("providers");
  showCard("options-requests");
}
