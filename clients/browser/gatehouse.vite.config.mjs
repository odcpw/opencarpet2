import { defineConfig } from 'vite';
import { fileURLToPath } from 'node:url';

export default defineConfig({
  base: './',
  publicDir: false,
  build: { rollupOptions: { input: fileURLToPath(new URL('./gatehouse.html', import.meta.url)) } },
});
