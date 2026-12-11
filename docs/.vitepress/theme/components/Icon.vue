<script setup lang="ts">
import { computed } from "vue";
import { ICONS } from "../icons";

const props = withDefaults(defineProps<{ name: string; size?: number | string }>(), { size: 18 });
const component = computed(() => {
  const icon = ICONS[props.name];
  if (!icon && import.meta.env.DEV) console.warn(`[docs] Unknown icon "${props.name}"`);
  return icon;
});
</script>

<template>
  <component
    :is="component"
    v-if="component"
    class="br-icon"
    :size="size"
    stroke-width="1.75"
    aria-hidden="true"
  />
</template>
