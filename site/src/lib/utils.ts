import { createCn } from 'cn/config';

export const cn = createCn({
  extend: {
    theme: {
      text: ['display', 'heading', 'subhead', 'body', 'note', 'nav'],
      spacing: [
        'section',
        'block',
        'label',
        'fib-5',
        'fib-8',
        'fib-13',
        'fib-21',
        'fib-26',
        'fib-34',
        'fib-42',
        'fib-55',
        'fib-68',
        'fib-89',
        'fib-110',
      ],
    },
  },
});
