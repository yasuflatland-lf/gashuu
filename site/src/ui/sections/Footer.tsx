import type { SiteCopy } from '../../content/copy.ts';
import { Surface } from '../primitives/Surface.tsx';
import { TextLink } from '../primitives/TextLink.tsx';

export function Footer(props: { copy: SiteCopy['footer'] }) {
  const { copyright, credit } = props.copy;
  return (
    <Surface
      tone="dark"
      as="footer"
      className="flex flex-wrap justify-between gap-x-fib-55 gap-y-fib-21 px-page py-fib-55 text-note wide:py-fib-89"
    >
      <p>{copyright}</p>
      <p>
        {credit.before}
        <TextLink href="https://www.peppercarrot.com">Pepper&amp;Carrot</TextLink>
        {credit.between}
        <TextLink href="https://creativecommons.org/licenses/by/4.0/">CC BY 4.0</TextLink>
        {credit.after}
      </p>
    </Surface>
  );
}
