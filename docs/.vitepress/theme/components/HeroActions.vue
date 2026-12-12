<script setup lang="ts">
import { computed } from "vue";
import { useData, withBase } from "vitepress";
import { ICONS } from "../icons";

/** The home page's buttons (`heroActions` in its frontmatter), each with a Tabler icon. The
 * theme's own `hero.actions` has no room for one. */
interface Action {
  text: string;
  link: string;
  icon?: string;
  theme?: "brand" | "alt";
  /** `_blank` for a page that is not part of this site (the demo). */
  target?: string;
}
const { frontmatter } = useData();
const actions = computed(() => (frontmatter.value.heroActions ?? []) as Action[]);
const external = (link: string) => /^[a-z]+:/i.test(link);
</script>

<template>
  <div v-if="actions.length" class="br-hero-actions">
    <a
      v-for="a in actions"
      :key="a.link"
      class="br-hero-action"
      :class="a.theme ?? 'alt'"
      :href="external(a.link) ? a.link : withBase(a.link)"
      :target="a.target ?? (external(a.link) ? '_blank' : undefined)"
      :rel="external(a.link) ? 'noreferrer' : undefined"
    >
      <component
        :is="ICONS[a.icon]"
        v-if="a.icon && ICONS[a.icon]"
        :size="18"
        stroke-width="2"
        aria-hidden="true"
      />
      {{ a.text }}
    </a>
  </div>
</template>
