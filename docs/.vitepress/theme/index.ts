import DefaultTheme from "vitepress/theme";
import type { Theme } from "vitepress";
import { h } from "vue";
import Icon from "./components/Icon.vue";
import HeroActions from "./components/HeroActions.vue";
import HomeFeatures from "./components/HomeFeatures.vue";
import "./style.css";
import "./callout-icons.css";

export default {
  extends: DefaultTheme,
  Layout: () =>
    h(DefaultTheme.Layout, null, {
      "home-hero-actions-after": () => h(HeroActions),
      "home-features-after": () => h(HomeFeatures),
    }),
  enhanceApp({ app }) {
    app.component("Icon", Icon);
  },
} satisfies Theme;
