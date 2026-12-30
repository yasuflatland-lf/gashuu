import { chooseLocale } from '../domain/locale.ts';
import { redirectTarget } from './redirectTarget.ts';
import { readSavedLocale } from './savedLocale.ts';

const locale = chooseLocale({
  saved: readSavedLocale(() => window.localStorage),
  browserLanguage: navigator.languages?.[0] ?? navigator.language,
});
const target = redirectTarget(locale, location);
if (target !== null) location.replace(target);
