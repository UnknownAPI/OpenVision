# Better settings, on real pictures

What `ov optimize`, experiments and recordings found on pictures of VisA (CC BY
4.0). Guide: [docs/optimization.md](../../docs/optimization.md),
[docs/experiments.md](../../docs/experiments.md).

| Script | Question | Result |
| --- | --- | --- |
| `candle.mjs methods` | Five ways to search, the same question and budget | `results/candle-methods.json` |
| `candle.mjs tradeoff` | Errors, undecided parts, time and memory at once | `results/candle-tradeoff.json` |
| `candle.mjs judge` | Are the chosen settings better on pictures no search saw? | `results/candle-judged.json` |
| `light.mjs` | A classifier that is worth nothing under another light, and how little is enough | `results/candle-light.json` |
| `boards.mjs` | Boards taken one way up, judged the other way up | `results/boards-turned.json` |
| `unlocated.mjs` | From a failed run to a change of the workflow | `results/unlocated.json` |

They need the pictures of the [showcase](../real-world-showcase/README.md#reproducing)
and a build with `--features opencv,onnx`; `light.mjs` and `boards.mjs` also the
models of [model-training](../model-training/README.md). Datasets, searches and
copies go to `cache/` folders that Git ignores.

**How far the numbers go.** One laptop processor (Intel Core Ultra 7 356H). Few
pictures: every value has an interval in the files, and one picture more or less
is 1 to 4 points. No production line was seen.

## Settings of a classical inspection

The surface inspection of the showcase, made for macaroni, finds dents on candles
badly: 49 % of both classes recognised, more than half of the good ones refused.
Six settings were searched on 75 good and 25 defective candles, with the rule that
at most half of the good ones may be refused.

Best share of both classes recognised after so many trials, middle of five seeds
(lowest to highest):

| Search | 20 trials | 60 trials |
| --- | --- | --- |
| Grid of 64 points chosen by hand | 0.31 | 0.34 |
| Local, from the settings there were | 0.45 | 0.60 |
| Random | 0.58 (0.50 to 0.64) | 0.64 (0.59 to 0.67) |
| Evolution | 0.58 (0.53 to 0.68) | 0.66 (0.60 to 0.68) |
| Bayesian | 0.62 (0.53 to 0.73) | 0.70 (0.68 to 0.79) |

One problem and five seeds: this says how they behave here, not which is best. The
local search starts from what is there, ends in the valley next to it and gives the
same with every seed. Two values per setting, as in the grid, miss what matters.

The best trial of all was chosen **by name and with a reason**, and only then tried
on 125 candles no search had seen:

| | Development, 100 | Never seen, 125 |
| --- | --- | --- |
| Settings there were | 0.49 | 0.48 (0.39 to 0.57) |
| Chosen | 0.79 | 0.74 (0.67 to 0.80) |

Much better, and worse than the search believed: the best of 240 trials is partly
the luckiest. It still refuses 46 % of good candles and passes one defective in 25,
and takes 23 instead of 16 ms. **It is no candidate for production**, only the
better of two bad ones; the trained classifier of model-training reaches 0.96, under
this very light ([see below](#candles-under-other-light)). The
workflow file was not changed: the choice is a patch in the result file.

## Several aims

200 trials with five objectives that are never added up: defective accepted, good
rejected, undecided, time, memory. 135 keep the limits, and 81 of those are better
than every other in some respect. Which one is right is not a property of the
numbers:

| What somebody wants | Trial | Defective accepted | Good rejected | To a person | ms |
| --- | --- | --- | --- | --- | --- |
| The fewest errors, nothing else asked | 6 | 0 % | 0 % | **95 %** | 14.8 |
| No defective accepted, at most 1 in 5 to a person | none | | | | |
| At most 1 good in 10 rejected, half to a person | 27 | 12 % | 1 % | 50 % | 6.4 |
| Nobody looks again | 61 | 12 % | 53 % | 0 % | 12.7 |
| The fastest, errors under 40 %, 3 in 10 to a person | 94 | 40 % | 1 % | 30 % | 4.4 |

The first line is why undecided parts are an objective: the inspection with no
errors decides nothing. The second is an answer too: this inspection cannot do it.

A search made earlier ran 300 trials for nothing, because undecided parts are
neither good nor bad by themselves and nobody had said the aim. A search now ends at
its first trial then.

## From a failure to a change

One board was not found (`unlocated.mjs`). The recording leads to
`locate[locate_board]/find` with no match; nothing is run again for that. In an
experiment, a copy, the search was given lower limits and more points. Both ways find
the board; with more points it is then called bad, with lower limits alone good.

On 120 development boards:

| | Found | Good: good / review / bad / not found | Defective: bad / not found |
| --- | --- | --- | --- |
| As it was | 115 | 100 / 5 / 2 / 3 | 8 / 2 |
| Lower limits and 1024 points | 118 | 99 / 7 / 4 / 0 | 8 / 2 |
| Lower limits | 119 | 101 / 6 / 3 / 0 | 9 / 1 |

So one change fixed the one picture and made others worse; looking at one picture
would have chosen it. Taking over was refused when the file was another than the one
looked at, the workflow stayed as it was until then, and is now equal to the copy.
Of the four boards found now, one is rightly good and one rightly bad, one goes to a
person and one good board is called bad. Looking longer costs time: 245 instead of
66 ms for the board that had not been found.

## Candles under other light

The small network of model-training gets 96 % of both classes right on candles as
taken, and 50 %, a guess, when the pictures are made darker or brighter. Other ways to
judge them were compared, another network of the same data and what three searches
chose with the 70 validation pictures among them, under ten changes of light (`light.mjs`). All on the 100 held-out candles,
which had been looked at in earlier work.

| Share of both classes right | As taken | Mean of 11 conditions | Worst |
| --- | --- | --- | --- |
| The network as it is | **0.96** | 0.54 | 0.50 |
| Mean and spread of the picture made the same first | 0.72 | 0.55 | 0.50 |
| Background and part made the same first | 0.71 | 0.55 | 0.50 |
| Classical rules, settings from above | 0.68 | 0.61 | 0.50 |
| Classical rules, background and part made the same | 0.69 | 0.64 | 0.50 |
| Either says defective, background and part made the same | 0.68 | 0.56 | 0.50 |
| The network trained again with varied light (1 minute) | 0.71 | 0.56 | 0.50 |
| The same, background and part made the same | 0.74 | 0.61 | 0.50 |
| **The network that began with SqueezeNet** | 0.84 | **0.82** | **0.78** |
| The same, background and part made the same | 0.84 | 0.81 | 0.77 |
| Chosen for pictures as taken: network and rules together | 0.90 | 0.58 | 0.50 |
| Chosen for the mean of five conditions: rules | 0.66 | 0.63 | 0.50 |
| Chosen for the worst of five: rules, light made the same | 0.69 | 0.64 | 0.50 |

**What helps is the network that learned on many other pictures before**, not a step
before the network, not rules beside it and not better settings. It is the worse one
on pictures as taken, 0.84, and the only one that still works under every light: its
worst is 0.78. Whoever looks at the first column alone picks the wrong network. For
use it is not good enough either: it accepts 30 to 42 % of defective candles in most
conditions. Every other way is worth nothing in at least one. The conditions count the same in the
mean, and the worst is shown beside it so that it hides nothing.

The searches could not find this, as the network was not among their parameters. It
was compared afterwards, on pictures seen before: evidence for a next step, no proof.

Why making the light the same did not help was checked, since it should undo a plain
change of brightness:

| Every pixel changed by | Both classes right | Defective accepted | Good rejected | Order of the scores (AUROC) |
| --- | --- | --- | --- | --- |
| nothing | 0.96 | 4 % | 4 % | 0.99 |
| 1 of 255 gray levels, down / up | 0.85 / 0.88 | 30 % / 0 % | 0 % / 24 % | 0.99 / 0.99 |
| 3, down / up | 0.52 / 0.61 | 96 % / 0 % | 0 % / 78 % | 0.99 / 0.98 |
| 10, down / up | 0.50 / 0.50 | 100 % / 0 % | 0 % / 100 % | 0.95 / 0.95 |

- **One gray level, which nobody sees, is enough to spoil the small network.** It still
  puts the candles in the right order; what moves is its score, past the threshold of
  0.5. Making the light the same changes an unchanged picture by about two levels,
  and that alone costs 0.96 → 0.72. The one from SqueezeNet gives exactly the same
  shares from 10 levels darker to 10 brighter.
- Making it darker by a tenth cuts off the blue of more than half of all pixels (58 %
  in the two pictures checked). That is gone and no correction brings it back.
- So the 0.96 says less than it seemed: it holds for pictures of exactly this light.
  A model for use needs a check like this table before it is released.

A picture computed darker is not a picture taken with less light: shadows, noise and
colour of a real lamp are missing here. Nothing is claimed for production.

## Is it the defect, or which way the board lies?

In the pictures of `pcb1` nearly every defective board lies upside down and most
good ones do not. Guessing from the orientation alone gets 0.85 of both classes
right. So each held-out board was judged twice, as taken and with the picture turned
by 180° (`boards.mjs`). Turning a board makes no defect and repairs none: every answer
that changes is about the orientation.

| | Both classes right, as taken | turned | Good boards lying upright, rejected as taken | turned | Boards with another answer |
| --- | --- | --- | --- | --- | --- |
| Classifier, board as it lies | 0.83 | **0.37** | 0 of 36 | **34 of 36** | 66 of 89 |
| PaDiM, board as it lies | 0.79 | 0.48 | 4 of 36 | 35 of 36 | 53 of 89 |
| PatchCore, board as it lies | 0.85 | 0.61 | 1 of 36 | 20 of 36 | 32 of 89 |
| Board found and turned upright, then PaDiM | 0.84 | 0.92 | 1 of 36 | 1 of 36 | **0 of 89** |

- **The classifier has learned how a board lies.** Turned, it finds 14 instead of 38
  of 41 defective boards. Its 0.83 is no skill in finding defects, and a search for
  better settings of it would have polished the mistake.
- Finding the board first takes the orientation out of the question: no answer
  changed. That is why its 0.84 is worth more than the 0.85 above it.
- Not everything is gone: aligned, 3 of the 11 good boards photographed upside down
  are rejected, and 1 of the 36 upright ones. Their score is higher in 70 of 100
  pairs. Such boards may differ in more than their direction; 11 are too few to say.
- Where the board was not found, the aligned way gives no answer: 11 boards as taken,
  3 turned. The columns on 89 boards are those found as taken; why turning helps the
  search was not looked into.

**This does not solve the confounding.** One single defective board lies upright here.
Whether a method finds defects on upright boards as well as on others, these pictures
cannot say; that needs other boards. A turned picture is not a second board, and its
light comes from the other side. All held-out boards had been looked at before.
