import { expect, it } from 'vitest';
import { NAVIGATION_COPY } from '@/content/landing/navigation.ts';
import { LOCALES } from '@/domain/locale.ts';
import { REPOSITORY_URL } from '@/domain/site.ts';
import { renderAstro } from '@/testing/renderAstro.ts';
import Header from './Header.astro';

for (const locale of LOCALES) {
  const copy = NAVIGATION_COPY[locale];

  it(`renders the brand and ordered section links in ${locale}`, async () => {
    const html = await renderAstro(Header, { props: { locale, copy } });
    const brand = html.match(/<a [^>]*href="#top"[^>]*>(.*?)<\/a>/s)?.[1];
    expect(brand).toContain('src="/gashuu/assets/logo-mark.svg"');
    expect(brand?.replace(/<[^>]+>/g, '').trim()).toBe('gashuu');

    const nav = html.match(/<nav .*?<\/nav>/s)?.[0] ?? '';
    expect(nav).toContain(`aria-label="${copy.navLabel}"`);
    const links = [...nav.matchAll(/<a [^>]*href="([^"]+)"[^>]*>(.*?)<\/a>/gs)];
    expect(links.map(([, href, text]) => [href, text.trim()])).toEqual([
      ['#reading', copy.links.reading],
      ['#download', copy.links.download],
      ['#faq', copy.links.faq],
    ]);
  });

  it(`identifies the current language and names the GitHub link in ${locale}`, async () => {
    const html = await renderAstro(Header, { props: { locale, copy } });
    const group = html.match(/<div [^>]*role="group".*?<\/div>/s)?.[0] ?? '';
    expect(group).toContain(`aria-label="${copy.languageLabel}"`);
    const choices = group.match(/<a [^>]*>.*?<\/a>/gs) ?? [];
    expect(choices).toHaveLength(2);
    for (const language of LOCALES) {
      const link = choices.find((a) => a.includes(`data-locale-choice="${language}"`));
      expect(link).toContain(`href="/gashuu/${language}/"`);
      expect(link).toContain(` lang="${language}"`);
      expect(link).toContain(`hreflang="${language}"`);
      expect(link).toContain(
        language === 'ja' ? 'aria-label="JA 日本語"' : 'aria-label="EN English"',
      );
      expect(link?.replace(/<[^>]+>/g, '').trim()).toBe(language.toUpperCase());
      if (language === locale) expect(link).toContain('aria-current="true"');
      else expect(link).not.toContain('aria-current=');
    }

    const github = html.match(/<a [^>]*title="GitHub"[^>]*>.*?<\/a>/s)?.[0];
    expect(github).toContain(`href="${REPOSITORY_URL}"`);
    expect(github).toContain(`aria-label="${copy.githubLabel}"`);
    expect(github).toContain('target="_blank"');
    expect(github).toContain('rel="noopener noreferrer"');
    expect(github).toMatch(/<svg[^>]*aria-hidden="true"/);
  });
}
