import type { SiteCopy } from '../../content/copy.ts';
import { SectionHeading } from '../primitives/SectionHeading.tsx';
import { Surface } from '../primitives/Surface.tsx';

export function Faq(props: { copy: SiteCopy['faq'] }) {
  return (
    <Surface
      tone="alt"
      as="section"
      id="faq"
      className="grid grid-cols-1 gap-fib-55 px-page py-fib-89 wide:grid-cols-[minmax(0,1fr)_minmax(0,1.618fr)] wide:gap-fib-89 wide:py-fib-144"
    >
      <SectionHeading>{props.copy.heading}</SectionHeading>
      <div>
        {props.copy.items.map(({ question, answer }, index) => (
          <details key={question} open={index === 0} className="group border-b border-line">
            <summary className="flex cursor-pointer list-none justify-between gap-fib-13 py-fib-34 text-body font-bold group-first:pt-fib-13 group-open:pb-fib-13 [&::-webkit-details-marker]:hidden">
              {question}
              <span aria-hidden="true" className="group-open:hidden">
                +
              </span>
              <span aria-hidden="true" className="hidden group-open:inline">
                −
              </span>
            </summary>
            <p className="pb-fib-34 text-body text-muted">{answer}</p>
          </details>
        ))}
      </div>
    </Surface>
  );
}
