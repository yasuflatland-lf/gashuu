import { join, relative } from 'node:path';
import type { Plugin } from 'vite';
import { SITE_BASE, sitePath } from '../src/domain/site.ts';
import { loadRelease } from './githubReleases.ts';
import { bundleInlineScript } from './inlineScript.ts';
import { PAGES } from './pages.ts';

export function devPages(): Plugin {
  return {
    name: 'dev-pages',
    apply: 'serve',
    configureServer(server) {
      let release: ReturnType<typeof loadRelease> | undefined;
      server.middlewares.use(async (req, res, next) => {
        try {
          const path = req.url?.split('?')[0];
          if (!path?.startsWith(SITE_BASE)) return next();
          const file = path.slice(SITE_BASE.length) + (path.endsWith('/') ? 'index.html' : '');
          if (!PAGES.some((page) => page.outputFile === file)) return next();

          release ??= loadRelease({ required: false, token: process.env.GITHUB_TOKEN });
          const { renderSite } = await server.ssrLoadModule('/build/renderSite.ts');
          const { renderBody } = await server.ssrLoadModule('/src/entry-server.tsx');
          const files = renderSite({
            release: await release,
            renderBody,
            assets: {
              styles: [],
              scripts: [sitePath('@vite/client'), sitePath('src/browser/main.ts')],
            },
            redirectScript: await bundleInlineScript(
              join(server.config.root, 'src/browser/rootRedirect.ts'),
            ),
          });
          res.setHeader('Content-Type', 'text/html; charset=utf-8');
          res.end(files.get(file));
        } catch (error) {
          next(error);
        }
      });
    },
    handleHotUpdate({ file, server }) {
      if (/^(src|build)\//.test(relative(server.config.root, file))) {
        server.ws.send({ type: 'full-reload' });
        return [];
      }
    },
  };
}
