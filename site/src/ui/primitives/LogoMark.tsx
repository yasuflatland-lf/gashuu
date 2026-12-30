import type { JSX } from 'react';
import { sitePath } from '../../domain/site.ts';

export function LogoMark(props: { className?: string }): JSX.Element {
  return <img src={sitePath('assets/logo-mark.svg')} alt="" className={props.className} />;
}
