# User experience: what holds for every new piece of interface

Permanent since 2026-12-13
([specification](../specifications/m9.25-ui-ux-product-experience.md)). The redesign is the work of M9.25 and
has begun in the application: look and arrangement of the window are those the owner approved, the graph's gestures, the viewer, the project and the studios are still the old ones inside. This page is what a change to `apps/desktop` follows until then
and afterwards.

| Document | Content |
| --- | --- |
| This page | Principles, rules, questions of a review |
| [design-system.md](design-system.md) | Tokens: colour, type, spaces and sizes, numbers, states of every component, contrast, motion |
| [extensions.md](extensions.md) | How what an extension registers appears in the window, for its authors |
| [windows.md](windows.md) | Detached views and several monitors: what there is, what Tauri allows, what was not verified |
| [audit.md](audit.md) | How the interface is arranged today and what follows from it |
| [concepts.md](concepts.md) | Three arrangements, compared, and a recommendation |
| [known-problems.md](known-problems.md) | What is wrong today, with the place in the code |
| [surfaces.md](surfaces.md) | The review of M9.25 by surface: problem, change, what is open |
| [playground.md](playground.md) | The interaction playground for developers: one behaviour at a time, two variants side by side |
| [interactions.md](interactions.md) | The interaction catalogue, made of [interactions.json](interactions.json): graph, viewer, annotation, properties, datasets, studios, debugging, experiments, tasks, commands |

## The window

The graph is the ground and fills what the sheets leave. Three things are always
in the same place: the bar at the top (`TopBar.svelte`, on the ground, not a
sheet), the panel on the left and the bar below the graph. The properties come
with a chosen node and leave a quarter of a second after nothing is chosen (a
choice made again at once keeps them). Their header pins them (they stay with
nothing chosen) or puts them away until the bar below the graph or Ctrl Shift B
calls them back. When a panel that comes covers what is chosen, the graph moves
once, just far enough, on the side that was taken (`graph/uncover.ts`); never
during a press, a drag, a wire or a carry, and never back.
Where something new goes:

| What it is | Where |
| --- | --- |
| Another place to work (workflow, datasets, calibration, learning) | the place switch at the top left (`PlaceSwitch.svelte`, Alt 1 to 4); it stands there in every place. An extension adds one with `contributePlace` (`shell/places.ts`): it is listed after the four, gets a command `go.<id>` with its keys, fills the window below the top bar, and the other places keep what they show |
| Another workflow | a tab in the top bar; the name of the active one opens its file menu |
| A subject one works from (inputs, files, versions, a list) | one entry in `sideViews()` or a contribution to the area `left`, with its group, hint and count; the panel's own switch lists them (Ctrl 1 to 9) |
| What concerns the selected thing | the properties on the right, in a section |
| What is done with the open file | the file menu |
| Running, debugging, finding, seeing all of the graph | the bar below the graph (`Toolbar.svelte`); with several nodes chosen it becomes what can be done with them |
| What a run or a check said | the panel below the graph, closed until one wants it |
| Something that follows every change by itself | the `Live` switch (`components/ui/live`), the same wherever it appears |
| Anything that can be done | `commands` in `extensibility/registry.ts`: it is then found by Ctrl K and has its key |

The bar below the graph keeps one line and starts at the left edge of the graph,
so that Run does not move when what follows it changes. Run, Debug, Live, undo and
the state are always there; with several nodes chosen, the tools of the view (find,
note, zoom, map) give way to the arrangement tools. When the graph is narrow, zoom,
the map and undo go first, then the words beside the icons (container queries on its
width), and the *More tools* menu at its end has what went. Live shows what the model
says the runs do: off, unavailable with the reason, on and waiting, a change about to
run, running and stopping (the ring turns only then), and a last run that failed. The two switches (`components/ui/switcher`)
open a grouped list: arrows, a letter for the first item it begins, Enter. While
something is carried that belongs in another place, the place list opens by
itself so that it can be put there.

Sheets lie 10 pixels apart (`shell/layout.ts` computes every box in pixels); the
gap between two of them is the handle (`Grip.svelte`), 16 pixels wide for the hand,
and follows it without a transition. Opening and closing takes 160 ms, can be
turned round at any moment and takes none where a person wants less movement. The
graph stays where it is in the window whatever happens around it.

What a window keeps has three owners ([ADR 0081](../adr/0081-several-documents-in-one-window.md)):
`shell` for the person, `project.memory` for a folder, `model.memory` for a file. A
list that is scrolled says so with `use:scrolled`. Never a fourth store.

A container that can be put away names the control that brings it back
(`data-opener="<test id>"`); the scenarios in `e2e/` open it the way a person does.
`pnpm check:window` looks at the window in a page with made-up answers: panels, menus,
keyboard, sizes and themes. It is not the application.

## Principles

1. Content first: the picture, the graph and the numbers; the interface around
   them is quiet.
2. Simple tasks feel simple.
3. Advanced functions are within reach and do not dominate.
4. The interface adapts to the task at hand.
5. Progressive disclosure: one configuration that unfolds, never a *basic* and
   an *advanced* mode that mean different things.
6. Spatial and visual continuity.
7. Immediate feedback.
8. Predictable: controls do not move by themselves.
9. Mistakes can be taken back.
10. The context of the person is kept: place, zoom, selection, filter.
11. No decision that is not needed.
12. Little pointer travel and little repetition.
13. Direct manipulation where it fits.
14. A way by keyboard for everything that matters.
15. The state shown is the real one: not "saved" before it is, not "completed"
    before it is, not "approved" before a person did.
16. The application stays usable during long work.
17. Professional functions can be found.
18. Made for long days: density, contrast, calm.
19. Accessible: focus, names, contrast, reduced motion, never colour alone.
20. Extensible, and correct before pretty.

Minimal means ordered, not less: no capability is removed because it is hard to
place, and no warning, error or invalid measurement is hidden for looks.

## Rules until the redesign

A change to the interface made before M9.25 keeps the existing stack and look,
and:

- **adds no permanent panel and no permanent toolbar button.** A new function
  goes where its object is selected, or into a section that is closed at first;
- shows the essential parameters first; what rarely changes is folded away;
- keeps meaning out of the component: the operation is in a service, the
  component asks for it. Where a thing is while it is dragged is the component's
  own; what results is **one** command and one undo step;
- names its action once, in a method of a model class, so that a command
  palette, a menu and a key can reach the same one later;
- guards against late answers: an answer names what it belongs to and is dropped
  when that is no longer shown;
- never covers the window while something else could still be used, and can be
  cancelled when it takes longer than a moment;
- puts an error where it arose, with what to do about it;
- uses the tokens of `app.css`, no colour of its own.

## Questions of a review

For every significant new piece of interface, answered in the pull request:
what is the person trying to do, and how many steps does it take? What is
visible that this task does not need? Does it behave like the same thing
elsewhere? What happens while it waits, when it fails, when it is cancelled?
What is lost when the person goes away and comes back? How is it done without a
mouse, without colour, without motion? Can an extension take part? Who looked at
it, and at what: a test, a screenshot or the running application?

Automated tests show that it works. Whether it is pleasant is for a person to
say, and nothing here may claim that one did when none did.
