<script setup lang="ts">
import { computed } from "vue";
import { useData, withBase } from "vitepress";
import { IconArrowRight } from "@tabler/icons-vue";
import { ICONS } from "../icons";

/** The home page's feature cards (`featureCards` in its frontmatter), with Tabler icons. */
interface Feature {
  icon: string;
  title: string;
  details: string;
  link?: string;
}
const { frontmatter, lang } = useData();
const features = computed(() => (frontmatter.value.featureCards ?? []) as Feature[]);
const more = computed(() => (lang.value === "fr" ? "En savoir plus" : "Read more"));
</script>

<template>
  <div v-if="features.length" class="br-features">
    <component
      :is="f.link ? 'a' : 'div'"
      v-for="f in features"
      :key="f.title"
      class="br-feature"
      :href="f.link ? withBase(f.link) : undefined"
    >
      <span class="br-feature-icon">
        <component :is="ICONS[f.icon]" :size="22" stroke-width="1.75" aria-hidden="true" />
      </span>
      <h3>{{ f.title }}</h3>
      <p>{{ f.details }}</p>
      <span v-if="f.link" class="br-feature-more">
        {{ more }} <IconArrowRight :size="14" stroke-width="2" aria-hidden="true" />
      </span>
    </component>
  </div>
</template>
