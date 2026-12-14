# Design system

What exists is said as existing; everything else is planned for M9.25 and not
implemented.

## Today

`apps/desktop/src/app.css` holds colour tokens of the shadcn-svelte kind for a
light and a dark theme: background, panel, card, popover, primary, secondary,
muted, accent, destructive, success, warning, border, input, ring. Corners are
square. Components are those of shadcn-svelte where they work and native controls
where they do not (CLAUDE.md, environment notes). Type sizes are written into
the components. There are no tokens for spacing, type, elevation or motion, no
density setting and no *as the system* theme.

## Proposed

`apps/desktop/prototypes/tokens.css`, used by the prototypes only, for the owner to
judge in both themes.

| | Proposal |
| --- | --- |
| Colour | Neutral grounds with a trace of blue; **one** accent, for what is chosen and the main action. Green, amber and red appear only where an outcome or a problem is said, and never without a word or a sign beside them |
| Grounds | application, canvas, surface, second surface, raised; depth by ground first, by shadow only for what floats or is held |
| Type | 11, 12, 13 and 16 px; nothing smaller. Segoe UI on Windows, the system's elsewhere; figures of equal width |
| Corners | 6 and 8 px for what is pressed or filled in, 12 for nodes and small sheets, 18 for panels and documents |
| Lines | none between panes and around fields; a sheet is told from the ground by its light and a soft shadow |
| Row | 28 px |
| Motion | seven durations of 80 to 220 ms, two curves; nothing for what follows the pointer |

Contrast, computed from the tokens (text on its ground, lowest of five grounds):

| | Light | Dark |
| --- | --- | --- |
| Text / second / third | 14.0 / 6.9 / 4.7 | 12.6 / 7.5 / 5.0 |
| Accent as text | 5.2 | 6.3 |
| Good / warning / bad as text | 5.3 / 4.6 / 5.2 | 7.6 / 8.5 / 5.6 |
| Text on the main button | 5.9 | 7.7 |

4.5 is the least for text of this size (WCAG 2, AA). Disabled text and lines are
not in the table.

## Planned

**Colour** (section 12 of the specification): application, workspace and canvas
background; primary, secondary and elevated surface; hover, active and selected
surface; border and divider; primary, secondary, muted and disabled text; one
accent; focus; success, warning, error, information. Outcomes keep the colours
the application defines ([../datasets.md](../datasets.md#outcomes)).

**Type and numbers** (13): sizes, weights and line heights as tokens; tabular
figures; one way to show units, precision, missing, undefined and invalid
values. The exact value stays available.

**Density and scaling** (14): comfortable and compact; both themes with equal
care; contrast measured, not assumed.

## Motion

Starting values from section 23, to be judged on real interactions and changed:

| Interaction | Duration |
| --- | --- |
| Direct manipulation by pointer | immediate, no easing |
| Hover, press | 60–100 ms |
| Picking an object up | 80–120 ms |
| Menu, popover | 100–140 ms |
| Placing a node | 100–160 ms |
| Unfolding properties | 120–180 ms |
| Panel | 150–220 ms |
| Workspace | 120–200 ms |
| Deliberate movement of the view | 180–280 ms |
| Automatic layout | 200–300 ms |

Rules: what follows the pointer is never eased. A transition can be interrupted
and goes on from where it is. Nothing waits for it, nothing queues behind it. The
meaning never depends on having seen it. With *reduced motion* it is replaced by
the end state, with the same feedback. Motion hides no slowness.

Nothing is drawn continuously for decoration: no pulsing, no glow, no moving
background, no animated wires.
