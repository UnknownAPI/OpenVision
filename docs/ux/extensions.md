# How an extension appears in the window

For authors of extensions. An extension never brings interface code for its nodes: the
window draws every node, property, port and value from what the extension registers in
`ov-core` (architectural invariant 3; the SDK is [extension-sdk.md](../extension-sdk.md)).
What follows is what each piece of a registration becomes, and how to write it so that it
reads like the rest of OpenVision. What is said here is what the code does today.

## A node

| Registered (`NodeDefinition`) | Where it appears | Write it so |
| --- | --- | --- |
| `display_name` | the node in the graph, its row in the library, the title of the properties, the list of everything (Ctrl K) | Sentence case, the usual term of the field, two or three words: *Find edge*, *Fit circle*. No vendor name, no type in it. |
| `description` | under the name in the properties, as the hint of the library row, *Explain* (F1), and what agents read in the catalog | One or two sentences saying what it does and what it gives, not what it is called. Required: `everything_in_the_catalog_is_described` fails without it. |
| `category`, `/`-separated | the group of the library row (`Image/Filter`) | Reuse a first level the library already has (`Image`, `Find`, `Calipers`, `Fitting`, `Features`, `Math`, `Logic`, `AI`, `Calibration`, …) before inventing one; at most two levels. |
| `version` | nowhere for a person; it migrates workflows | — |
| `capabilities` | whether a preview may compute the node again; *effects* are never run in a preview or by an experiment | Declare effects honestly; they are binding (invariant 8). |

There are **no icons per node and no colours per category**: the window marks a node by its
name and by the colours of its ports, so that the graph stays calm (specification,
section 12). Icons belong to places, views and commands, and come from Lucide.

## Inputs: the properties

Every input of a node is a property row (`lib/properties`, derived from the definition;
there is no code for a kind of node).

| Registered (`InputDefinition`) | What it becomes |
| --- | --- |
| `display_name`, `description` | the name of the row; the description opens under the name with its type, range and default |
| `ty` | the editor of the value: a number field (`NumberField`: typed, pulled, arrows), a switch, a text, a choice for an enum (its variants by their display names), a list; a type without a constant is only connected |
| `default` | the value until a person changes it; a changed value has a blue point that goes back to it |
| `group` | rows of one group stand under a heading (*Acceptance limits*) |
| `advanced()` | folded under *Advanced* |
| `applies_when(input, values)` | left out while the other input has none of the values, unless set or wrong; counted and found by search |
| `with_range(min, max)` | the limits of the number field; a constant outside is an error of the workflow (`value-out-of-range`) before running |
| `naming_file(&[".png"])` | the property offers the project's files of those endings and takes one that is dropped; a file dropped on the graph becomes the node that reads it |

Write a name of an input as a noun phrase in sentence case (*Minimum area*, not
*min_area*); the identifier (`PortId`) is shown only where it is needed (the hint of the
name, expressions). Order the inputs as a person sets them: what is changed often first.

## Outputs: the results

`display_name` and `description` of an output name its row in the results of a run and its
port. A value is shown by its type (`formatValue`): numbers in Geist Mono with figures of
equal width, a quantity with its unit after a space, an enum by its variant's display name,
a picture in the viewer. An output with `diagnostic` is filled only when a run asks for that
level and is marked *diagnostic*; nothing the inspection decides may depend on it.

## Ports and types

A port's colour is derived from the identifier of its type (`typeColor`): every type of an
extension gets a stable colour without a change to the window; a list or an optional takes
the colour of what it holds. The type's `display_name` is what a port says (`List<Float>`);
its description is in the catalog. A connection is judged by the compiler, never by names in
the window.

## Units

A number with a unit is a **quantity type** (`TypeDefinition::quantity`, [type-system.md](../type-system.md#quantities-and-units)), never a float
with the unit in its name. Its units are listed with their symbols; the window shows the
symbol after the value with one space (`2.5 mm`), offers the units in the editor of a
constant, and converts nothing on its own. Write symbols as SI writes them (`mm`, `µm`,
`px`, `°`, `ms`).

## Wording

Professional English, sentence case, no exclamation marks. An error says what happened and
what to do, and has a stable kebab-case `code`. A description does not repeat the name. Use
the term of the field (*False acceptance rate*), not a paraphrase.

## Beyond nodes

What else an extension registers appears through the same generic mechanisms: resource
formats in the files of a project and the *Add resource from file…* command, overlays in the
viewer's layers, plots as `PlotView`, inference and training backends in the Model Manager
and the training studio, data contributions in the datasets. A frontend extension of the
window itself (`extensibility/registry.ts`) adds commands (found by Ctrl K, with keys), views
of the side panel and places (`contributePlace`, after the four that are built in), and
follows [README.md](README.md#the-window) for where a thing goes.

## Checks

`everything_in_the_catalog_is_described` (descriptions), the generic renderer and its
component tests (`lib/properties`), and `examples/extensions/ov-ext-example`, which uses
every SDK capability with `ov-core` as its only dependency. Not checked by a program: the
wording and the choice of category; a review looks at them.
