import type { SiteCopy } from '../../content/copy.ts';
import { sitePath } from '../../domain/site.ts';
import { SectionHeading } from '../primitives/SectionHeading.tsx';
import { Surface } from '../primitives/Surface.tsx';

type ColumnId = SiteCopy['reading']['columns'][number]['id'];

const images = {
  pageTurns: { src: sitePath('assets/reading-page-turns.jpg'), width: 990, height: 612 },
  zoom: { src: sitePath('assets/reading-zoom.jpg'), width: 472, height: 292 },
  resume: { src: sitePath('assets/reading-resume.jpg'), width: 647, height: 400 },
} satisfies Record<ColumnId, { src: string; width: number; height: number }>;

export function Reading(props: { copy: SiteCopy['reading'] }) {
  return (
    <Surface tone="cream" as="section" id="reading" className="px-page py-fib-89 wide:py-fib-144">
      <div className="mb-fib-34 text-center">
        <SectionHeading>{props.copy.heading}</SectionHeading>
      </div>
      <ul className="grid grid-cols-1 gap-fib-55 border-t border-line pt-fib-55 wide:grid-cols-3 wide:gap-column">
        {props.copy.columns.map(({ id, title, text }) => (
          <li key={id}>
            <img {...images[id]} alt="" loading="lazy" className="h-auto w-full" />
            <h3 className="mt-fib-34 text-body font-bold">{title}</h3>
            <p className="mt-fib-8 text-note text-muted">{text}</p>
          </li>
        ))}
      </ul>
    </Surface>
  );
}
