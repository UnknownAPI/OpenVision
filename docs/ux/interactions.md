# Interactions

Made from [interactions.json](interactions.json), never edited by hand.

## Put a node from the library onto the canvas

`graph.add-node.drag`

- **Workspace:** workflow
- **Preconditions:** A workflow is open
- **Trigger:** Drag an entry of the library onto the canvas
- **Feedback:** The node itself is taken out of the list and follows the hand; the canvas shows where it lands, what it would be connected to, and opens a connection for it
- **Transient state:** What is carried and what it would do here, asked of the same service that does it (graph/carry.svelte.ts)
- **Result:** One node where it was shown to land, with the connections that were shown
- **Validation:** The backend refuses an unknown type
- **Commit:** One edit command, one undo step
- **Completion:** The node appears from the returned document
- **Cancellation:** Escape or let go of outside the canvas: it goes back to the list, nothing changes
- **Failure:** Error bar
- **Undo:** yes
- **Keyboard:** Enter on the entry
- **Reduced motion:** It is there at once, and back at once
- **Performance target:** Drawn in the frame after the pointer moved
- **Verification:** e2e/placing.mjs (the application, in CI); bench/placing.mjs (a page with stand-in answers); e2e/interaction.mjs measures it
- **Review:** none

## Feed an input from an output

`graph.connect`

- **Workspace:** workflow
- **Preconditions:** Two nodes in the graph shown
- **Trigger:** Drag from one port to another
- **Feedback:** A wire follows the pointer; inputs that do not fit are marked
- **Transient state:** The wire of the graph library
- **Result:** A binding of the input
- **Validation:** Types as the backend judges them
- **Commit:** One edit command, one undo step
- **Completion:** The wire appears when the returned document contains it
- **Cancellation:** Escape or a drop on empty canvas; nothing changes
- **Failure:** Error bar
- **Undo:** yes
- **Keyboard:** Choice of a source in the inspector
- **Reduced motion:** No motion of its own
- **Performance target:** none
- **Verification:** apps/desktop/e2e/foreground-ratio.mjs
- **Review:** none

## Paint or erase a part of a mask

`annotate.stroke`

- **Workspace:** datasets
- **Preconditions:** The draft of a dataset, a sample open, brush or eraser chosen
- **Trigger:** Press, move, release
- **Feedback:** The circle of the brush, as large as what it paints; the stroke is drawn in the frame after the pointer moved
- **Transient state:** The path of the stroke, and strokes whose answer is still out: they stay drawn and are stored in order
- **Result:** The area with the stroke added or taken away; strokes painted faster than the answers go into the same area
- **Validation:** In the data service
- **Commit:** One operation for the whole stroke, one undo step
- **Completion:** The mask returned by the service
- **Cancellation:** Escape or Ctrl+Z while it is painted; nothing changes
- **Failure:** Error bar of the studio
- **Undo:** yes
- **Keyboard:** none
- **Reduced motion:** No motion of its own
- **Performance target:** Drawn in the frame after the pointer moved
- **Verification:** e2e/dataset-studio.mjs; e2e/picture.mjs (the application, in CI); bench/annotate.mjs (a page with stand-in answers); src/lib/data/data.test.ts
- **Review:** none

## Look closer or see more

`viewer.zoom`

- **Workspace:** workflow
- **Preconditions:** A picture is shown
- **Trigger:** Wheel; two fingers on a touchpad; + and −; 1 for a picture pixel per screen pixel; 0 for the whole
- **Feedback:** The picture about the pointer, which keeps the point under it; the zoom is written in the tools
- **Transient state:** None: the view itself
- **Result:** Another scale, from 0.02 to 256 device pixels for one of the picture
- **Validation:** None: only the view changes
- **Commit:** None
- **Completion:** The view stays as it was left
- **Cancellation:** 0 shows the whole again
- **Failure:** None
- **Undo:** no
- **Keyboard:** +, −, 0, 1
- **Reduced motion:** No motion of its own
- **Performance target:** Drawn in the frame after the pointer moved
- **Verification:** src/lib/format.test.ts (a notch is a notch at every display scale); e2e/hidpi.mjs at ratio 1, 2 and the system's; e2e/picture.mjs (the application, in CI)
- **Review:** none

## See another part

`viewer.pan`

- **Workspace:** workflow
- **Preconditions:** A picture is shown
- **Trigger:** Drag the picture; the middle button or the space bar held, with any tool
- **Feedback:** The picture goes with the hand, pixel for pixel; a closed hand
- **Transient state:** Where the hand took the picture
- **Result:** Another part is shown
- **Validation:** None: only the view changes
- **Commit:** None
- **Completion:** The view stays as it was left
- **Cancellation:** Let go of; the view stays
- **Failure:** None
- **Undo:** no
- **Keyboard:** Arrow keys while no handle is chosen
- **Reduced motion:** No motion of its own
- **Performance target:** Drawn in the frame after the pointer moved
- **Verification:** e2e/picture.mjs (the application, in CI); bench/viewer.mjs (a page with stand-in answers)
- **Review:** none

## Give the picture the whole window, and take it back

`viewer.maximise`

- **Workspace:** workflow
- **Preconditions:** A picture is shown
- **Trigger:** The button beside the picture
- **Feedback:** The panel grows from where it is; what belongs to the picture stands beside it
- **Transient state:** None
- **Result:** The same part of the picture, larger; back, exactly the view there was
- **Validation:** None: only the view changes
- **Commit:** None
- **Completion:** The view stays as it was left
- **Cancellation:** The same button
- **Failure:** None
- **Undo:** no
- **Keyboard:** The button is reached with Tab
- **Reduced motion:** It is there at once
- **Performance target:** none
- **Verification:** e2e/picture.mjs (the application, in CI); bench/viewer.mjs (a page with stand-in answers)
- **Review:** none

## Change a shape by one of its handles: move, resize, turn, move a corner

`viewer.handle.move`

- **Workspace:** workflow
- **Preconditions:** A value is edited in the picture
- **Trigger:** Press on a handle or up to 10 px beside it, move, release. Shift keeps the axis, the proportions or steps of 15°; Ctrl snaps to what was found
- **Feedback:** The shape and its size or angle beside the hand; the pointer says which way the handle goes
- **Transient state:** The changed value, asked of the type (`move_handle`), drawn in place of the old one
- **Result:** The value with the handle where the hand let go
- **Validation:** In the type. An outline that would cross itself is refused, with the reason
- **Commit:** One edit command, one undo step
- **Completion:** The value of the returned document
- **Cancellation:** Escape or Ctrl+Z while it is held; nothing changes
- **Failure:** Error in the viewer; the value stays
- **Undo:** yes
- **Keyboard:** [ and ] choose a handle, the arrows move it (viewer.handle.keys); typed coordinates
- **Reduced motion:** No motion of its own
- **Performance target:** Drawn in the frame after the pointer moved
- **Verification:** e2e/roi-editing.mjs; e2e/picture.mjs (the application, in CI); src/lib/panels/spatial.test.ts
- **Review:** none

## Move the whole shape

`viewer.shape.move`

- **Workspace:** workflow
- **Preconditions:** A value is edited in the picture
- **Trigger:** Press on its outline and drag
- **Feedback:** The shape goes with the hand and keeps its distance from it
- **Transient state:** As for a handle
- **Result:** The same shape elsewhere
- **Validation:** In the type
- **Commit:** One edit command, one undo step
- **Completion:** The value of the returned document
- **Cancellation:** Escape; nothing changes
- **Failure:** Error in the viewer; the value stays
- **Undo:** yes
- **Keyboard:** ] chooses the middle, the arrows move it
- **Reduced motion:** No motion of its own
- **Performance target:** Drawn in the frame after the pointer moved
- **Verification:** e2e/picture.mjs (the application, in CI); bench/viewer.mjs (a page with stand-in answers)
- **Review:** none

## Move a handle by exact steps

`viewer.handle.keys`

- **Workspace:** workflow
- **Preconditions:** A value is edited in the picture
- **Trigger:** Arrow keys; with Shift ten pixels
- **Feedback:** As for a handle dragged
- **Transient state:** The value while keys are pressed; it is applied when they rest for 350 ms, or with whatever is done next
- **Result:** One change for all presses in a row
- **Validation:** As for a handle dragged
- **Commit:** One edit command, one undo step
- **Completion:** The value of the returned document
- **Cancellation:** Escape while they have not rested
- **Failure:** Error in the viewer; the value stays
- **Undo:** yes
- **Keyboard:** It is one
- **Reduced motion:** No motion of its own
- **Performance target:** none
- **Verification:** src/lib/panels/spatial.test.ts; e2e/roi-editing.mjs
- **Review:** none

## Put a corner into an outline

`viewer.vertex.insert`

- **Workspace:** workflow
- **Preconditions:** A value is edited in the picture
- **Trigger:** Drag the small handle in the middle of a side
- **Feedback:** The side bends with the hand
- **Transient state:** As for a handle
- **Result:** An outline with one corner more
- **Validation:** In the type; an outline that crosses itself is refused
- **Commit:** One edit command, one undo step
- **Completion:** The value of the returned document
- **Cancellation:** Escape; nothing changes
- **Failure:** Error in the viewer; the value stays
- **Undo:** yes
- **Keyboard:** [ and ] choose the handle, the arrows move it
- **Reduced motion:** No motion of its own
- **Performance target:** Drawn in the frame after the pointer moved
- **Verification:** e2e/picture.mjs (the application, in CI); src/lib/panels/spatial.test.ts
- **Review:** none

## Take one corner out

`viewer.vertex.remove`

- **Workspace:** workflow
- **Preconditions:** A corner is chosen
- **Trigger:** Delete or Backspace
- **Feedback:** The outline without it; the corner after it is chosen
- **Transient state:** None
- **Result:** An outline with one corner less. Never the node of the graph that holds it
- **Validation:** In the type, which says how few corners there may be
- **Commit:** One edit command, one undo step
- **Completion:** The value of the returned document
- **Cancellation:** Undo
- **Failure:** Error in the viewer; the value stays
- **Undo:** yes
- **Keyboard:** It is one
- **Reduced motion:** No motion of its own
- **Performance target:** none
- **Verification:** e2e/picture.mjs (the application, in CI); src/lib/panels/spatial.test.ts
- **Review:** none

## Draw a new value

`viewer.draw`

- **Workspace:** workflow
- **Preconditions:** A value is edited in the picture
- **Trigger:** D, then drag or click corner by corner, as the type says. Shift makes sides equal or corners straight
- **Feedback:** The shape and its size; near the first corner that it ends there; where it would cross itself
- **Transient state:** The corners made so far
- **Result:** A new value in place of the old
- **Validation:** In the type; a crossing side is not made
- **Commit:** One edit command, one undo step
- **Completion:** The value of the returned document
- **Cancellation:** Escape; Backspace, Delete or Ctrl+Z take back the last corner
- **Failure:** Error in the viewer; the value stays
- **Undo:** yes
- **Keyboard:** Typed coordinates in the inspector
- **Reduced motion:** No motion of its own
- **Performance target:** Drawn in the frame after the pointer moved
- **Verification:** e2e/roi-editing.mjs; e2e/picture.mjs (the application, in CI); bench/viewer.mjs (a page with stand-in answers)
- **Review:** none

## Say that something is here, by dragging

`annotate.draw.drag`

- **Workspace:** datasets
- **Preconditions:** The draft of a dataset and a sample are open, the sample is not locked
- **Trigger:** The shape of the class taken, then press, drag, release
- **Feedback:** The shape in the colour of the class, with its size in pixels
- **Transient state:** The shape between press and pointer
- **Result:** An annotation of the class, in pixels of the picture, not yet reviewed
- **Validation:** In the dataset service; a shape without size is none
- **Commit:** One operation of the dataset service, one undo step
- **Completion:** The annotations the service returns
- **Cancellation:** Escape or Ctrl+Z while it is held
- **Failure:** Error bar of the studio; the annotation stays
- **Undo:** yes
- **Keyboard:** none
- **Reduced motion:** No motion of its own
- **Performance target:** Drawn in the frame after the pointer moved
- **Verification:** e2e/dataset-studio.mjs; e2e/picture.mjs (the application, in CI); bench/annotate.mjs (a page with stand-in answers)
- **Review:** none

## Outline something corner by corner

`annotate.draw.clicks`

- **Workspace:** datasets
- **Preconditions:** The draft of a dataset and a sample are open, the sample is not locked
- **Trigger:** Clicks; a click near the first corner or Enter ends it. Shift makes the side straight or of 45°
- **Feedback:** The outline, faintly filled; that a click closes it; where it would cross itself
- **Transient state:** The corners made so far
- **Result:** One annotation
- **Validation:** A side that would cross another is not made, and it is said; then the service
- **Commit:** One operation of the dataset service, one undo step
- **Completion:** The annotations the service returns
- **Cancellation:** Escape gives it up and leaves every annotation; Backspace, Delete or Ctrl+Z take back the last corner
- **Failure:** Error bar of the studio; the annotation stays
- **Undo:** yes
- **Keyboard:** Enter ends it
- **Reduced motion:** No motion of its own
- **Performance target:** Drawn in the frame after the pointer moved
- **Verification:** e2e/picture.mjs (the application, in CI); bench/annotate.mjs (a page with stand-in answers); src/lib/data/data.test.ts
- **Review:** none

## Choose an annotation

`annotate.select`

- **Workspace:** datasets
- **Preconditions:** The draft of a dataset and a sample are open, the sample is not locked
- **Trigger:** Click on its outline or inside, with the tool Select (V); its line in the list
- **Feedback:** Its handles; its line in the list
- **Transient state:** None
- **Result:** It is chosen; nothing is changed
- **Validation:** None
- **Commit:** None
- **Completion:** The annotations the service returns
- **Cancellation:** Escape
- **Failure:** Error bar of the studio; the annotation stays
- **Undo:** no
- **Keyboard:** The list, with Tab and Enter
- **Reduced motion:** No motion of its own
- **Performance target:** Drawn in the frame after the pointer moved
- **Verification:** e2e/dataset-studio.mjs; bench/annotate.mjs (a page with stand-in answers)
- **Review:** none

## Change the shape or the place of an annotation

`annotate.change`

- **Workspace:** datasets
- **Preconditions:** The draft of a dataset and a sample are open, the sample is not locked
- **Trigger:** Drag a handle, up to 10 px beside it, or the whole by its outline or inside
- **Feedback:** The shape with its size, or how far it went
- **Transient state:** The changed shape, asked of the type, in place of the old
- **Result:** The same annotation, changed; a proposal stays one
- **Validation:** An outline that crosses itself is refused, with the reason; then the service
- **Commit:** One operation of the dataset service, one undo step
- **Completion:** The annotations the service returns
- **Cancellation:** Escape or Ctrl+Z while it is held
- **Failure:** Error bar of the studio; the annotation stays
- **Undo:** yes
- **Keyboard:** [ and ] choose a handle; arrows, one pixel, ten with Shift, applied once when they rest for 350 ms
- **Reduced motion:** No motion of its own
- **Performance target:** Drawn in the frame after the pointer moved
- **Verification:** e2e/picture.mjs (the application, in CI); bench/annotate.mjs (a page with stand-in answers); src/lib/data/data.test.ts
- **Review:** none

## Take something away

`annotate.remove`

- **Workspace:** datasets
- **Preconditions:** The draft of a dataset and a sample are open, the sample is not locked
- **Trigger:** Delete or Backspace, or the button in the inspector, which says what it takes
- **Feedback:** It is gone; after a corner the next one is chosen
- **Transient state:** None
- **Result:** While corners are clicked: the last of them. A chosen corner: that corner. Otherwise: the annotation
- **Validation:** In the type and the service
- **Commit:** One operation of the dataset service, one undo step
- **Completion:** The annotations the service returns
- **Cancellation:** Undo
- **Failure:** Error bar of the studio; the annotation stays
- **Undo:** yes
- **Keyboard:** It is one
- **Reduced motion:** No motion of its own
- **Performance target:** none
- **Verification:** src/lib/data/data.test.ts, "takes away one thing at a time"
- **Review:** none

## Make the brush larger or smaller

`annotate.brush.size`

- **Workspace:** datasets
- **Preconditions:** Brush or eraser
- **Trigger:** Ctrl and the wheel, [ and ], or the slider among the tools
- **Feedback:** The circle under the pointer is what is painted
- **Transient state:** None
- **Result:** Another radius in pixels of the picture; not while a stroke is painted
- **Validation:** None
- **Commit:** None
- **Completion:** The state stays as it was left
- **Cancellation:** The other way
- **Failure:** None
- **Undo:** no
- **Keyboard:** [ and ]
- **Reduced motion:** No motion of its own
- **Performance target:** Drawn in the frame after the pointer moved
- **Verification:** e2e/picture.mjs (the application, in CI), which measures the painted area; src/lib/data/data.test.ts
- **Review:** none

## Change what is drawn

`annotate.class`

- **Workspace:** datasets
- **Preconditions:** The draft of a dataset and a sample are open, the sample is not locked
- **Trigger:** 1 to 9, or the class in the list
- **Feedback:** The class is marked; the tools take its colour and shape
- **Transient state:** None
- **Result:** The class, with the tool it was last drawn with
- **Validation:** None
- **Commit:** None
- **Completion:** The state stays as it was left
- **Cancellation:** Another class
- **Failure:** None
- **Undo:** no
- **Keyboard:** 1 to 9
- **Reduced motion:** No motion of its own
- **Performance target:** none
- **Verification:** e2e/picture.mjs (the application, in CI); bench/annotate.mjs (a page with stand-in answers)
- **Review:** none

## Go to the next or the last sample

`annotate.step`

- **Workspace:** datasets
- **Preconditions:** A dataset is open
- **Trigger:** N and P, Page Down and Page Up, the arrows above the picture
- **Feedback:** After 150 ms without an answer, that it is opened
- **Transient state:** The sample that is left, whole, until the next one is there: name, picture and shapes change at once
- **Result:** Another sample; presses in a row go as many samples further
- **Validation:** None
- **Commit:** None
- **Completion:** The state stays as it was left
- **Cancellation:** The other way
- **Failure:** Error bar; the sample that was open stays
- **Undo:** no
- **Keyboard:** N, P
- **Reduced motion:** No motion of its own
- **Performance target:** none
- **Verification:** e2e/picture.mjs (the application, in CI); src/lib/data/data.test.ts
- **Review:** none

## Point at something and let a model outline it

`annotate.assist`

- **Workspace:** datasets
- **Preconditions:** A model that takes points was chosen
- **Trigger:** Click on it, Shift and click beside it, or drag a box
- **Feedback:** The point at once; that it is looked for; what was found, dashed
- **Transient state:** The points and what was found, which belongs to them only: a late answer for others is dropped
- **Result:** A proposal, after Enter or Keep
- **Validation:** A person has to confirm it before it is truth
- **Commit:** One operation of the dataset service, one undo step
- **Completion:** The annotations the service returns
- **Cancellation:** Escape
- **Failure:** Error bar of the studio; the annotation stays
- **Undo:** yes
- **Keyboard:** none
- **Reduced motion:** No motion of its own
- **Performance target:** none
- **Verification:** e2e/dataset-studio.mjs --prompts; src/lib/data/data.test.ts
- **Review:** none

## Say whether a proposal is right

`annotate.review`

- **Workspace:** datasets
- **Preconditions:** A proposal is chosen
- **Trigger:** *Accept* or *Reject*, or A and X; with nothing chosen the first proposal is chosen first
- **Feedback:** Its state
- **Transient state:** None
- **Result:** It is truth, or rejected
- **Validation:** Only a person may
- **Commit:** One operation of the dataset service, one undo step
- **Completion:** The annotations the service returns; the next proposal is chosen
- **Cancellation:** Undo
- **Failure:** Error bar of the studio; the annotation stays
- **Undo:** yes
- **Keyboard:** A, X
- **Reduced motion:** No motion of its own
- **Performance target:** none
- **Verification:** src/lib/data/data.test.ts; e2e/dataset-studio.mjs
- **Review:** none

## Find the right number by its effect

`property.number.pull`

- **Workspace:** workflow
- **Preconditions:** A node is chosen
- **Trigger:** Press on the grip at the left of the number, move sideways. Shift: ten times as far; Alt: a tenth
- **Feedback:** The number; the shape over the picture; after a run, what the node gives with it, a quick look first, named a preview
- **Transient state:** The value in the hand (`TryModel.hold`); the document is untouched
- **Result:** Another constant
- **Validation:** Kept within the range the port declares; the backend checks again
- **Commit:** One edit command, one undo step
- **Completion:** The value of the returned document
- **Cancellation:** Escape: as it was, nothing is changed
- **Failure:** Error bar; the value stays
- **Undo:** yes
- **Keyboard:** Arrow up and down in the field; presses become one change when they rest for 350 ms
- **Reduced motion:** No motion of its own
- **Performance target:** Drawn in the frame after the pointer moved; the preview may come later and never holds the hand up
- **Verification:** src/lib/properties/properties.test.ts; bench/properties.mjs (a page with stand-in answers); e2e/engineering.mjs (the application, in CI)
- **Review:** none

## Set an exact number

`property.number.type`

- **Workspace:** workflow
- **Preconditions:** A node is chosen
- **Trigger:** Type, then Enter or leave the field
- **Feedback:** The shape over the picture follows; nothing is computed before it is applied
- **Transient state:** The text
- **Result:** Another constant
- **Validation:** A text that is no number of the kind or out of range is refused, with what is needed
- **Commit:** One edit command, one undo step
- **Completion:** The value of the returned document
- **Cancellation:** Escape: as it was
- **Failure:** Error bar; the value stays
- **Undo:** yes
- **Keyboard:** It is one
- **Reduced motion:** No motion of its own
- **Performance target:** none
- **Verification:** src/lib/properties/properties.test.ts; e2e/foreground-ratio.mjs
- **Review:** none

## Go back to the default

`property.reset`

- **Workspace:** workflow
- **Preconditions:** The value differs from the default
- **Trigger:** The blue point beside the name, or the source *Default*
- **Feedback:** The point says both values
- **Transient state:** None
- **Result:** No binding; the default holds
- **Validation:** None needed
- **Commit:** One edit command, one undo step
- **Completion:** The value of the returned document
- **Cancellation:** Undo
- **Failure:** Error bar; the value stays
- **Undo:** yes
- **Keyboard:** Tab to the point, Enter
- **Reduced motion:** No motion of its own
- **Performance target:** none
- **Verification:** src/lib/properties/properties.test.ts
- **Review:** none

## Say where a value comes from

`property.source`

- **Workspace:** workflow
- **Preconditions:** A node is chosen
- **Trigger:** The sign at the right of the property
- **Feedback:** The sign of the source
- **Transient state:** An expression that is not applied yet
- **Result:** Another binding
- **Validation:** The backend, as a diagnostic at the property
- **Commit:** One edit command, one undo step
- **Completion:** The value of the returned document
- **Cancellation:** Undo; an expression not applied is cancelled
- **Failure:** Error bar; the value stays
- **Undo:** yes
- **Keyboard:** It is a list: Tab and arrows
- **Reduced motion:** No motion of its own
- **Performance target:** none
- **Verification:** src/lib/panels/panels.test.ts; e2e/foreground-ratio.mjs
- **Review:** none

## Write an expression

`property.expression`

- **Workspace:** workflow
- **Preconditions:** Its source is *Expression*
- **Trigger:** Type; Ctrl+Enter or Apply
- **Feedback:** Colours by spelling, what is wrong underlined, its type, what it reads
- **Transient state:** The text
- **Result:** The expression is bound
- **Validation:** The backend parses and types the draft while it is written
- **Commit:** One edit command, one undo step
- **Completion:** The value of the returned document
- **Cancellation:** Escape closes the list, then brings the stored text back
- **Failure:** Error bar; the value stays
- **Undo:** yes
- **Keyboard:** Arrows choose a completion, Tab inserts it
- **Reduced motion:** No motion of its own
- **Performance target:** none
- **Verification:** src/lib/panels/expressions.test.ts; e2e/foreground-ratio.mjs
- **Review:** none

## Set the same for several nodes

`property.many`

- **Workspace:** workflow
- **Preconditions:** Several nodes are chosen
- **Trigger:** Change a property they have in common, then Apply
- **Feedback:** The common value, or *mixed* with the values; how many nodes a change reaches; which read it from elsewhere and stay
- **Transient state:** What is proposed; nothing is changed before Apply
- **Result:** The value in every node that had another one
- **Validation:** The backend, for all together: either all or none
- **Commit:** One batch, one undo step
- **Completion:** The value of the returned document
- **Cancellation:** Discard, or another selection
- **Failure:** Error bar; the value stays
- **Undo:** yes
- **Keyboard:** As for one node
- **Reduced motion:** No motion of its own
- **Performance target:** none
- **Verification:** src/lib/properties/properties.test.ts
- **Review:** none

## Say which file a node reads

`file.choose`

- **Workspace:** workflow
- **Preconditions:** A property that names a file
- **Trigger:** The folder beside the field
- **Feedback:** The files of the project that fit, the present one first; what has problems is marked
- **Transient state:** The list lies over what follows
- **Result:** The path, and for a resource its version
- **Validation:** The service reads a resource and checks it when it is taken, before it can be put anywhere
- **Commit:** One edit command or batch, one undo step
- **Completion:** The value of the returned document
- **Cancellation:** Escape, a press elsewhere
- **Failure:** The reason under the hand; it goes back where it came from and nothing is changed
- **Undo:** yes
- **Keyboard:** Write to find, arrows, Enter
- **Reduced motion:** No flight, no cross-fade: it is there at once
- **Performance target:** none
- **Verification:** src/lib/properties/files.test.ts; bench/properties.mjs (a page with stand-in answers); e2e/window.mjs (the application, in CI)
- **Review:** none

## Put a file on the property that reads it

`file.carry.property`

- **Workspace:** workflow
- **Preconditions:** A file of the project explorer that a node can read; its value is a constant or the default
- **Trigger:** Drag it onto the property
- **Feedback:** The file follows the hand; properties that take it have an outline, the one under the hand is filled and says what reads it
- **Transient state:** What is in the hand; the document is untouched
- **Result:** The path, and for a resource its version
- **Validation:** The service reads a resource and checks it when it is taken, before it can be put anywhere
- **Commit:** One edit command or batch, one undo step
- **Completion:** The value of the returned document
- **Cancellation:** Escape, or let go elsewhere
- **Failure:** The reason under the hand; it goes back where it came from and nothing is changed
- **Undo:** yes
- **Keyboard:** file.choose
- **Reduced motion:** No flight, no cross-fade: it is there at once
- **Performance target:** none
- **Verification:** src/lib/properties/files.test.ts; bench/properties.mjs (a page with stand-in answers); e2e/window.mjs (the application, in CI)
- **Review:** none

## Use a file in the workflow

`file.carry.graph`

- **Workspace:** workflow
- **Preconditions:** A file that a node can read
- **Trigger:** Drag it onto the graph
- **Feedback:** It turns into the node that reads it, with the same lines and offers as from the library (graph.add-node.drag)
- **Transient state:** What is in the hand
- **Result:** The node, connected where that was offered, reading the file
- **Validation:** The service reads a resource and checks it when it is taken, before it can be put anywhere
- **Commit:** One edit command or batch, one undo step
- **Completion:** The value of the returned document
- **Cancellation:** Escape, or let go outside the graph
- **Failure:** The reason under the hand; it goes back where it came from and nothing is changed
- **Undo:** yes
- **Keyboard:** The plus beside the file, reached with Tab
- **Reduced motion:** No flight, no cross-fade: it is there at once
- **Performance target:** none
- **Verification:** src/lib/properties/files.test.ts; bench/properties.mjs (a page with stand-in answers); e2e/window.mjs (the application, in CI)
- **Review:** none

## See which samples are behind a number

`study.number.samples`

- **Workspace:** datasets
- **Preconditions:** A study with results
- **Trigger:** Click a metric, or a cell of the table of confusions
- **Feedback:** The list of results with what it is limited to written above it
- **Transient state:** Which results are shown
- **Result:** The results the number is made of, as the service finds them
- **Validation:** none needed: nothing is changed
- **Commit:** none
- **Completion:** What is shown
- **Cancellation:** Take the limit off
- **Failure:** Says that nothing is like that
- **Undo:** no
- **Keyboard:** Tab to the number, Enter
- **Reduced motion:** The same
- **Performance target:** none
- **Verification:** src/lib/data/data.test.ts; bench/datasets.mjs (a page with stand-in answers)
- **Review:** none

## Go from one wrong sample to the next

`study.results.step`

- **Workspace:** datasets
- **Preconditions:** A result is open
- **Trigger:** Arrow left or right
- **Feedback:** Picture, what is known and what was found change together
- **Transient state:** Which result is open
- **Result:** The next result of the same list
- **Validation:** none needed: nothing is changed
- **Commit:** none
- **Completion:** What is shown
- **Cancellation:** Not needed
- **Failure:** At the end nothing happens
- **Undo:** no
- **Keyboard:** The arrows
- **Reduced motion:** The same
- **Performance target:** none
- **Verification:** src/lib/data/data.test.ts
- **Review:** none

## See what another threshold would do

`study.threshold.move`

- **Workspace:** datasets
- **Preconditions:** A study of scores
- **Trigger:** Drag the line in the plot
- **Feedback:** The numbers of the nearest threshold that was computed; none is made up between two
- **Transient state:** The threshold looked at
- **Result:** Nothing is kept until a person writes it down with a reason
- **Validation:** The service records a threshold only with a reason and never from a locked partition
- **Commit:** One request to the service when it is recorded
- **Completion:** What is shown
- **Cancellation:** Let go: nothing was changed
- **Failure:** Says that a reason is needed
- **Undo:** no
- **Keyboard:** Arrow keys on the line
- **Reduced motion:** The same
- **Performance target:** none
- **Verification:** src/lib/data/data.test.ts; bench/datasets.mjs (a page with stand-in answers)
- **Review:** none

## Look at a trial in the plot

`optimize.trial.point`

- **Workspace:** datasets
- **Preconditions:** A search with trials that ended
- **Trigger:** Click a point
- **Feedback:** The point has a ring; its row is marked and brought into sight, its settings open below
- **Transient state:** Which trial is looked at
- **Result:** none
- **Validation:** none needed: nothing is changed
- **Commit:** none
- **Completion:** What is shown
- **Cancellation:** Choose another
- **Failure:** none: every point is a trial
- **Undo:** no
- **Keyboard:** The number of the trial in the table
- **Reduced motion:** The same
- **Performance target:** none
- **Verification:** src/lib/data/optimize.test.ts
- **Review:** none

## Look at when a node ran

`timings.look`

- **Workspace:** workflow
- **Preconditions:** A run
- **Trigger:** Click a bar in Timings
- **Feedback:** The axis becomes the time of that node; what it waited for is thin before it
- **Transient state:** The part of the run that is looked at
- **Result:** none
- **Validation:** none needed: nothing is changed
- **Commit:** none
- **Completion:** What is shown
- **Cancellation:** Click it again, or “show the whole run”
- **Failure:** none
- **Undo:** no
- **Keyboard:** Tab to the bar, Enter
- **Reduced motion:** The same
- **Performance target:** none
- **Verification:** src/lib/panels/trace.test.ts
- **Review:** none

## Go from a time to its node

`timings.node`

- **Workspace:** workflow
- **Preconditions:** A run
- **Trigger:** Click a row in Timings, or a step of the longest way
- **Feedback:** The node is selected, inside the run the row belongs to
- **Transient state:** none
- **Result:** The graph shows the node
- **Validation:** none needed: nothing is changed
- **Commit:** none
- **Completion:** What is shown
- **Cancellation:** Not needed
- **Failure:** none
- **Undo:** no
- **Keyboard:** The name on the longest way is a button; a row has none yet
- **Reduced motion:** The same
- **Performance target:** none
- **Verification:** src/lib/panels/trace.test.ts; e2e/components.mjs (the application, in CI)
- **Review:** none

## Compare two files of the same kind

`resource.compare`

- **Workspace:** workflow
- **Preconditions:** A model, tensor or calibration is shown
- **Trigger:** Choose the other file
- **Feedback:** What differs, part by part
- **Transient state:** The comparison
- **Result:** none
- **Validation:** The service compares; the window knows no format
- **Commit:** none
- **Completion:** What is shown
- **Cancellation:** Choose nothing
- **Failure:** The reason of the service, for example kinds that cannot be compared
- **Undo:** no
- **Keyboard:** The list of files
- **Reduced motion:** The same
- **Performance target:** none
- **Verification:** src/lib/state/resource-manager.test.ts
- **Review:** none

## Do the next thing of a calibration

`studio.step`

- **Workspace:** calibration
- **Preconditions:** The calibration studio is open
- **Trigger:** The one button above the steps
- **Feedback:** Each step says what there is now; one that something speaks against is marked
- **Transient state:** Which steps are open
- **Result:** Depends on the step
- **Validation:** The service
- **Commit:** One command of the calibration project
- **Completion:** The state of the returned project
- **Cancellation:** Undo
- **Failure:** The reason of the service on the step
- **Undo:** yes
- **Keyboard:** Tab, Enter
- **Reduced motion:** The same
- **Performance target:** none
- **Verification:** src/lib/studio/studio.test.ts; e2e/calibration.mjs (the application, in CI)
- **Review:** none

## Leave a wrongly found point out

`studio.feature.leave-out`

- **Workspace:** calibration
- **Preconditions:** A point of the target is chosen in the picture
- **Trigger:** Delete, or the button beside it
- **Feedback:** The point is drawn as left out; the calibration is marked out of date
- **Transient state:** none
- **Result:** The point does not count in the next calibration
- **Validation:** The service
- **Commit:** One command, one undo step
- **Completion:** The state of the returned project
- **Cancellation:** Ctrl+Z; Delete again takes it back in
- **Failure:** The reason of the service
- **Undo:** yes
- **Keyboard:** Delete
- **Reduced motion:** The same
- **Performance target:** none
- **Verification:** src/lib/studio/studio.test.ts; e2e/calibration.mjs (the application, in CI)
- **Review:** none

## Begin where nothing is yet

`empty.next`

- **Workspace:** datasets
- **Preconditions:** No picture, class, version or study
- **Trigger:** The button under what is said
- **Feedback:** The place where it is made opens
- **Transient state:** none
- **Result:** Depends on the place
- **Validation:** none needed: nothing is changed
- **Commit:** none
- **Completion:** What is shown
- **Cancellation:** Go elsewhere
- **Failure:** none
- **Undo:** no
- **Keyboard:** Tab, Enter
- **Reduced motion:** The same
- **Performance target:** none
- **Verification:** src/lib/data/data.test.ts
- **Review:** none

## Take one change back, not all

`changes.restore`

- **Workspace:** graph
- **Preconditions:** The document differs from its file
- **Trigger:** The button of the change, in the list of changes
- **Feedback:** The change leaves the list, its mark the graph
- **Transient state:** none
- **Result:** That part is again as in the file
- **Validation:** The session: only a change whose result is still a workflow has the button
- **Commit:** One command, one undo step
- **Completion:** The state of the returned document
- **Cancellation:** Ctrl+Z
- **Failure:** The reason of the session
- **Undo:** yes
- **Keyboard:** Tab, Enter
- **Reduced motion:** The same
- **Performance target:** none
- **Verification:** src/lib/panels/changes.test.ts; crates/ov-session; e2e/window.mjs (the application, in CI)
- **Review:** none

## Rename or move a file without losing who uses it

`project.rename`

- **Workspace:** project
- **Preconditions:** A file of the project is chosen
- **Trigger:** F2, or Rename or move
- **Feedback:** Which files would change as well, or what speaks against it, before anything is done
- **Transient state:** The new name
- **Result:** The file and all that name it
- **Validation:** The service, on the files as they are
- **Commit:** All files or none
- **Completion:** The index is made again
- **Cancellation:** Escape
- **Failure:** The reason beside the field; nothing was changed
- **Undo:** no
- **Keyboard:** F2, Enter, Escape
- **Reduced motion:** The same
- **Performance target:** none
- **Verification:** src/lib/shell/workbench.test.ts; crates/ov-session/tests/project.rs
- **Review:** none

## Try something without losing the saved workflow

`experiment.aside`

- **Workspace:** graph
- **Preconditions:** Unsaved changes and a file
- **Trigger:** Set aside as an experiment
- **Feedback:** The experiment is shown below
- **Transient state:** none
- **Result:** A file with both sides; the saved workflow is shown again
- **Validation:** The service
- **Commit:** The file first, then one step back to the saved state
- **Completion:** The tab of the experiment
- **Cancellation:** Cancel in the file dialog; Ctrl+Z brings the changes back
- **Failure:** The document keeps its changes
- **Undo:** yes
- **Keyboard:** Ctrl+K
- **Reduced motion:** The same
- **Performance target:** none
- **Verification:** src/lib/panels/experiment.test.ts; crates/ov-session/tests/experiment.rs
- **Review:** none

## Take over what proved good

`experiment.take-over`

- **Workspace:** graph
- **Preconditions:** An experiment is open
- **Trigger:** Take over
- **Feedback:** How many changes; those in conflict cannot be chosen and say why
- **Transient state:** Which are chosen
- **Result:** The changes in the open workflow, not saved
- **Validation:** The service, on the revision that is open
- **Commit:** One patch, one undo step
- **Completion:** The state of the returned document
- **Cancellation:** Ctrl+Z
- **Failure:** The reason of the service; nothing was changed
- **Undo:** yes
- **Keyboard:** Tab, Space, Enter
- **Reduced motion:** The same
- **Performance target:** none
- **Verification:** src/lib/panels/experiment.test.ts; crates/ov-session/tests/experiment.rs
- **Review:** none

## Stop before a node

`debug.mark`

- **Workspace:** graph
- **Preconditions:** A node
- **Trigger:** The dot at its corner, or F9
- **Feedback:** A filled dot
- **Transient state:** none
- **Result:** A debug run waits there
- **Validation:** none needed
- **Commit:** At once, also while a run waits
- **Completion:** The dot
- **Cancellation:** The same again
- **Failure:** none
- **Undo:** no
- **Keyboard:** F9
- **Reduced motion:** The same
- **Performance target:** none
- **Verification:** src/lib/panels/debug.test.ts
- **Review:** none

## Look at a sample of a study or a dataset in the workflow

`sample.carry`

- **Workspace:** datasets, workflow
- **Preconditions:** A dataset is open; for the values of a study, a study with a workflow
- **Trigger:** Drag the row, card or file onto Run, Debug, the viewer, an input of the workflow, the way back to the workflow or the tab of another one
- **Feedback:** The place is marked and says what it would do; held over Workflow or a tab for 450 ms, that opens under the hand
- **Transient state:** A reference in the hand (graph/carry.svelte.ts)
- **Result:** The workflow of the study, or the one shown, runs or is debugged with the sample
- **Validation:** The service says what differs from the study (`sample_inputs`); a file that is gone or changed is refused
- **Commit:** What is run with belongs to the editor; the workflow does not change
- **Completion:** The run; a notice of what is not as in the study
- **Cancellation:** Escape, loss of the window, a place that takes nothing
- **Failure:** Error bar; nothing was set
- **Undo:** no
- **Keyboard:** Run in the workflow, Debug, Run: buttons beside the sample
- **Reduced motion:** It is there at once, and back at once
- **Performance target:** Drawn in the frame after the pointer moved
- **Verification:** src/lib/shell/drops.test.ts (components); e2e/journeys.mjs (the application, in CI)
- **Review:** none

## Feed a property from what another node gave

`result.carry.property`

- **Workspace:** workflow
- **Preconditions:** Two nodes of the graph shown
- **Trigger:** Drag the line of an output onto a property; Ctrl for a copy of the value
- **Feedback:** Properties that take it are outlined; the one under the hand says whether it reads the node or keeps a copy
- **Transient state:** Node and port in the hand; what fits is asked of the backend
- **Result:** A connection, or a constant
- **Validation:** `connection_candidates`; a copy only of the same type and when all of the value is there
- **Commit:** One edit command, one undo step
- **Completion:** The property shows its new source
- **Cancellation:** Escape or let go elsewhere
- **Failure:** Error bar
- **Undo:** yes
- **Keyboard:** The list of sources of the property; a wire on the graph
- **Reduced motion:** It is there at once, and back at once
- **Performance target:** Drawn in the frame after the pointer moved
- **Verification:** src/lib/shell/drops.test.ts (components)
- **Review:** none

## Compare a picture a node made, or watch a value

`result.carry.look`

- **Workspace:** workflow
- **Preconditions:** A run; for watching, none
- **Trigger:** Drag the line of an output onto the viewer (its right half: beside the other) or onto the debugger
- **Feedback:** The place says what it would do
- **Transient state:** Node and port in the hand
- **Result:** The picture is shown or stands beside the other; the value is computed at every pause
- **Validation:** none
- **Commit:** None of the document
- **Completion:** At once
- **Cancellation:** Escape or let go elsewhere
- **Failure:** A value that cannot be computed is refused with the reason
- **Undo:** no
- **Keyboard:** The eye of the output, the list of pictures, the line of the debugger
- **Reduced motion:** It is there at once, and back at once
- **Performance target:** Drawn in the frame after the pointer moved
- **Verification:** src/lib/shell/drops.test.ts (components); e2e/journeys.mjs (the application, in CI)
- **Review:** none

## Know what a node, a property or an error is

`learn.explain`

- **Workspace:** everywhere
- **Preconditions:** None
- **Trigger:** F1, the question mark of a node, *Explain* at a problem, Learn in the panel
- **Feedback:** The page opens in the panel, or beside a studio
- **Transient state:** none
- **Result:** A page read from the program itself
- **Validation:** none
- **Commit:** None
- **Completion:** At once; nothing is run or loaded from elsewhere
- **Cancellation:** Back, or another subject of the panel
- **Failure:** It is said that nothing explains it
- **Undo:** no
- **Keyboard:** F1
- **Reduced motion:** No motion of its own
- **Performance target:** none
- **Verification:** src/lib/learn/learn.test.ts (components); e2e/journeys.mjs (the application, in CI)
- **Review:** none

## Keep what was changed, with a reason

`versions.commit`

- **Workspace:** project
- **Preconditions:** The folder is in a Git repository
- **Trigger:** Stage files, write a line, Commit
- **Feedback:** What each file means now beside the last commit, in words; problems of a workflow are named
- **Transient state:** The words, until they are committed
- **Result:** A commit of what is staged
- **Validation:** Git itself, with its hooks; nothing is committed while conflicts are open
- **Commit:** One commit; never pushed
- **Completion:** The history has it
- **Cancellation:** Until Commit nothing happens; files can be left out again
- **Failure:** What Git said stays in the panel
- **Undo:** no
- **Keyboard:** All of it by tab and Enter
- **Reduced motion:** No motion of its own
- **Performance target:** none
- **Verification:** src/lib/versions/versions.test.ts (components), crates/ov-workbench/tests/versions.rs (real repositories); e2e/journeys.mjs (the application, in CI)
- **Review:** none

## See and stop what runs, wherever one is

`tasks.centre`

- **Workspace:** everywhere
- **Preconditions:** None
- **Trigger:** The status line, or Work in the background
- **Feedback:** Count and step of each; waiting, running, ended and failed apart
- **Transient state:** none
- **Result:** Asked to stop, begun again, or its result opened
- **Validation:** Stopping is asked of the work; it counts as stopped when it has ended
- **Commit:** None of the document
- **Completion:** A task that ends does not take one away from where one is
- **Cancellation:** Close the list
- **Failure:** The reason stays with the task
- **Undo:** no
- **Keyboard:** Tab, Enter, Escape
- **Reduced motion:** No motion of its own
- **Performance target:** none
- **Verification:** src/lib/panels/evidence.test.ts (components), the tests of ov-tasks
- **Review:** none

## Go on from an output without looking for a node first

`wire.into-nothing`

- **Workspace:** graph
- **Preconditions:** The graph can be edited
- **Trigger:** A connection let go of in empty space
- **Feedback:** A list at the end of the connection: what can go on from there, what is used most first
- **Transient state:** The connection stays drawn while the list is open
- **Result:** The node where the connection ended, connected
- **Validation:** The backend names what fits; the compiler judges the result
- **Commit:** One change
- **Completion:** The node is chosen
- **Cancellation:** Escape or a press elsewhere: nothing happened
- **Failure:** Nothing fits: the list says so
- **Undo:** yes
- **Keyboard:** Typing filters, arrows and Enter choose
- **Reduced motion:** No motion of its own
- **Performance target:** none
- **Verification:** crates/ov-session/tests/insertion.rs, src/lib/graph/wire.test.ts, bench/wiring.mjs (a page), e2e/wiring.mjs (the application, in CI)
- **Review:** none

## Connect two things that do not fit

`wire.conversion`

- **Workspace:** graph
- **Preconditions:** A port of another type
- **Trigger:** A connection let go of at a port it does not fit
- **Feedback:** It says that it does not fit and names the nodes that would go between
- **Transient state:** The connection stays drawn while the list is open
- **Result:** The node between the two, connected on both sides
- **Validation:** The backend names only what fits both ends and goes round in no circle
- **Commit:** One change
- **Completion:** The node is chosen
- **Cancellation:** Escape: nothing happened
- **Failure:** No single node does it: that is said, and nothing is added
- **Undo:** yes
- **Keyboard:** Typing filters, arrows and Enter choose
- **Reduced motion:** No motion of its own
- **Performance target:** none
- **Verification:** crates/ov-session/tests/insertion.rs, bench/wiring.mjs (a page), e2e/wiring.mjs (the application, in CI)
- **Review:** none

## See what a node depends on and what depends on it

`graph.follow`

- **Workspace:** graph
- **Preconditions:** One node is chosen
- **Trigger:** Shift F, or the button beside the chosen node
- **Feedback:** The others step back; how many it reads and is read by is said
- **Transient state:** Lasts until it is put off or nothing is chosen
- **Result:** None: a way of looking
- **Validation:** none
- **Commit:** None
- **Completion:** Everything is as before
- **Cancellation:** Shift F again
- **Failure:** none
- **Undo:** no
- **Keyboard:** Shift F
- **Reduced motion:** The others step back at once
- **Performance target:** none
- **Verification:** crates/ov-session/tests/insertion.rs, bench/wiring.mjs (a page), e2e/wiring.mjs (the application, in CI)
- **Review:** none

## Put a graph in order

`graph.tidy`

- **Workspace:** graph
- **Preconditions:** More than one node
- **Trigger:** Put the graph in order, in the list of everything
- **Feedback:** All nodes go to their places in one movement
- **Transient state:** none
- **Result:** Another layout; the workflow is the same
- **Validation:** The backend places by what is read; sizes are those of the window
- **Commit:** One change of the layout
- **Completion:** The nodes rest
- **Cancellation:** One undo
- **Failure:** It stays as it was, with the reason
- **Undo:** yes
- **Keyboard:** The list of everything
- **Reduced motion:** The nodes are at their places at once
- **Performance target:** none
- **Verification:** crates/ov-session/tests/insertion.rs, bench/wiring.mjs (a page), e2e/wiring.mjs (the application, in CI)
- **Review:** none

## Go back to where one was

`window.back`

- **Workspace:** everywhere
- **Preconditions:** One was somewhere else before
- **Trigger:** Alt Left and Alt Right, or the buttons at the side of a mouse
- **Feedback:** The place, with what was chosen and how far one looked
- **Transient state:** none
- **Result:** The document, subgraph, node or studio one was at
- **Validation:** What has been closed is passed over
- **Commit:** None
- **Completion:** It is shown
- **Cancellation:** The other direction
- **Failure:** Nothing to go back to: nothing happens
- **Undo:** no
- **Keyboard:** Alt Left, Alt Right
- **Reduced motion:** At once
- **Performance target:** none
- **Verification:** src/lib/shell/way.test.ts, e2e/wiring.mjs (the application, in CI)
- **Review:** none

## Have the sheets as they suit the work

`window.arrangement`

- **Workspace:** everywhere
- **Preconditions:** None
- **Trigger:** Arrangements of the window, or one by its name in the list of everything
- **Feedback:** The sheets go to their places; the list stays to try another
- **Transient state:** none
- **Result:** Which sheets are there and how large; never what is open
- **Validation:** What was kept is checked part by part when it is read
- **Commit:** None
- **Completion:** They rest
- **Cancellation:** The window as it was before
- **Failure:** A name that is taken or too long is refused with the reason
- **Undo:** no
- **Keyboard:** The list of everything; arrows and Enter
- **Reduced motion:** The sheets are at their places at once
- **Performance target:** none
- **Verification:** src/lib/shell/shell.test.ts, bench/properties.mjs (a page)
- **Review:** none

## See what a change does

`preview.before-after`

- **Workspace:** picture
- **Preconditions:** A run, and values that are tried or were just changed
- **Trigger:** Before, Now, or both beside each other
- **Feedback:** The picture of the run or of the preview at the same place; the outputs with it
- **Transient state:** Until the next value, a run, or it is discarded
- **Result:** None: a way of looking
- **Validation:** An answer for an earlier value is never shown; a preview is named one
- **Commit:** None
- **Completion:** Either is shown
- **Cancellation:** Discard, or the next run
- **Failure:** No run before: there is no switch
- **Undo:** no
- **Keyboard:** The buttons by tab and Enter
- **Reduced motion:** At once
- **Performance target:** none
- **Verification:** src/lib/panels/trying.test.ts, src/lib/graph/change.app.test.ts, crates/ov-cli/tests/calibrated_images.rs, bench/properties.mjs (a page)
- **Review:** none

## See the graph as it was before the change

`graph.results-before`

- **Workspace:** graph
- **Preconditions:** A run after a change, or a value that is tried
- **Trigger:** Hold B (changeable), or Before in the list of what changed
- **Feedback:** Values, pictures and settings of before; the line says Before
- **Transient state:** While the key is held
- **Result:** None: a way of looking
- **Validation:** Nothing runs for it
- **Commit:** None
- **Completion:** The results of now are back when the key is released
- **Cancellation:** Release the key; the window losing the focus releases it too
- **Failure:** No result before: the key does nothing
- **Undo:** no
- **Keyboard:** B held; not in a text field
- **Reduced motion:** At once
- **Performance target:** none
- **Verification:** src/lib/graph/change.app.test.ts, e2e/engineering.mjs
- **Review:** none

## Read what a change did to the outputs

`graph.what-changed`

- **Workspace:** graph
- **Preconditions:** A run after a change, or a value that is tried
- **Trigger:** Press the line below the graph
- **Feedback:** What was changed; each output before and after; the equal ones counted and folded
- **Transient state:** The list is open
- **Result:** None: a way of looking
- **Validation:** An answer for another run or revision is dropped
- **Commit:** None
- **Completion:** An output shows its node; Clear marks takes the marks off the graph
- **Cancellation:** Escape, or a press elsewhere
- **Failure:** What cannot be compared says so; no output changed is said outright
- **Undo:** no
- **Keyboard:** Tab to the line, Enter; Tab through the outputs
- **Reduced motion:** At once
- **Performance target:** none
- **Verification:** src/lib/graph/change.app.test.ts, e2e/engineering.mjs
- **Review:** none

## Use a measured or annotated shape as the value of a property

`form.to-property`

- **Workspace:** workflow
- **Preconditions:** A measurement on a picture, or an annotation with a place; a property of a type that draws exactly this shape
- **Trigger:** Drag its line to the property; from the studio over *Workflow*, which opens under the hand
- **Feedback:** The property says what it becomes and in which frame
- **Transient state:** The shape in the hand, and what it can be used as (graph/forms.svelte.ts)
- **Result:** The constant of the property
- **Validation:** The backend says which types are exactly the shape (Session::shape_values); others take nothing, nothing is approximated
- **Commit:** One edit command
- **Completion:** The property shows the value
- **Cancellation:** Escape, or let go elsewhere: nothing changes
- **Failure:** Error bar; it goes back
- **Undo:** yes
- **Keyboard:** *Use…* at the measurement or *Use in the workflow…* at the annotation sets it aside; the property then has a button
- **Reduced motion:** It is there at once
- **Performance target:** none
- **Verification:** src/lib/shell/drops.test.ts, crates/ov-session/tests/spatial.rs
- **Review:** none

## Propose a shape from another picture as an annotation

`form.to-sample`

- **Workspace:** datasets
- **Preconditions:** The draft of a dataset, a sample, a class that has a place; a shape from a picture of the same size
- **Trigger:** Drag the measurement over *Datasets*, which opens under the hand, to the sample
- **Feedback:** What it is proposed as, and where it is from
- **Transient state:** The shape in the hand
- **Result:** An annotation that is a proposal until a person confirms it
- **Validation:** Another size, a locked sample or a class of other types takes nothing
- **Commit:** One edit of the dataset
- **Completion:** The proposal is chosen
- **Cancellation:** Escape, or let go elsewhere: nothing changes
- **Failure:** The message of the studio
- **Undo:** yes
- **Keyboard:** *Use…* at the measurement, then *Propose* beside the annotations
- **Reduced motion:** It is there at once
- **Performance target:** none
- **Verification:** src/lib/shell/drops.test.ts
- **Review:** none

## Have other keys for a command

`window.keys`

- **Workspace:** window
- **Preconditions:** None
- **Trigger:** *Keys…* in the list of everything; a command; press the keys
- **Feedback:** The keys as they are pressed, whose they are, or why they cannot be had
- **Transient state:** What was pressed, until it is taken
- **Result:** The command has these keys and no other has them; kept for this person
- **Validation:** Keys with a meaning everywhere, and letters alone (unless the command lasts while its key is held), are refused with the reason
- **Commit:** None: no document changes
- **Completion:** Menus, hints and the list show the new keys
- **Cancellation:** Escape: as it was
- **Failure:** A store that cannot be read is as if nothing had been changed
- **Undo:** no
- **Keyboard:** All of it
- **Reduced motion:** The sheet is there at once
- **Performance target:** none
- **Verification:** src/lib/shell/keys.test.ts, bench/properties.mjs (a page)
- **Review:** none

## Have more room around things

`window.density`

- **Workspace:** window
- **Preconditions:** None
- **Trigger:** *More room around things* in the list of everything
- **Feedback:** The panels at once
- **Transient state:** None
- **Result:** Spaces and heights of the panels; nodes and long lists stay as they are
- **Validation:** None needed
- **Commit:** None: no document changes
- **Completion:** The window is like this again when it is opened
- **Cancellation:** The same command
- **Failure:** None
- **Undo:** no
- **Keyboard:** In the list of everything
- **Reduced motion:** At once
- **Performance target:** none
- **Verification:** src/lib/shell/shell.test.ts, bench/properties.mjs (a page)
- **Review:** none

## Use a shape on a picture nothing relates to its own

`form.ask`

- **Workspace:** window
- **Preconditions:** A shape in the hand; its picture and the other one are not registered
- **Trigger:** Put it down
- **Feedback:** A sheet says what is not known and what may be assumed
- **Transient state:** The question
- **Result:** The shape at the place the assumption gives; the assumption is kept with a proposal
- **Validation:** The backend relates the pictures, again with the assumption
- **Commit:** One change, or one proposal
- **Completion:** The shape is there
- **Cancellation:** Escape, a click beside it, or Leave it: nothing changes
- **Failure:** It says why, with nothing to choose
- **Undo:** yes
- **Keyboard:** Tab, Enter, Escape
- **Reduced motion:** At once
- **Performance target:** none
- **Verification:** src/lib/shell/drops.test.ts, crates/ov-session/tests/spatial.rs, crates/ov-eval/src/tests.rs; e2e/picture.mjs (the application, in CI)
- **Review:** none

## Go back to where one was led from

`dataset.way-back`

- **Workspace:** datasets
- **Preconditions:** Something shown led to another part
- **Trigger:** The button beside the parts, or Alt Left
- **Feedback:** It names the part and the study, selection or sample
- **Transient state:** None
- **Result:** The part as it was: filter, result, side of the study
- **Validation:** None needed
- **Commit:** None: the dataset does not change
- **Completion:** The part is shown
- **Cancellation:** None
- **Failure:** A place in a dataset that cannot be opened any more says so
- **Undo:** no
- **Keyboard:** Alt Left, Alt Right
- **Reduced motion:** At once
- **Performance target:** none
- **Verification:** src/lib/data/data.test.ts, src/lib/train/train.test.ts; e2e/training.mjs (the application, in CI)
- **Review:** none

## Find what to do next with a dataset

`dataset.journey`

- **Workspace:** datasets
- **Preconditions:** A dataset is open
- **Trigger:** The button that says what waits next
- **Feedback:** Ten steps, each done, open, optional or waiting for another, with how many samples are meant
- **Transient state:** The list
- **Result:** The part of the step, with the filter that finds the samples
- **Validation:** The service counts
- **Commit:** None: nothing is changed by looking
- **Completion:** The part is shown
- **Cancellation:** Escape, a click beside it
- **Failure:** The button is not shown; nothing depends on it
- **Undo:** no
- **Keyboard:** Tab, Enter, Escape
- **Reduced motion:** At once
- **Performance target:** none
- **Verification:** src/lib/train/train.test.ts, crates/ov-train/tests/service.rs, bench/datasets.mjs (a page)
- **Review:** none

## Close or replace a workflow with changes in no file

`file.leave-unsaved`

- **Workspace:** window
- **Preconditions:** The workflow has changes that are not saved
- **Trigger:** Close it, or open another in its place
- **Feedback:** A sheet: save, do not save, keep working
- **Transient state:** The question
- **Result:** Saved and closed, or closed
- **Validation:** It is only closed when the file was written
- **Commit:** The file, when saved
- **Completion:** The workflow is closed
- **Cancellation:** Escape, a click beside it, or Keep working
- **Failure:** What could not be written stays open, with the reason
- **Undo:** no
- **Keyboard:** Tab, Enter, Escape
- **Reduced motion:** At once
- **Performance target:** none
- **Verification:** src/lib/shell/workbench.test.ts, src/lib/state/app.test.ts
- **Review:** none

## Make a workflow or a dataset in the folder

`project.create`

- **Workspace:** window
- **Preconditions:** A folder is open
- **Trigger:** The plus beside the name of the folder, a name, Workflow or Dataset
- **Feedback:** A name that cannot be, or is taken, is refused with the reason
- **Transient state:** The name
- **Result:** The file, opened where it is worked on
- **Validation:** The folder is looked at again first
- **Commit:** A new file
- **Completion:** It is open and shown among the files
- **Cancellation:** Escape, a click beside it
- **Failure:** It says why
- **Undo:** no
- **Keyboard:** Tab, Enter, Escape
- **Reduced motion:** At once
- **Performance target:** none
- **Verification:** src/lib/shell/workbench.test.ts
- **Review:** none

## Make a new, empty dataset in a folder of one's choice

`dataset.create`

- **Workspace:** datasets
- **Preconditions:** No dataset is open; a name is written
- **Trigger:** A name in the form of the datasets place, then *Choose empty folder…* and a folder in the dialog of the system
- **Feedback:** The dialog of the system; nothing in the window until it answers
- **Transient state:** none
- **Result:** The dataset opens on *Set up*
- **Validation:** The button waits for a name; the service refuses a folder that does not suit, and the refusal is shown above the dataset
- **Commit:** Service: `data_ask` `create`, then the dataset is opened
- **Completion:** Its name stands in the header
- **Cancellation:** The dialog is cancelled: nothing is made
- **Failure:** The error bar of the dataset, with its kind
- **Undo:** no
- **Keyboard:** Alt 2, Tab to the field, Enter
- **Reduced motion:** The global reduced-motion rule of app.css: nothing moves, the same feedback
- **Performance target:** None stated
- **Verification:** src/lib/data/data.test.ts; e2e/dataset-studio.mjs
- **Review:** none

## Bring pictures and annotations into the draft, having seen what would come

`dataset.import`

- **Workspace:** datasets
- **Preconditions:** The draft is shown, not a frozen version; nothing else long runs on the dataset
- **Trigger:** *Folder of images…* or *Annotation file…*; the preview comes by itself; then *Import*
- **Feedback:** *Reading the files* and *Importing* with n of m and *Cancel* in the header; a report with counts, the mapping of classes and messages
- **Transient state:** The preview; changed settings say *Preview again*
- **Result:** The samples are in the draft and the report says what was imported
- **Validation:** *Import* waits for a current preview; a frozen version takes nothing; a second long operation is refused with a notice
- **Commit:** Service: `data_ask` `preview_import`, then `import` as long work
- **Completion:** The report is marked done and the list is read again
- **Cancellation:** *Cancel* in the header: *Stopping…* at once
- **Failure:** The error bar; problems of single files in the report
- **Undo:** Not determined from the window: the undo of the dataset does what the service recorded
- **Keyboard:** Tab to the buttons; the dialogs are the system's
- **Reduced motion:** The global reduced-motion rule of app.css: nothing moves, the same feedback
- **Performance target:** None stated
- **Verification:** src/lib/data/data.test.ts; e2e/dataset-studio.mjs; e2e/datasets.mjs
- **Review:** none

## Divide the samples into partitions by shares: at random, stratified or by time

`dataset.partitions.split`

- **Workspace:** datasets
- **Preconditions:** The draft is shown; partitions that are not locked exist
- **Trigger:** *A fifth*, *A quarter* or *A third*, then *Divide*, in Set up; method and all shares in *More about dividing*
- **Feedback:** Per class how many are kept, as soon as a share is chosen; in the full form a table with requested shares and strata
- **Transient state:** The preview; it follows the settings
- **Result:** Samples are in partitions; groups stay together
- **Validation:** *Apply split* waits for a current preview; locked partitions are left out; the service refuses impossible shares
- **Commit:** Service: `data_ask` `preview_split`, then `split` as long work
- **Completion:** The report is marked done
- **Cancellation:** *Cancel* in the header while it divides
- **Failure:** The error bar
- **Undo:** Not determined for the split; defining, removing and locking partitions are edits with an undo step
- **Keyboard:** Tab and Enter
- **Reduced motion:** The global reduced-motion rule of app.css: nothing moves, the same feedback
- **Performance target:** None stated
- **Verification:** src/lib/data/tabs.test.ts, src/lib/data/data.test.ts
- **Review:** none

## Say what a picture is

`dataset.label.key`

- **Workspace:** datasets
- **Preconditions:** The draft is shown, a class for the whole part exists, the partition of the picture is not locked
- **Trigger:** 1 to 9, or a press on the class; 0 takes the label off; with several selected, for all of them
- **Feedback:** The next picture without a label is in front at once
- **Transient state:** None
- **Result:** The picture has the label; where one is allowed, only that one
- **Validation:** The service refuses a locked partition
- **Commit:** One edit of the dataset, one undo step
- **Completion:** The rows are read again and the counts follow
- **Cancellation:** 0, the same key again, or undo
- **Failure:** The error bar; the picture that was labelled is in front again
- **Undo:** yes
- **Keyboard:** 1 to 9, 0, arrows, R, E
- **Reduced motion:** The global reduced-motion rule of app.css: nothing moves, the same feedback
- **Performance target:** None stated; not measured
- **Verification:** src/lib/data/tabs.test.ts; e2e/dataset-studio.mjs
- **Review:** none

## Let something suggest labels

`dataset.suggest`

- **Workspace:** datasets
- **Preconditions:** The draft is shown and there are pictures
- **Trigger:** *Suggest labels*, then a source
- **Feedback:** Each source says what it would suggest and for how many, or why it cannot; then how many suggestions on how many pictures
- **Transient state:** What was found, until it is stored or discarded
- **Result:** Suggestions on the pictures, dashed; none is a label
- **Validation:** What is missing is asked in its place; locked partitions are left out
- **Commit:** Service: `propose` or `propose_alike` with `apply`, one undo step
- **Completion:** The pictures show what is suggested
- **Cancellation:** Escape, *Discard*, or *Cancel* in the header while it runs
- **Failure:** The source says why it cannot; the error bar
- **Undo:** yes
- **Keyboard:** Tab and Enter; Enter stores what was found, Escape discards it
- **Reduced motion:** The global reduced-motion rule of app.css: nothing moves, the same feedback
- **Performance target:** None stated
- **Verification:** src/lib/data/tabs.test.ts; e2e/dataset-studio.mjs
- **Review:** none

## Take or strike a suggested label, and accept the rest

`dataset.suggestion.decide`

- **Workspace:** datasets
- **Preconditions:** The draft is shown and a label is suggested
- **Trigger:** A or X, or the two buttons on the picture; Enter or *Accept n* for the rest
- **Feedback:** The dashed frame goes; the count of the rest follows
- **Transient state:** None
- **Result:** Taken, it is a label; struck, it is none; the rest are labels
- **Validation:** Only a person may accept
- **Commit:** One edit each; the rest is one edit for all classes, one undo step
- **Completion:** The rows are read again
- **Cancellation:** Undo
- **Failure:** The error bar
- **Undo:** yes
- **Keyboard:** A, X, Enter
- **Reduced motion:** The global reduced-motion rule of app.css: nothing moves, the same feedback
- **Performance target:** None stated
- **Verification:** src/lib/data/tabs.test.ts
- **Review:** none

## See what is wrong with the dataset

`dataset.check`

- **Workspace:** datasets
- **Preconditions:** There are pictures
- **Trigger:** *Check*, or *Look again*
- **Feedback:** *Looking through the dataset* with *Cancel* in the header; findings appear as they are made
- **Transient state:** The findings; after a change they say that they are out of date
- **Result:** What there is to look at with its pictures and a way to put it right; what was not found; what could not be looked at and why
- **Validation:** None
- **Commit:** None: looking changes nothing; a fix that changes something is one edit
- **Completion:** How many things there are to look at, also on the tab
- **Cancellation:** *Cancel* in the header; nothing begins again by itself
- **Failure:** The check that failed says why, the others go on
- **Undo:** no
- **Keyboard:** Tab and Enter
- **Reduced motion:** The global reduced-motion rule of app.css: nothing moves, the same feedback
- **Performance target:** None stated
- **Verification:** src/lib/data/tabs.test.ts; e2e/dataset-studio.mjs
- **Review:** none

## Set something that is needed less often

`dataset.option`

- **Workspace:** datasets
- **Preconditions:** A dataset is open
- **Trigger:** A press on the group, then on the line of the option; or its name in the command palette
- **Feedback:** The line says what is set and has a mark when it is not as it started; the group counts the marks
- **Transient state:** The open line; one at a time
- **Result:** What the option says under its form: kept for the next time, a change of the dataset, or only what is shown
- **Validation:** As its form says
- **Commit:** As its form says
- **Completion:** The line says what is set now
- **Cancellation:** Escape closes it and leaves the focus on its line; the mark or *As it started* takes it back
- **Failure:** The error bar
- **Undo:** Where it changes the dataset
- **Keyboard:** Enter or Space, Escape
- **Reduced motion:** The global reduced-motion rule of app.css: nothing moves, the same feedback
- **Performance target:** None stated
- **Verification:** src/lib/data/tabs.test.ts, which opens every option
- **Review:** none

## Add, rename or remove a class of the annotations

`dataset.classes`

- **Workspace:** datasets
- **Preconditions:** The draft is shown
- **Trigger:** A name and a role, *Add class*; a press on a class for its full form; its cross to take it away
- **Feedback:** The new row is chosen; removing a class in use asks what becomes of its annotations
- **Transient state:** The question of what becomes of the annotations
- **Result:** The schema is changed; a renamed class keeps its identifier
- **Validation:** The identifier is not empty and not taken; a revision that is not the last is refused by the service
- **Commit:** One edit of the dataset: `set_schema` through `data_ask` `edit`
- **Completion:** The rows are read again
- **Cancellation:** Empty the field; *Cancel* in the question
- **Failure:** The error bar; what is shown stays
- **Undo:** yes
- **Keyboard:** Enter in the form; Ctrl Z and Ctrl Y in the dataset
- **Reduced motion:** The global reduced-motion rule of app.css: nothing moves, the same feedback
- **Performance target:** None stated
- **Verification:** src/lib/data/data.test.ts, src/lib/data/tabs.test.ts; e2e/dataset-studio.mjs
- **Review:** none

## See only the samples that match words or conditions

`dataset.filter`

- **Workspace:** datasets
- **Preconditions:** A dataset is open
- **Trigger:** Words in *Find samples*, or *Filter*, a kind, a value and *Add*
- **Feedback:** A chip per condition with its cross; the count and the rows follow
- **Transient state:** The open filter popup
- **Result:** The list shows what matches; the selection is emptied
- **Validation:** *Add* waits for a value; the service filters, never the window
- **Commit:** None to the dataset: a query through `data_ask`
- **Completion:** The rows are shown; the filter is kept when the dataset is opened again
- **Cancellation:** The cross of a chip
- **Failure:** The error bar
- **Undo:** no
- **Keyboard:** Enter in the fields; the words are looked for 200 ms after the last key, or at once with Enter
- **Reduced motion:** The global reduced-motion rule of app.css: nothing moves, the same feedback
- **Performance target:** None stated; e2e/interaction.mjs measures a dataset of 2000 samples
- **Verification:** src/lib/data/data.test.ts; e2e/dataset-studio.mjs; e2e/datasets.mjs
- **Review:** none

## Write the samples in another format, or as data for a training, to a new folder

`dataset.export`

- **Workspace:** datasets
- **Preconditions:** There are samples; data for a training needs a frozen version
- **Trigger:** Format and purpose, *Export to new folder…*, a folder
- **Feedback:** *Writing* or *Preparing* with *Cancel* in the header; a report
- **Transient state:** none
- **Result:** Files in the folder
- **Validation:** The button waits while something else works or nothing is there; data for a training says it needs a version
- **Commit:** Service: `data_ask` `export` or `prepare_training`
- **Completion:** The report
- **Cancellation:** *Cancel* in the header, or the dialog
- **Failure:** The error bar
- **Undo:** no
- **Keyboard:** Tab and Enter
- **Reduced motion:** The global reduced-motion rule of app.css: nothing moves, the same feedback
- **Performance target:** None stated
- **Verification:** src/lib/data/data.test.ts (training data only of a frozen version); no scenario exports a dataset yet
- **Review:** none

## Keep the draft as a version that never changes

`dataset.freeze`

- **Workspace:** datasets
- **Preconditions:** The draft is shown, changed since the last version, nothing else works
- **Trigger:** *Freeze…*, a description, *Freeze*
- **Feedback:** A small form in the header; *Freezing a version*
- **Transient state:** The open form
- **Result:** A notice names the version and its samples and leads on to *Train a model* and *Evaluate*
- **Validation:** The button waits for a description; errors of the quality check refuse it unless *Freeze despite errors* is ticked
- **Commit:** Service: `data_ask` `freeze`
- **Completion:** The version is in the list of versions
- **Cancellation:** *Cancel* in the form, or in the header
- **Failure:** The error bar
- **Undo:** no
- **Keyboard:** Enter in the form
- **Reduced motion:** The global reduced-motion rule of app.css: nothing moves, the same feedback
- **Performance target:** None stated
- **Verification:** e2e/dataset-studio.mjs; e2e/training.mjs; e2e/optimization.mjs; src/lib/data/data.test.ts
- **Review:** none

## Evaluate a workflow or a file of predictions on a frozen version

`study.start`

- **Workspace:** datasets
- **Preconditions:** A frozen version; a workflow with its inputs given and an output named, or a file
- **Trigger:** *New study…*, the form, *Evaluate*
- **Feedback:** A line with samples, runs and criteria; *Evaluating n of m* with *Cancel*
- **Transient state:** The form
- **Result:** The study opens on its summary
- **Validation:** The button names the one thing that is missing (a name, a version, an input)
- **Commit:** Service: `data_ask` `create_study`, then `run_study`
- **Completion:** The study is open; a stopped one keeps its results and can go on
- **Cancellation:** *Cancel* in the header
- **Failure:** The error bar, kept after the study is read again
- **Undo:** no
- **Keyboard:** Enter in the form
- **Reduced motion:** The global reduced-motion rule of app.css: nothing moves, the same feedback
- **Performance target:** None stated
- **Verification:** src/lib/data/data.test.ts; e2e/dataset-studio.mjs
- **Review:** none

## Write down a training on a frozen version and start it

`train.start`

- **Workspace:** datasets
- **Preconditions:** A frozen version with a training partition; a backend that can train
- **Trigger:** *New training…*, version, task and architecture, *Validate* if wanted, *Train*; or *Save without training* and *Train* later
- **Feedback:** The experiment opens: its state, epochs with a bar in the list, curves and its log
- **Transient state:** The definition in the form, not saved
- **Result:** A training that runs, then ends or fails
- **Validation:** The buttons wait while something works or without a name; *Training is not available* says why; pictures that would leave the computer are asked for first
- **Commit:** Service: `train_ask` `create`, then `start`
- **Completion:** Completed, with its checkpoints
- **Cancellation:** *Stop* in the experiment or in the tasks
- **Failure:** The error bar; the failure in the experiment
- **Undo:** no
- **Keyboard:** Enter in the form
- **Reduced motion:** The global reduced-motion rule of app.css: nothing moves, the same feedback
- **Performance target:** None stated
- **Verification:** src/lib/train/train.test.ts; e2e/training.mjs
- **Review:** none

## Compare trainings side by side

`train.compare`

- **Workspace:** datasets
- **Preconditions:** At least one training is marked
- **Trigger:** Tick trainings in the list, *Compare n*
- **Feedback:** *Comparing*; the comparison, with a warning where the data differ
- **Transient state:** The marked trainings
- **Result:** Their numbers side by side; a report can be written
- **Validation:** The button waits while something works
- **Commit:** Service: `train_ask` `compare` (and `report`)
- **Completion:** The comparison is shown
- **Cancellation:** *Cancel* in the header
- **Failure:** The error bar
- **Undo:** no
- **Keyboard:** Tab, Space and Enter
- **Reduced motion:** The global reduced-motion rule of app.css: nothing moves, the same feedback
- **Performance target:** None stated
- **Verification:** src/lib/train/train.test.ts; e2e/training.mjs
- **Review:** none

## Make a model of a training and evaluate it on a partition a person chooses

`model.export-evaluate`

- **Workspace:** datasets
- **Preconditions:** The training has ended
- **Trigger:** In *Export model*: checkpoint, identifier, version, *Export*; in the model: a partition, *Evaluate*
- **Feedback:** *Exporting* and *Evaluating* in the header
- **Transient state:** The fields of the export
- **Result:** The model is listed with its evidence
- **Validation:** Partitions for tests are never offered; approving, retiring, deleting and releasing ask first
- **Commit:** Service: `train_ask` `export` and `evaluate`
- **Completion:** The model is read again
- **Cancellation:** *Cancel* in the header
- **Failure:** The error bar
- **Undo:** no
- **Keyboard:** Tab and Enter
- **Reduced motion:** The global reduced-motion rule of app.css: nothing moves, the same feedback
- **Performance target:** None stated
- **Verification:** src/lib/train/train.test.ts; e2e/training.mjs
- **Review:** none

## Add pictures of the target and find the target in them

`calibration.images`

- **Workspace:** calibration
- **Preconditions:** A target is defined; nothing else works
- **Trigger:** *Add images…* or *Add validation images…*, and pictures in the dialog of the system
- **Feedback:** *Looking for the target n of m* with *Cancel*; problems of single pictures; the first new view is chosen
- **Transient state:** Working
- **Result:** The views with what was found in each
- **Validation:** The buttons wait while something works
- **Commit:** Service: `studio_run` `add_views`; *Detect in all images* sends `detect`
- **Completion:** The views are listed
- **Cancellation:** *Cancel*: *Stopping…* at once
- **Failure:** The error bar of the studio with its kind; a message with its code per picture
- **Undo:** Not determined for adding views; changes of features are edits of the studio with Ctrl Z
- **Keyboard:** Tab and Enter; Ctrl Z, Ctrl Y and Ctrl S in the studio
- **Reduced motion:** The global reduced-motion rule of app.css: nothing moves, the same feedback
- **Performance target:** None stated
- **Verification:** src/lib/studio/studio.test.ts; e2e/calibration.mjs
- **Review:** none

## Compute the calibration of the camera and the plane

`calibration.compute`

- **Workspace:** calibration
- **Preconditions:** A view where the target was found, not only for validation
- **Trigger:** *Calibrate* in the header or in the steps
- **Feedback:** *Computing the calibration…* with *Cancel*; then the results: error, error of validation, warnings, plots; a result that is out of date says so
- **Transient state:** Working
- **Result:** The calibration is kept in the project of the studio
- **Validation:** The button waits for a view with the target
- **Commit:** Service: `studio_run` `estimate`
- **Completion:** The *Results* tab is shown
- **Cancellation:** *Cancel*
- **Failure:** The error bar of the studio; a problem of validation by itself
- **Undo:** Not determined
- **Keyboard:** Tab and Enter
- **Reduced motion:** The global reduced-motion rule of app.css: nothing moves, the same feedback
- **Performance target:** None stated
- **Verification:** src/lib/studio/studio.test.ts; e2e/calibration.mjs
- **Review:** none

## Save a calibration and let the workflow read it

`calibration.use`

- **Workspace:** calibration, workflow
- **Preconditions:** The calibration is not out of date
- **Trigger:** *Save calibration…*, a file, then *Use … in workflow*
- **Feedback:** A notice with the path, then the node that reads it
- **Transient state:** A question before an existing file is replaced
- **Result:** A file `.ovcalib.json` and a node of the workflow that reads it
- **Validation:** Saving waits while the result is out of date; a file is replaced only after a yes
- **Commit:** Service: `studio_save_calibration`; the node is one edit command of the workflow
- **Completion:** The notice is shown
- **Cancellation:** The dialog, or *No* to replacing
- **Failure:** The error bar of the studio
- **Undo:** The node: yes, one undo step in the workflow; the file: no
- **Keyboard:** Tab and Enter
- **Reduced motion:** The global reduced-motion rule of app.css: nothing moves, the same feedback
- **Performance target:** None stated
- **Verification:** src/lib/studio/studio.test.ts; e2e/calibration.mjs
- **Review:** none

## Run the workflow so that it stops at breakpoints, or at the first node

`debug.start`

- **Workspace:** workflow
- **Preconditions:** A workflow is open; nothing runs
- **Trigger:** *Debug* below the graph or Ctrl F5; Shift with the click or Ctrl Shift F5 stops before the first node
- **Feedback:** The panel below shows *Debug*; the bar below the graph shows the steps; at a stop the node is named, with its values, and the graph shows it, also inside a subgraph
- **Transient state:** The run and where it stands
- **Result:** A run that stands or has ended
- **Validation:** The button waits without a workflow; the keys act in the workflow place
- **Commit:** Service: `debug_workflow`; its state through `debug_state`
- **Completion:** The steps go away at the end
- **Cancellation:** See *debug.stop*
- **Failure:** Problems of the run in the panel below; a node that failed in the debug view
- **Undo:** no
- **Keyboard:** Ctrl F5, Ctrl Shift F5
- **Reduced motion:** The global reduced-motion rule of app.css: nothing moves, the same feedback
- **Performance target:** None stated
- **Verification:** src/lib/panels/debug.test.ts; e2e/debugging.mjs; e2e/engineering.mjs; e2e/journeys.mjs; e2e/vision-studio.mjs
- **Review:** none

## Go one node further, into a subgraph or out of it

`debug.step`

- **Workspace:** workflow
- **Preconditions:** A debug run stands
- **Trigger:** *Step over* F10, *Step into* F11, *Step out* Shift F11, or the step of a node
- **Feedback:** The stop goes, the next one is shown; values just computed are marked
- **Transient state:** Running between two stops
- **Result:** Standing at the next node
- **Validation:** The buttons wait for a stop
- **Commit:** Service: `debug_command` `step_over`, `step_into` or `step_out`
- **Completion:** The new stop is shown
- **Cancellation:** *Pause* or stop
- **Failure:** Problems of the run in the panel below
- **Undo:** no
- **Keyboard:** F10, F11, Shift F11
- **Reduced motion:** The global reduced-motion rule of app.css: nothing moves, the same feedback
- **Performance target:** None stated
- **Verification:** src/lib/panels/debug.test.ts; e2e/debugging.mjs (step over; into and out have no scenario yet)
- **Review:** none

## Go on to the next breakpoint or to the end

`debug.continue`

- **Workspace:** workflow
- **Preconditions:** A debug run stands
- **Trigger:** *Continue* or F8
- **Feedback:** The stop goes; the next stop or the end of the run is shown
- **Transient state:** Running
- **Result:** The next stop, or the results of the run
- **Validation:** The button waits for a stop
- **Commit:** Service: `debug_command` `continue`
- **Completion:** At the end the steps go away
- **Cancellation:** *Pause* or stop
- **Failure:** Problems of the run in the panel below
- **Undo:** no
- **Keyboard:** F8
- **Reduced motion:** The global reduced-motion rule of app.css: nothing moves, the same feedback
- **Performance target:** None stated
- **Verification:** src/lib/panels/debug.test.ts; e2e/debugging.mjs; e2e/vision-studio.mjs
- **Review:** none

## End a run, also one that stands at a breakpoint

`debug.stop`

- **Workspace:** workflow
- **Preconditions:** A run is in progress
- **Trigger:** *Cancel* below the graph or Shift F5
- **Feedback:** *Stopping…* at once, *after the current computation*
- **Transient state:** Stopping
- **Result:** The run ends as cancelled and is invalid; the debug state is gone
- **Validation:** Only while something runs
- **Commit:** Service: `cancel_run`
- **Completion:** Run and Debug are back
- **Cancellation:** none
- **Failure:** Problems of the run in the panel below
- **Undo:** no
- **Keyboard:** Shift F5
- **Reduced motion:** The global reduced-motion rule of app.css: nothing moves, the same feedback
- **Performance target:** None stated
- **Verification:** src/lib/panels/debug.test.ts; e2e/debugging.mjs; e2e/cancel-and-conflict.mjs
- **Review:** none

## Run the saved workflow and the experiment with the same inputs and see what differs

`experiment.compare`

- **Workspace:** workflow
- **Preconditions:** An experiment is open
- **Trigger:** *Run both* in the experiment
- **Feedback:** *Running…*; a table of the outputs, saved beside changed, what differs first and strong; what cannot be compared says so; a warning when the inputs differ
- **Transient state:** Running
- **Result:** The comparison; nodes with effects are not run
- **Validation:** The button waits while it runs
- **Commit:** Service: `workbench_ask` `experiment_run` for both sides, then `experiment_compare`
- **Completion:** The table is filled
- **Cancellation:** Not determined: there is no stop for it
- **Failure:** Problems in the panel below
- **Undo:** no
- **Keyboard:** Tab and Enter
- **Reduced motion:** The global reduced-motion rule of app.css: nothing moves, the same feedback
- **Performance target:** None stated
- **Verification:** src/lib/panels/experiment.test.ts; e2e/window.mjs
- **Review:** none

## Stop looking at an experiment without taking it over

`experiment.close`

- **Workspace:** workflow
- **Preconditions:** An experiment is open
- **Trigger:** The cross of the experiment
- **Feedback:** Its tab goes; the panel below shows the results
- **Transient state:** none
- **Result:** The experiment is closed; its file is kept
- **Validation:** none
- **Commit:** None: the window only (`ExperimentModel.close`)
- **Completion:** At once
- **Cancellation:** none
- **Failure:** none
- **Undo:** No; the file opens it again
- **Keyboard:** Tab and Enter
- **Reduced motion:** The global reduced-motion rule of app.css: nothing moves, the same feedback
- **Performance target:** None stated
- **Verification:** src/lib/panels/experiment.test.ts (touched, no case of its own)
- **Review:** none

## Stop work that runs in the background

`tasks.stop`

- **Workspace:** everywhere
- **Preconditions:** The task has not ended and is not stopping
- **Trigger:** The sign of the tasks in the top bar, or *Background tasks* in the list of everything, then *Stop* in its row
- **Feedback:** The row says *Stopping*; the list is read again
- **Transient state:** Stopping
- **Result:** The task is cancelled and not reported as news
- **Validation:** Stop is not offered for what ended or stops
- **Commit:** Service: `window_task_cancel`, or `workbench_ask` `task_cancel` for the work of a dataset
- **Completion:** The row goes to the finished ones
- **Cancellation:** none
- **Failure:** The row in red, with what happened
- **Undo:** No; interrupted work can be resumed in its place where that is supported
- **Keyboard:** The list of everything, then Tab to Stop
- **Reduced motion:** The ring does not turn (`motion-reduce:animate-none`), and the global rule
- **Performance target:** None stated; read every second while work runs, every five otherwise
- **Verification:** src/lib/panels/evidence.test.ts; e2e/optimization.mjs
- **Review:** none

## Find and do anything by its name: a command, a workflow, a file, a node, a lesson

`command.palette`

- **Workspace:** everywhere
- **Preconditions:** none
- **Trigger:** Ctrl K or Ctrl P, words (`>` commands, `?` lessons, `@` nodes), Enter or a click
- **Feedback:** A box with what matches, its group and its keys; *· on* for what is switched on; *No matches.*
- **Transient state:** The words and the chosen row
- **Result:** What was chosen is done and remembered among the last twelve
- **Validation:** Only what can be done here and now is listed
- **Commit:** What the command does
- **Completion:** The box closes and the focus is back where it was
- **Cancellation:** Escape, or a press outside
- **Failure:** That of the command
- **Undo:** As the command
- **Keyboard:** All of it: arrows, Enter, Escape
- **Reduced motion:** Comes in 120 ms by a transition; with reduced motion at once
- **Performance target:** None stated
- **Verification:** e2e/keyboard.mjs; e2e/journeys.mjs; e2e/window.mjs; e2e/wiring.mjs
- **Review:** none

## Do a command by its keys

`command.key`

- **Workspace:** everywhere
- **Preconditions:** The command can be done now; in a text field only those that allow it
- **Trigger:** Its keys, for example F5, Ctrl S, Alt 2, Ctrl J
- **Feedback:** That of the command; hints name the keys (`withKeys`)
- **Transient state:** none
- **Result:** The command is done
- **Validation:** `heard` and `can` in `shell/commands.ts`; keys a person sets are refused when another command has them
- **Commit:** What the command does
- **Completion:** At once
- **Cancellation:** none
- **Failure:** That of the command
- **Undo:** As the command
- **Keyboard:** It is the keyboard
- **Reduced motion:** Not applicable
- **Performance target:** None stated
- **Verification:** src/lib/shell/keys.test.ts; e2e/keyboard.mjs
- **Review:** none
