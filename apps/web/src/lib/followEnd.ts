"use client";

// An answer being written keeps its last words in view, until the person reads something else in it.

import { useCallback, useEffect, useRef, useState } from "react";
import { boxAround } from "./scrollMemory";

/** Closer than this to an end, it is reached. */
const NEAR = 24;
/** Lower than this, the way to its ends would cover what the box shows. */
const ROOM = 80;
/** How long after a gesture the box still moves because of it. */
const GESTURE = 400;
/** What stays in sight above a card that waits for a decision. */
const ABOVE = 8;
/** What shows of a page under the words: enough to see that it is there. */
const BELOW = 88;
/** The keys that go back up. */
const UP = ["ArrowUp", "PageUp", "Home"];
/** How long the end is still followed once all of it is written. */
const SETTLING = 600;

export interface Ends {
  /** There is more above. */
  above: boolean;
  /** There is more below. */
  below: boolean;
}

/** The room under the words of a box that does not scroll (`--under` of `.run-answer`, globals.css). */
const UNDER = 18;

/**
 * Whether there is more of a scrolling box on each side of what it shows. `room`: what the buttons to its ends add
 * under the words. A box that would hold everything without it has no ends: the buttons would be there only
 * because they are, and what is in the box would slip under the pointer the moment they go.
 */
export function endsOf(
  box: { scrollTop: number; scrollHeight: number; clientHeight: number },
  room = 0,
): Ends {
  if (box.scrollHeight - room - box.clientHeight <= NEAR) return { above: false, below: false };
  return {
    above: box.scrollTop > NEAR,
    below: box.scrollHeight - box.clientHeight - box.scrollTop > NEAR,
  };
}

/**
 * Whether the end is still followed after the box moved from `last`. Only a person who goes back up
 * leaves it, at the first step: the browser moves the box up too, when the text gets shorter for a
 * moment. Going down to the end follows it again.
 */
export function follows(
  was: boolean,
  last: number,
  box: { scrollTop: number; scrollHeight: number; clientHeight: number },
  byPerson: boolean,
): boolean {
  if (box.scrollTop < last) return was && !byPerson;
  return was || (box.scrollTop > last && !endsOf(box).below);
}

/**
 * Where a box goes to show its end: never past the top of what waits for a decision (`data-decide`), whose
 * buttons would be there without what they decide. `card`: how far below the start of the box it begins.
 * `page`: the same for a page under the words (`data-page`), which is no part of what is written: the box goes no
 * further than its first lines, or the words would be out of sight.
 */
export function restOf(
  box: { scrollHeight: number; clientHeight: number },
  card: number | null,
  page: number | null = null,
): number {
  const end = Math.max(0, box.scrollHeight - box.clientHeight);
  if (card === null && page !== null) return Math.min(end, Math.max(0, page + BELOW - box.clientHeight));
  return card === null ? end : Math.min(end, Math.max(0, card - ABOVE));
}

/** A text selected in there. */
function selected(inside: HTMLElement): boolean {
  const selection = document.getSelection();
  return !!selection && !selection.isCollapsed && selection.containsNode(inside, true);
}

/**
 * For what shows a text that may still be `writing`: a ref for the element that holds it, whether there
 * is more on each side, and the way to each end. While it is written, the box that scrolls (this element,
 * or the page around it on a small screen) stays at the end of the text. It stops there when the person
 * scrolls away, points at it, selects some of it or presses a button around it; coming back to the end goes on.
 */
export function useFollowEnd(writing: boolean) {
  const [body, setBody] = useState<HTMLElement | null>(null);
  const [ends, setEnds] = useState<Ends>({ above: false, below: false });
  const isWriting = useRef(false);
  /** What is above it may need less room once it is over: looked at once more. */
  const settled = useRef(() => {});
  useEffect(() => {
    if (writing) {
      isWriting.current = true;
      return;
    }
    // Its last form, and the steps that join it, still move the end.
    const over = setTimeout(() => {
      if (isWriting.current) settled.current();
      isWriting.current = false;
    }, SETTLING);
    return () => clearTimeout(over);
  }, [writing]);
  const box = useRef<HTMLElement | null>(null);
  const following = useRef(true);

  useEffect(() => {
    if (!body) return;
    const found = /auto|scroll/.test(getComputedStyle(body).overflowY) ? body : boxAround(body);
    box.current = found;
    if (!found) return;
    following.current = true;
    let last = found.scrollTop;
    const look = () =>
      setEnds((was) => {
        const room = Math.max(0, (parseFloat(getComputedStyle(body).paddingBottom) || 0) - UNDER);
        const now = found.clientHeight < ROOM ? { above: false, below: false } : endsOf(found, room);
        return was.above === now.above && was.below === now.below ? was : now;
      });
    // What the person last did that moves the box, the finger's or the wheel's momentum included.
    let gesture = -Infinity;
    const onGesture = (e: Event) => {
      if (e instanceof KeyboardEvent && !UP.includes(e.key)) return;
      gesture = performance.now();
    };
    const onScroll = () => {
      const byPerson = performance.now() - gesture < GESTURE;
      if (byPerson) gesture = performance.now();
      following.current = follows(following.current, last, found, byPerson);
      last = found.scrollTop;
      look();
    };
    // A button pressed in the page around it, such as what opens the steps above: what it shows is what they look at.
    const onPress = (e: Event) => {
      const at = e.target instanceof Element ? e.target.closest("button, a, [role='button']") : null;
      if (at && !body.contains(at)) following.current = false;
    };
    // A mouse that rests where the text appeared points at nothing yet: it has to move there.
    let moved = false;
    const onMove = (e: PointerEvent) => {
      if (e.movementX || e.movementY) moved = true;
    };
    const pointed = () => moved && matchMedia("(hover: hover)").matches && body.matches(":hover");
    // The page around it: once there is not enough room for both, what is written takes all of it at once
    // (`data-filled`, globals.css) instead of pushing what is above out line by line.
    const fill = () => {
      if (found === body || !found.clientHeight) return;
      found.style.setProperty("--filled", `${found.clientHeight}px`);
      if (found.scrollHeight > found.clientHeight + 1) found.setAttribute("data-filled", "");
    };
    settled.current = () => {
      found.removeAttribute("data-filled");
      fill();
      onGrowth();
    };
    const onGrowth = () => {
      if (isWriting.current || found.hasAttribute("data-filled")) fill();
      if (isWriting.current && following.current && !pointed() && !selected(body)) {
        const start = found.getBoundingClientRect().top - found.scrollTop;
        const below = (what: string) => {
          const el = body.querySelector(what);
          return el && el.getBoundingClientRect().top - start;
        };
        found.scrollTop = restOf(found, below("[data-decide]"), below("[data-page]"));
        last = found.scrollTop;
      }
      look();
    };
    // The text grows inside; the room left for it changes too (the steps, the composer).
    const growth = new ResizeObserver(onGrowth);
    const watch = () => {
      growth.disconnect();
      growth.observe(found);
      for (const child of body.children) growth.observe(child);
    };
    const parts = new MutationObserver(watch);
    parts.observe(body, { childList: true });
    watch();
    found.addEventListener("scroll", onScroll, { passive: true });
    const gestures = ["wheel", "touchmove", "pointerdown", "keydown"] as const;
    for (const kind of gestures) found.addEventListener(kind, onGesture, { passive: true });
    found.addEventListener("click", onPress);
    const onLeave = () => {
      moved = false;
      onGrowth();
    };
    body.addEventListener("pointermove", onMove, { passive: true });
    body.addEventListener("pointerleave", onLeave);
    return () => {
      growth.disconnect();
      parts.disconnect();
      found.removeEventListener("scroll", onScroll);
      for (const kind of gestures) found.removeEventListener(kind, onGesture);
      found.removeEventListener("click", onPress);
      body.removeEventListener("pointermove", onMove);
      body.removeEventListener("pointerleave", onLeave);
      found.removeAttribute("data-filled");
      settled.current = () => {};
      box.current = null;
    };
  }, [body]);

  const goTo = useCallback((end: "top" | "bottom") => {
    const at = box.current;
    if (!at) return;
    // Before the first step of the way: words may come in between.
    if (end === "top") following.current = false;
    const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
    at.scrollTo({ top: end === "top" ? 0 : at.scrollHeight, behavior: calm ? "auto" : "smooth" });
  }, []);
  return { ref: setBody, ends, goTo };
}
