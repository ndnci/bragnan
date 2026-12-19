<script setup lang="ts">
// The demo is files published beside this site (ADR-0047): an address inside it that depends on
// what its account holds (a task, a file) has no file, and the host answers with this site's 404
// page. It hands the address to the demo, which opens it (apps/web/src/lib/address.ts).
import { useData, withBase } from "vitepress";
import { onMounted } from "vue";

const { page } = useData();
onMounted(() => {
  const demo = withBase("/demo/");
  const { pathname, search } = window.location;
  if (!page.value.isNotFound || !pathname.startsWith(demo) || pathname === demo) return;
  const at = `/${pathname.slice(demo.length)}${search}`;
  window.location.replace(`${demo}?at=${encodeURIComponent(at)}`);
});
</script>

<template></template>
