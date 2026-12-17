import { svelte } from '@sveltejs/vite-plugin-svelte';
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vite';

// The prototypes of M9.25: pages of their own, never part of the application
// (its `index.html` does not know them). Start: pnpm prototypes.
export default defineConfig({
  root: fileURLToPath(new URL('.', import.meta.url)),
  base: './',
  plugins: [svelte()],
  resolve: { alias: { $lib: fileURLToPath(new URL('../src/lib', import.meta.url)) } },
  clearScreen: false,
  server: { port: 1430, strictPort: true, fs: { allow: [fileURLToPath(new URL('../../..', import.meta.url))] } },
  build: { target: 'es2022', outDir: 'dist', emptyOutDir: true, assetsInlineLimit: 1 << 24, cssCodeSplit: false },
  assetsInclude: ['**/*.pgm'],
});
