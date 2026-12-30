import type { JSX, ReactNode } from 'react';

export function SectionHeading(props: { children: ReactNode }): JSX.Element {
  return <h2 className="text-heading font-normal">{props.children}</h2>;
}
