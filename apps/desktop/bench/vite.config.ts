import { svelte } from '@sveltejs/vite-plugin-svelte';
import tailwindcss from '@tailwindcss/vite';
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vite';

const at = (path: string) => fileURLToPath(new URL(path, import.meta.url));
export default defineConfig({
  root: at('.'),
  base: './',
  plugins: [tailwindcss(), svelte()],
  resolve: { alias: { $lib: at('../src/lib'), 'node:fs': at('./node.ts'), 'node:path': at('./node.ts') } },
  build: { target: 'es2022', outDir: 'dist', emptyOutDir: true, chunkSizeWarningLimit: 9000, rollupOptions: { input: { index: at('./index.html'), playground: at('./playground.html') } } },
});
