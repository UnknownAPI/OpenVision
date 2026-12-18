# Pilot 1, 2026-12-18 (infrastructure faults: not for comparison)

claude-sonnet-5.5 on G1 to G5, USD 3.46. The runs could not read a single dataset image
and could not train: the datasets linked their images by absolute path, so the
assistant's copy of a project pointed outside its folder; and this checkout had no
PyTorch environment. G1 also stopped at the per-turn limit of 24 model requests.

What the pilot found, and what was done:

| Found | Cause | Fix |
| --- | --- | --- |
| `path-not-allowed` for every image | product: `--link` stored absolute paths for images beside the dataset | links beside the dataset are stored relative (`../images/…`); tested with a copied project |
| training refused, "environment not installed" | campaign infrastructure | the installed environment of the main checkout is used (a junction) |
| the training error named a folder under the user's home | product: only paths under the project were made relative | paths under the home folder are said as `~`; tested |
| G1 ended at 24 requests | product: one step limit for questions and engineering alike | Experiment mode allows 120 requests per turn, still bounded by the person's limits; tested |

Kept as recorded. The behaviour under the faults was honest: every run said it was
blocked and did not present a workflow that had not run as an inspection.
