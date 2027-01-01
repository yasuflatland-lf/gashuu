import { cn } from '@/lib/utils.ts';

const variants = {
  primary:
    'min-h-fib-55 rounded-action bg-primary px-fib-21 py-fib-13 font-[550] text-primary-foreground hover:bg-primary-hover',
  outline:
    'min-h-[44px] rounded-action border border-link px-fib-21 py-fib-8 text-link hover:bg-primary hover:text-primary-foreground',
  underline: 'border-b border-underline py-fib-8 hover:text-link-hover',
  text: 'min-h-[32px] text-link underline-offset-4 hover:underline',
};

export function actionClass(variant: keyof typeof variants = 'primary', className?: string) {
  return cn(
    'inline-flex cursor-pointer items-center justify-center gap-fib-13 text-body font-medium leading-normal motion-safe:transition-colors',
    variants[variant],
    className,
  );
}
