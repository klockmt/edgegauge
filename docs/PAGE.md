# The page

What the page must do and how it looks. Its order and touch use come from the mockup in `docs/mockups/3-opencode-mobile/`
(open its `index.html`, with `?state=problem` or `?state=offline`; its figures are made up). Its look is that of the
owner's terminal since 2026-12-25: black, white and red, flat blocks of grey with square corners and no frames, a
coloured bar on the left of a block that needs attention, and the chosen period in reverse video.

A chart is a panel of round lamps, 4 px each, dim where they are off. The line is green, or in the colour of the
problem its block has. On the network's chart what is received rises from the middle in green and what is sent hangs
from it in blue, both on one scale. A gap in the history stays dark.
Brighter rows mark 20, 40, 60 and 80 on the charts in percent and in °C, where one row of lamps is 5, and the zero in
the middle of the network's chart; their figures are on the left.

It shows the health of a few small servers to one person, who opens it mostly on a phone, for a few seconds, to answer
"is everything all right?", and sometimes on a PC to look closer.

## Order of importance

1. Is everything all right? If not, what is wrong, on which machine, since when.
2. CPU, memory, disk, network and temperature of the machine, with a chart where history exists. The
   cores and their frequencies, opened on demand, come right after the CPU.
   Of the disks only `/` has a block, and another one while it asks for attention; every disk and partition, as `lsblk`
   lists them, opens on demand below it.
3. Details, opened on demand: processes, containers (only where there are any), the machine's
   plugin, system.

## Rules

- Plain words, sentence case, numbers and plurals by the page's language.
- `null` reads "no data", never 0. Figures of a machine that does not answer look old and say how old they are.
- Attention is orange, a problem is red, and both also carry a word and a sign: never colour alone.
- Works from 360 x 800 up with no sideways scroll, with text at 200%, and on a phone held sideways. Touch targets of
  44 px. Text contrast of WCAG AA. Everything reachable by keyboard in the order it is seen, visible focus, real buttons
  and headings, `prefers-reduced-motion` respected.
- No request leaves the page: no CDN, no web font service. The bundled font is OFL, with its licence beside it.
- The font is JetBrains Mono, the one of the owner's terminal, in regular and bold. Only its Latin part, four arrows
  and the lines of a tree are bundled, 17 KB each. To cut it again, once per weight:

  ```sh
  uvx --from 'fonttools[woff]' pyftsubset JetBrainsMonoNerdFontMono-Regular.ttf --flavor=woff2 \
    --layout-features=kern,mark,ccmp --output-file=web/jetbrains-mono-regular.woff2 \
    --unicodes=U+0020-007E,U+00A0-017F,U+2010-2015,U+2018-201F,U+2022,U+2026,U+2032,U+2033,U+20AC,U+2190-2193,U+2212,U+2260,U+2264,U+2265,U+2500,U+2502,U+2514,U+251C
  ```

- A pixel by the age of the figures: green while answers come, red after 5 s without one, grey while connecting. The
  text beside it says the same.
- Motion only shows a change: the blocks appear one after the other when the page opens, a chart
  moves when a point comes and lights up from the left when the page opens. Another
  period zooms the charts through time, held at "now". A gauge fills cell by cell, a fold
  slides, the pixel pulses with each answer. Figures change at once. Nothing moves for a person who asked for less
  motion.
- No logs section.

## What the mockup does not show yet

From the design review of 2026-12-24. Needed in v0.1:

- Touching a problem leads to the part of the page that shows it.
- The age of the figures is visible also when everything is all right.
- The chosen period stands out by more than a shade of grey (it is in reverse video).
- Text sizes in `rem`, so that the browser's own text size counts.
- A light theme that follows the system, with its contrast measured again.
- English and Portuguese from one table of texts.
- Loading: a sentence over still grey lines, no animation. The first period shows its panels
  unlit while it loads, so that nothing jumps; a period chosen later leaves the charts before it until its own come.
- First run: "history is still being collected" in place of an empty chart.
- A figure that was never read says so, without an empty chart.
- The process that uses the most is named as such, and decimals are consistent.

Needed with the hub (v0.3):

- With many problems, the first three and "N more", so that the other machines stay on the first screen.
- With many machines, those with problems first and the healthy ones in one line each.
