import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';
import { devPages } from './build/devPages.ts';
import { SITE_BASE } from './src/domain/site.ts';

// base: served from the GitHub Pages project subpath (yasuflatland-lf.github.io/gashuu).
export default defineConfig({
  base: SITE_BASE,
  appType: 'mpa',
  plugins: [react(), tailwindcss(), devPages()],
});
