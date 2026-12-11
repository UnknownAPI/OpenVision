# Demonstration sequence (about 20 minutes)

For presenting the showcase to engineers. Prepare once with the README's
reproduction steps; everything below runs from `examples/real-world-showcase`.

1. **The data and its honesty (2 min).** `node scripts/visa.mjs plan`:
   licence, size, pinned hashes, profiles. Explain that tuning and
   evaluation are disjoint and that ground truth enters only `gt_*` nodes.
2. **Classical PCB inspection in the editor (4 min).**
   `openvision-studio pcb-inspection/inspect_pcb.ovflow.json cache/visa/extracted/pcb1/quick.ovdata.json`.
   Click a few samples in the Dataset tab and show the board axes, the
   difference outlines and the findings list. Then show an upside-down
   board being found at 180°.
3. **The surprise (2 min).** The orientation baseline: balanced accuracy
   0.85 without looking at defects
   ([../reports/results.md](../reports/results.md#the-orientation-confound)).
4. **AI only vs hybrid (5 min).** Open
   `hybrid-inspection/inspect_hybrid.ovflow.json` with the same dataset
   and show the aligned board with its heat map. Compare the table: AUROC
   0.847 → 0.914 and Dice 0.215 → 0.583. Walk through the functions
   ([hybrid-walkthrough.md](hybrid-walkthrough.md)).
5. **Identification (2 min).** `identification/read_board_marking.ovflow.json`:
   the board marking read by PP-OCRv5 after alignment, and the O/0
   confusion that sends boards to review.
6. **Many parts (2 min).** `multi-component/inspect_capsules.ovflow.json`:
   per-capsule results with `for_each`. Be candid about the segmentation
   limits.
7. **An agent builds an inspection (2 min).** Walk through
   [../reports/mcp-session.md](../reports/mcp-session.md): a refused
   transaction, the structured error, the recovery, then run, batch and save.
8. **What does not work yet (1 min).** The defects and gaps in
   [../reports/platform-assessment.md](../reports/platform-assessment.md).
