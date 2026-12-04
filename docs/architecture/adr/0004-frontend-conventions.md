# ADR-0004 — Frontend stack and Mantine/Tailwind usage convention

Status: Accepted · Date: 2026-12-04

## Decision
- Next.js (App Router) + React + TypeScript strict. next-intl for EN/FR/IT/ES/DE (catalogs in `packages/i18n`).
- **Mantine** provides interactive, accessible components (Modal, Menu, Select, inputs, notifications, focus traps).
- **Tailwind CSS** is used for layout, spacing and one-off styling only. Design tokens (colors, radii, shadows) are
  CSS variables defined once and consumed by both Mantine's theme and Tailwind's theme — no duplicated palettes.
- Icons: Tabler Icons only. Data: TanStack Query for server state, Zustand for small client UI state.
- Sphere: Three.js via React Three Fiber with an original GLSL shader. Activity canvas: `@xyflow/react`.
  Memory graph: Sigma.js + graphology. Heavy modules are loaded with `next/dynamic` when opened.
- The home screen is the "presence": sphere, radial menu, composer. Features open in modals/panels/fullscreen spaces.
  The design reference is `docs/assets/reference/bragnan-demo.html` (spirit of the UX, not production code).
