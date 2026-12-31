// The page of the streets (ADR-0280). It holds nothing of the person: the points it is told, and a map.
import {
  FullscreenControl,
  LngLatBounds,
  Map as StreetMap,
  Marker,
  NavigationControl,
  Popup,
  setWorkerUrl,
} from "maplibre-gl";
import "./page.css";
import { named, PATIENCE_MS, STREETS, type News, type Order, type Spot, type Streets } from "./index";

/** As close as it opens by itself: the streets around, not a door. */
const CLOSEST = 15;

interface Phone {
  ReactNativeWebView?: { postMessage: (text: string) => void };
  /** How the phone app speaks to this page. */
  bragnanMap?: (order: Order) => void;
}
const here = window as Window & Phone;
const base = document.currentScript instanceof HTMLScriptElement ? document.currentScript.src : location.href;
setWorkerUrl(new URL("worker.js", base).href);

function say(news: News) {
  if (here.ReactNativeWebView) here.ReactNativeWebView.postMessage(JSON.stringify(news));
  else if (window.parent !== window) window.parent.postMessage(news, location.origin);
}

let map: StreetMap | null = null;
let pins: Marker[] = [];
let points: Spot[] = [];
let person: Marker | null = null;

function around(spots: Spot[]) {
  const all = new LngLatBounds();
  for (const p of spots) all.extend([p.lng, p.lat]);
  return all;
}

function pin(spot: Spot, i: number, numbered: boolean): Marker {
  const mark = document.createElement("button");
  mark.type = "button";
  mark.className = "pin";
  mark.setAttribute("aria-label", spot.label);
  const inside = document.createElement("span");
  inside.textContent = numbered ? String(i + 1) : "";
  mark.append(inside);
  return new Marker({ element: mark, anchor: "bottom" })
    .setLngLat([spot.lng, spot.lat])
    .setPopup(new Popup({ offset: 30, closeButton: false, maxWidth: "240px" }).setText(spot.label));
}

/** Where the person is: a dot that nothing presses, moved as they move. */
function stand(spot: Spot | null | undefined) {
  if (!spot || !map) {
    person?.remove();
    person = null;
    return;
  }
  if (!person) {
    const dot = document.createElement("div");
    dot.className = "here";
    dot.setAttribute("role", "img");
    person = new Marker({ element: dot }).setLngLat([spot.lng, spot.lat]).addTo(map);
  }
  person.getElement().setAttribute("aria-label", spot.label);
  person.setLngLat([spot.lng, spot.lat]);
}

function choose(i: number) {
  pins.forEach((p, n) => {
    p.getElement().classList.toggle("chosen", n === i);
    if (p.getPopup()?.isOpen() !== (n === i)) p.togglePopup();
  });
}

function show({ points: spots, here: at, way, dark, language, words }: Streets) {
  stand(null);
  map?.remove();
  points = spots;
  document.documentElement.classList.toggle("dark", dark);
  document.documentElement.lang = language;
  const made = new StreetMap({
    container: "map",
    bounds: around(spots.length > 0 ? spots : at ? [at] : []),
    fitBoundsOptions: { padding: { top: 60, bottom: 40, left: 50, right: 50 }, maxZoom: CLOSEST },
    // The page around it scrolls: the wheel and one finger stay with it.
    cooperativeGestures: true,
    attributionControl: { compact: false },
    dragRotate: false,
    pitchWithRotate: false,
    touchPitch: false,
    locale: words,
  });
  map = made;
  // Theirs named "dark" has names nobody can read.
  made.setStyle(`${STREETS.origin}/styles/${dark ? "fiord" : "liberty"}`, {
    transformStyle: (_, style) => ({
      ...style,
      layers: style.layers.map((layer) =>
        layer.type === "symbol" && layer.layout?.["text-field"]
          ? {
              ...layer,
              layout: {
                ...layer.layout,
                "text-field": named(layer.layout["text-field"], language) as string,
              },
            }
          : layer,
      ),
    }),
  });
  made.touchZoomRotate.disableRotation();
  made.addControl(new NavigationControl({ showCompass: false }), "top-right");
  if (document.fullscreenEnabled) made.addControl(new FullscreenControl(), "top-right");

  pins = spots.map((p, i) => pin(p, i, spots.length > 1).addTo(made));
  pins.forEach((p, i) =>
    p.getElement().addEventListener("click", (e) => {
      // The library opens its words by itself; the others close, and the list beside the map follows.
      e.stopPropagation();
      choose(i);
      say({ news: "chosen", point: i });
    }),
  );

  stand(at);

  const late = window.setTimeout(() => say({ news: "failed" }), PATIENCE_MS);
  made.once("style.load", () => {
    window.clearTimeout(late);
    if (!way || spots.length < 2) return;
    made.addSource("way", {
      type: "geojson",
      data: {
        type: "Feature",
        properties: {},
        geometry: { type: "LineString", coordinates: spots.map((p) => [p.lng, p.lat]) },
      },
    });
    made.addLayer({
      id: "way",
      type: "line",
      source: "way",
      layout: { "line-cap": "round", "line-join": "round" },
      paint: { "line-color": dark ? "#a79bff" : "#5b4bdb", "line-width": 3, "line-dasharray": [1, 2] },
    });
  });
}

function take(order: Order) {
  if ("show" in order) return show(order.show);
  if ("here" in order) return stand(order.here);
  const spot = points[order.go];
  if (!map || !spot) return;
  choose(order.go);
  map.easeTo({ center: [spot.lng, spot.lat], zoom: Math.max(map.getZoom(), CLOSEST) });
}

here.bragnanMap = take;
window.addEventListener("message", (e: MessageEvent<Order>) => {
  if (e.source === window.parent && e.origin === location.origin && typeof e.data === "object") take(e.data);
});
say({ news: "ready" });
