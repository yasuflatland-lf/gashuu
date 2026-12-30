import { parseLocale } from '../domain/locale.ts';
import { saveLocale } from './savedLocale.ts';

export function rememberLocaleChoice(root: ParentNode, getStorage: () => Storage): void {
  for (const element of root.querySelectorAll('[data-locale-choice]')) {
    element.addEventListener('click', () => {
      const locale = parseLocale(element.getAttribute('data-locale-choice'));
      if (locale) saveLocale(getStorage, locale);
    });
  }
}
