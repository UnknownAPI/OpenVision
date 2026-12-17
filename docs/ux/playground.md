# Interaction playground

For developers, not part of the application: `apps/desktop/bench/playground.html`
shows the components of the application with the answers of the test backend, one
behaviour at a time, without starting the application or a backend.

```sh
cd apps/desktop
npx vite build --config bench/vite.config.ts
npx vite preview --config bench/vite.config.ts   # then open /playground.html
```

The list holds the behaviours the specification names (section 95): node tray
dragging, node placement, wire connections, magnetic snapping, graph selection,
panel transitions, docking, tab movement, the command palette, property editors,
numeric scrubbing, ROI editing, mask painting, menus, tooltips, notifications,
empty and loading states, light and dark theme, compact density and reduced
motion. Each opens the page of `bench/` that shows it and says what to try there.

**Compare side by side** shows a second frame. Each side has its own theme,
density (compact or comfortable) and reduced motion (the page answers
`prefers-reduced-motion` as the system would and stops every transition), and
may load another build of the page: build the earlier version into
`bench/dist-before` and give `./dist-before/index.html` on one side to see a
change against what was there.

`bench/playground.mjs` (part of `pnpm check:window`) checks that every behaviour
opens in a frame that is ready and that each side gets what it asks for.

Nothing of `bench/` is built into the application or its packages: the
application is built from `vite.config.ts` and `src/`, the playground only from
`bench/vite.config.ts`.
