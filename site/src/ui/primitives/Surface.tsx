import type { JSX, ReactNode } from 'react';

const tones = {
  dark: 'bg-ink text-cream [--focus-ring:var(--color-cream)]',
  cream: 'bg-cream text-ink [--focus-ring:var(--color-focus)]',
  alt: 'bg-cream-alt text-ink [--focus-ring:var(--color-focus)]',
};

export function Surface(props: {
  tone: 'dark' | 'cream' | 'alt';
  as?: 'div' | 'header' | 'section' | 'footer';
  id?: string;
  className?: string;
  children: ReactNode;
}): JSX.Element {
  const { tone, as: Tag = 'div', id, className = '', children } = props;
  return (
    <Tag id={id} className={`${tones[tone]} ${className}`.trim()}>
      {children}
    </Tag>
  );
}
