import react from '@astrojs/react';
import tailwindcss from '@tailwindcss/vite';
import { defineConfig } from 'astro/config';
import { bundleInlineScript } from './build/inlineScript.ts';
import { SITE_BASE, SITE_ORIGIN } from './src/domain/site.ts';

const redirect = 'virtual:root-redirect';

export default defineConfig({
  site: SITE_ORIGIN,
  base: SITE_BASE,
  output: 'static',
  outDir: './dist',
  integrations: [react()],
  build: { inlineStylesheets: 'never' },
  vite: {
    build: { assetsInlineLimit: 0 },
    plugins: [
      tailwindcss(),
      {
        name: 'site-build',
        config(_, { command }) {
          return { define: { __SITE_BUILD__: command === 'build' } };
        },
        resolveId(id) {
          if (id === redirect) return `\0${redirect}`;
        },
        async load(id) {
          if (id !== `\0${redirect}`) return;
          const { script, watchFiles } = await bundleInlineScript('src/browser/rootRedirect.ts');
          for (const file of watchFiles) this.addWatchFile(file);
          return `export default ${JSON.stringify(script)}`;
        },
      },
    ],
  },
});
