import { REPOSITORY_URL } from '../domain/site.ts';
import { sampleRelease } from './sampleRelease.ts';

globalThis.fetch = async () => {
  console.log('fixture release request');
  if (process.env.FIXTURE_FAILURE) throw new Error(`offline ${process.env.GITHUB_TOKEN}`);
  const { tag, publishedOn, downloads } = sampleRelease;
  const urls = [
    ...Object.values(downloads),
    `${REPOSITORY_URL}/releases/download/${tag}/SHA256SUMS`,
  ];
  return Response.json([
    {
      tag_name: tag,
      draft: false,
      prerelease: false,
      published_at: `${publishedOn}T12:00:00Z`,
      html_url: `${REPOSITORY_URL}/releases/tag/${tag}`,
      assets: urls.map((url, index) => ({
        name: url.split('/').at(-1),
        browser_download_url: url,
        state: 'uploaded',
        size: url.endsWith('SHA256SUMS') ? 425 : Object.values(sampleRelease.sizes)[index],
      })),
    },
  ]);
};
