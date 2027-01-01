import {
  experimental_AstroContainer as AstroContainer,
  type ContainerRenderOptions,
} from 'astro/container';

type Options = Pick<ContainerRenderOptions, 'props' | 'slots'> & { url?: string | URL };

export async function renderAstro(
  component: Parameters<AstroContainer['renderToString']>[0],
  { url, ...options }: Options = {},
): Promise<string> {
  const container = await AstroContainer.create();
  return container.renderToString(component, {
    ...options,
    request: url ? new Request(url) : undefined,
  });
}
