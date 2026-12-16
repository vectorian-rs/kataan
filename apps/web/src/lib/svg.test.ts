import { expect, test } from 'bun:test';
import { svgoOptimizer } from 'astro/config';

// Our css-what override crosses SVGO's declared major version. Exercise the
// selector parser and matcher through Astro, not a separately installed copy.
test('Astro can inline SVG styles selected by class', async () => {
  const svg = await svgoOptimizer().optimize(
    '<svg xmlns="http://www.w3.org/2000/svg"><style>path.mark{fill:red}</style><path class="mark" d="M0 0h8v8z"/></svg>',
    'selector.svg',
  );
  expect(svg).toContain('<path');
  expect(svg).toContain('fill:red');
  expect(svg).not.toContain('<style');
});
