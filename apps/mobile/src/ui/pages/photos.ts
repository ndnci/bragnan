/**
 * The photos that come with Bragnan (ADR-0266), small, by where the web app serves the whole one: the phone shows them without
 * asking for anything. A test compares them with `contracts/backgrounds.json`.
 */
import type { ImageSourcePropType } from "react-native";

export const PHOTOS: Readonly<Record<string, ImageSourcePropType>> = {
  "/backgrounds/lisbon.webp": require("../../../../web/public/backgrounds/lisbon-small.webp"),
  "/backgrounds/sea.webp": require("../../../../web/public/backgrounds/sea-small.webp"),
  "/backgrounds/mountains.webp": require("../../../../web/public/backgrounds/mountains-small.webp"),
  "/backgrounds/forest.webp": require("../../../../web/public/backgrounds/forest-small.webp"),
  "/backgrounds/ferns.webp": require("../../../../web/public/backgrounds/ferns-small.webp"),
  "/backgrounds/tulips.webp": require("../../../../web/public/backgrounds/tulips-small.webp"),
  "/backgrounds/desert.webp": require("../../../../web/public/backgrounds/desert-small.webp"),
  "/backgrounds/balloon.webp": require("../../../../web/public/backgrounds/balloon-small.webp"),
  "/backgrounds/stars.webp": require("../../../../web/public/backgrounds/stars-small.webp"),
  "/backgrounds/aurora.webp": require("../../../../web/public/backgrounds/aurora-small.webp"),
  "/backgrounds/city.webp": require("../../../../web/public/backgrounds/city-small.webp"),
  "/backgrounds/lights.webp": require("../../../../web/public/backgrounds/lights-small.webp"),
  "/backgrounds/facade.webp": require("../../../../web/public/backgrounds/facade-small.webp"),
  "/backgrounds/wood.webp": require("../../../../web/public/backgrounds/wood-small.webp"),
  "/backgrounds/coffee.webp": require("../../../../web/public/backgrounds/coffee-small.webp"),
};
