# Audit of the interface as it is

2026-12-14, commit `176bf19` (M9). What was done: the code of every surface was
read, 14 films and 58 pictures of the application were made in CI (workflow
*Recordings*, artefacts `films` and `pictures-application`), of which Claude looked
through three films (first workflow, Dataset Studio, interaction) and one picture,
and the visible controls were counted in the editor of a build without the shell. What was **not** done: nobody was
watched working, and no person has confirmed these findings. Single problems are
in [known-problems.md](known-problems.md); what follows is their order.

## In one paragraph

Everything the program can do is on the screen, sorted by *which part of the
program* it belongs to and not by what somebody is doing. Opening a workflow of 35
nodes shows 62 controls before anything is selected, and gives the graph 37 % and the
picture under a tenth of the window. The three large places (editor, Dataset Studio,
Calibration Studio) replace each other, so the picture, the rule that judges it
and the picture it was wrong about are never side by side, and going from one to
another forgets what was set up in the first.

## The places and what they show

| Place | How one gets there | Controls at once | Further levels inside |
| --- | --- | --- | --- |
| Editor | always, if no studio is open | 62 with nothing selected; the inspector adds those of the node | 6 tabs below |
| – Image viewer | always, lower right | 12, and 12 more per overlay layer | layers, measuring, histogram, profile |
| Dataset Studio | button in the toolbar; replaces the editor | 14 in its frame | 7 tabs |
| – Samples | tab | about 47 with one sample selected | |
| – Annotate | tab | about 35 | |
| – Classes, partitions, files | tab | 2 to 25 | 6 parts |
| – Quality | tab | 8 to 11 | 7 parts |
| – Evaluate | tab | | list, 4 views, 6 tabs in a study: three levels |
| – Train | tab | 22 and more for a new training | 4 lists, 7 views |
| Calibration Studio | button in the toolbar; replaces the editor | about 30 and every setting of the method | 4 tabs |

## What is wrong with the arrangement

**By part of the program, not by work.** Training is the seventh tab of a dataset;
debugging, timings and the batch of a dataset are tabs of one panel, so looking at
one hides the other, and a run takes the panel for itself. The editor has a
*Dataset* tab and the toolbar a *Datasets* button; they are unrelated things.

**One place at a time.** A studio takes the editor out of the page. Lost each time:
zoom and tool of the viewer, all measurements, opened rows of the timings, the
search in the library. Inside the Dataset Studio every change of tab loses
scrolling, drafts and reports.

**Nothing has an address.** There are no tabs, no recent files, no going back, no
list of commands. Twelve texts tell the person to go to a place (*freeze a version
first*) without taking them there.

**The way from a result to its cause is cut.** A problem selects its node but does
not bring it into view; samples a batch got wrong cannot be listed; a wrong result of a
study cannot be run in the graph; a threshold found in a study cannot be put into
the workflow.

**Every look at a detail is undone.** Each run fits the picture again, so whoever
tunes a setting while looking at a scratch zooms in after every run.

## Tasks of an engineer

Counted from the code and the films, with the keyboard not used. *Places* is how
often the whole window changes.

| Task | Today | Places |
| --- | --- | --- |
| Say why one part was rejected | run; *Results*; read which value is false; find the node that gives it by eye; click it; find its picture in the viewer's list | 1 |
| Tune a setting on one detail | select the node; scroll the inspector; type; run; **zoom in again**; repeat | 1 |
| Add a node between two others | search; drag its name; drop it anywhere; pull two wires; remove the old one; move it: three to five undo steps | 1 |
| See what a change does to all pictures | open *Dataset*; open a file; run the batch; read counts; the wrong ones cannot be listed | 1 |
| From a wrong sample of a study to the rule | *Evaluate*; study; sample; note its name; leave the studio; load the picture by hand; run | 2, and the way back |
| Use a calibration in a workflow | leave the editor; make it; *Use in the workflow*; go back to see what changed | 2 |
| Train on corrected samples | Datasets; *Train*; be told to freeze a version; find *Versions* in another tab; freeze; return; start again | 1, three tabs |

## Keys

The table of keys and their conflicts was made for M9; the two conflicts that
changed more than one thing at once are corrected there (`176bf19`). What remains:

- studios have keys of their own, and most keys of the editor end at their door;
- the arrows mean five things (walk through samples, move the picture, nudge, run
  the next sample, move a node);
- the same place fits with `0` everywhere but in the graph;
- `Ctrl+S` works in the Calibration Studio and does nothing in the Dataset Studio.

## Waiting

| Work | Progress | Can be stopped |
| --- | --- | --- |
| Run, debug run | counts | yes |
| Batch, long work on a dataset, calibration | n of m | yes |
| Training, search | epochs or trials, bar | yes |
| Profile, recording | a button that cannot be pressed | **no** |
| Comparing, agreement, preview of a partition, history | **nothing** | no |
| Pixels of a picture | **nothing** | older ones are dropped |

Five looks for one idea. At `176bf19` nothing said that a stop had been asked for
until the work had ended, which matters where a library cannot be interrupted; since
then the button says *Stopping…* at once. A second long operation on
one dataset is ignored without a word.

## What works and stays

Changes are commands with one undo each. What fits a port is answered by the
engine. A result out of date is marked. Frozen versions and proposals look
different from truth. Painting, moving a region, moving a node and changing the
size of a panel follow the hand without a late picture up to 1000 nodes
([interaction-performance.md](../interaction-performance.md)).

## What follows from it

1. Work decides what is on the screen; parts of the program do not.
2. Everything that can be opened is a document with a tab, and documents lie
   beside each other. Studios stop being places.
3. One inspector, which shows what is selected and nothing else.
4. Every result leads to its cause, and back.
5. What is done rarely is found by its name, not by its button.

[concepts.md](concepts.md) says in which three ways this was tried.
