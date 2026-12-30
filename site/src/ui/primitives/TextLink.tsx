import type { JSX, ReactNode } from 'react';

export function TextLink(props: { href: string; children: ReactNode }): JSX.Element {
  return (
    <a
      href={props.href}
      className="underline decoration-1 underline-offset-(--link-underline-offset)"
    >
      {props.children}
    </a>
  );
}
