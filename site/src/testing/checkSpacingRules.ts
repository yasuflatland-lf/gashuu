import { buildTailwindCss } from '../../build/buildTailwindCss.ts';

export async function checkSpacingRules(componentPath: string, html: string) {
  const spacing = new Set<string>();
  for (const [, classes] of html.matchAll(/\sclass="([^"]*)"/g)) {
    for (const token of classes.split(/\s+/)) {
      if (/(^|:)!?-?(?:[pm][xytrblse]?|gap)-/.test(token)) spacing.add(token);
    }
  }

  const css = await buildTailwindCss('src/landing/foundation/theme.css', {
    [componentPath]: [...spacing].join(' '),
  });
  const selectors = new Set(
    [...css.matchAll(/\.((?:\\.|[\w-])+)(?=[\s,{:])/g)].map(([, name]) =>
      name.replace(/\\(.)/g, '$1'),
    ),
  );
  const missing = [...spacing].filter((token) => !selectors.has(token));
  return { spacing, missing };
}
