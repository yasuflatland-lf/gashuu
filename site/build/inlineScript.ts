import { existsSync } from 'node:fs';
import { isAbsolute } from 'node:path';
import { build } from 'vite';

export async function bundleInlineScript(entry: string) {
  const result = await build({
    configFile: false,
    logLevel: 'silent',
    build: {
      write: false,
      lib: { entry, formats: ['iife'], name: 'RootRedirect' },
    },
  });
  const bundle = Array.isArray(result) ? result[0] : result;
  if (!('output' in bundle)) throw new Error('Expected an inline script bundle');
  const chunk = bundle.output.find((item) => item.type === 'chunk' && item.isEntry);
  if (chunk?.type !== 'chunk') throw new Error('Missing inline script entry');
  const script = chunk.code.replace(/<(?=\/script)/gi, '\\x3c');
  const watchFiles = chunk.moduleIds.filter((id) => isAbsolute(id) && existsSync(id));
  return { script, watchFiles };
}
