import type { Locale } from '../domain/locale.ts';
import type { SiteCopy } from './copy.ts';
import { en } from './en.ts';
import { ja } from './ja.ts';

export const COPY: Readonly<Record<Locale, SiteCopy>> = { ja, en };
