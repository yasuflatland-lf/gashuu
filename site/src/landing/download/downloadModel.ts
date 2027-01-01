import { DOWNLOADS_COPY } from '@/content/landing/downloads.ts';
import type { Locale } from '@/domain/locale.ts';
import { PLATFORM_DOWNLOADS, PLATFORMS } from '@/domain/platform.ts';
import type { DownloadKind, Release } from '@/domain/release.ts';

export function downloadPanels(locale: Locale, release: Release) {
  const copy = DOWNLOADS_COPY[locale];
  const debSeparator = locale === 'ja' ? '\u3000' : ' \u00b7 ';
  const megabytes = new Intl.NumberFormat(locale, {
    style: 'unit',
    unit: 'megabyte',
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
  });
  function size(kind: DownloadKind, separator: string) {
    const bytes = release.sizes[kind];
    return bytes && bytes > 0
      ? separator + megabytes.format(bytes / 1_000_000).replaceAll(' ', '\u00a0')
      : '';
  }

  return PLATFORMS.map((platform) => {
    const [primary, deb] = PLATFORM_DOWNLOADS[platform];
    const { name, architecture, format, action } = copy.platforms[platform];
    const separator = '\u3000 /\u3000 ';
    return {
      platform,
      id: `download-${platform}`,
      name,
      action,
      href: release.downloads[primary],
      meta: architecture + separator + format + size(primary, separator),
      deb: deb && { href: release.downloads[deb], label: copy.debLink + size(deb, debSeparator) },
    };
  });
}
