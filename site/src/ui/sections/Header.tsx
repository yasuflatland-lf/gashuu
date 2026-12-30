import type { SiteCopy } from '../../content/copy.ts';
import type { Locale } from '../../domain/locale.ts';
import { localePath, REPOSITORY_URL } from '../../domain/site.ts';
import { LogoMark } from '../primitives/LogoMark.tsx';
import { Surface } from '../primitives/Surface.tsx';

const linkClass = 'py-fib-13 underline-offset-(--link-underline-offset) hover:underline';
const sectionLinkClass = `hidden wide:inline ${linkClass}`;

function LocaleLink(props: { locale: Locale; current: Locale }) {
  const { locale, current } = props;
  const active = locale === current;
  return (
    <a
      href={localePath(locale)}
      lang={locale}
      hrefLang={locale}
      data-locale-choice={locale}
      aria-label={locale === 'ja' ? 'JA 日本語' : 'EN English'}
      aria-current={active ? 'true' : undefined}
      className={`${linkClass} ${active ? 'text-cream underline' : 'text-soft'}`}
    >
      {locale.toUpperCase()}
    </a>
  );
}

export function Header(props: { copy: SiteCopy['nav']; locale: Locale }) {
  const { copy, locale } = props;
  return (
    <Surface
      tone="dark"
      as="header"
      className="flex flex-wrap items-center justify-between px-page py-fib-21 wide:py-fib-34"
    >
      <a href={localePath(locale)} className="flex items-center gap-fib-13 text-brand font-medium">
        <LogoMark className="size-fib-34 wide:size-fib-55" />
        gashuu
      </a>
      <nav className="flex items-center gap-fib-21 text-note wide:gap-fib-55">
        <a href="#reading" className={sectionLinkClass}>
          {copy.reading}
        </a>
        <a href="#faq" className={sectionLinkClass}>
          {copy.faq}
        </a>
        <a href={REPOSITORY_URL} className={linkClass}>
          GitHub
        </a>
        <span className="flex items-center gap-fib-8">
          <LocaleLink locale="ja" current={locale} />
          <span aria-hidden="true">/</span>
          <LocaleLink locale="en" current={locale} />
        </span>
      </nav>
    </Surface>
  );
}
