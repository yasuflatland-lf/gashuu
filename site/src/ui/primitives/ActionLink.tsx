import type { JSX, ReactNode } from 'react';

const variants = {
  filled: 'bg-cream text-ink hover:bg-cream-alt',
  outlined: 'border border-cream bg-transparent text-cream hover:bg-ink-hover',
};

export function ActionLink(props: {
  href: string;
  variant: 'filled' | 'outlined';
  className?: string;
  children: ReactNode;
}): JSX.Element {
  const { href, variant, className = '', children } = props;
  return (
    <a
      href={href}
      className={`inline-flex h-fib-55 items-center justify-center px-fib-21 text-note ${variants[variant]} ${className}`.trim()}
    >
      {children}
    </a>
  );
}
