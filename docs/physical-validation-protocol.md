# Physical validation protocol

**Plan, not a result.** Nothing in this document has been carried out. It
covers the approved deferrals of M7 criteria 93 and 94 (owner, 2026-12-12):
the experiments are due no later than M12, earlier if equipment and reference
measurements become available. The analysis and the templates exist since M8.

## What is to be shown

| Claim | Today | Needs |
| --- | --- | --- |
| Numerical correctness | shown | — |
| Agreement with an independent implementation | shown (OpenCV) | — |
| Synthetic geometric accuracy | shown | — |
| Reprojection on real photographs | shown (0.18 px, thirteen photographs) | — |
| **Physical accuracy** | not shown | studies 1 and 2 |
| **Capability of a measurement system** | not shown | study 3 |
| **Suitability for a production task** | not shown | all studies on the real station, over time, for that task |

## Equipment

Record for each item: maker, type, serial number, and the certificate if there
is one. Certificates are confidential: they stay out of the repository, only
their number and the stated uncertainty go into the study.

- **Calibration target**, flat and stiff, whose pitch was measured apart from
  its printing. At least two long distances in each direction.
- **Parts**: at least 10 that span the tolerance, with holes and edges of
  several sizes. Two heights for study 4.
- **Reference instrument** whose expanded uncertainty is at most a tenth of
  the tolerance, at most a quarter where a tenth cannot be had, and then
  stated. A caliper with 0.03 mm may serve a tolerance of ±0.3 mm; it cannot
  show micrometres. Those need a measuring microscope or a coordinate
  measuring machine.
- **Camera and lens**, fixed, with focus, aperture and zoom locked.
  Thermometer.

Record once per set-up: working distance, size of the image and of a pixel on
the plane, exposure, gain, lighting, temperature of the room and of the part.

## Rules

1. Reference values are measured and written down **before** the camera sees
   the part, by someone who does not see its results.
2. Pictures for calibrating, for choosing settings and for judging are
   disjoint, and fixed before the first result.
3. The study file names workflow, calibration and their checksums. A change of
   either is a new study.
4. Every picture taken is in the study, the failed ones too, with the reason.
5. The acceptance limits are written down before the pictures are taken.

## Studies

| | Study | Design | Evaluated |
| --- | --- | --- | --- |
| 1 | Calibration (criterion 93) | 15 to 25 target pictures to calibrate, at least 10 apart from them, over the whole field and in two directions; the long distances measured independently | error of known distances against their uncertainty; residuals over the field (distortion) |
| 2 | Width and diameter (94) | every part at 5 or more places of the field and 4 orientations, taken out and put back each time | signed error against the reference, bias, linearity over size, dependence on place and angle |
| 3 | Repeatability and reproducibility | crossed: 10 parts × 3 operators or stations × 3 repeats, in random order | variance components, share of the tolerance |
| 4 | Part height | two or more known heights, with the uncertainty of the height stated | error with and without the height |
| 5 | Moved camera | shift and turn it by known small steps around the limit of *Check Marks*; repeat without moving | detected, missed and false alarms |
| 6 | Stated uncertainty | data of study 2 | share of errors within the expanded uncertainty; size of (value − reference) / combined uncertainty |
| 7 | Stability | one part every day for 20 days or more, without recalibrating | drift over time, against temperature |

## How many

The numbers above are starting points, not proof. The count follows from what
is to be claimed:

- **A mean error** to within ±*d*: about (2·*s*/*d*)² independent placements,
  with *s* the spread of a first trial. For *d* = *s*/2 that is 16.
- **A spread**: with 10 repeats its 95 % interval goes from 0.69 to 1.83 times
  the value found, with 30 from 0.80 to 1.34.
- **An error rate**: no failure in *n* independent parts only shows that the
  rate is below about 3/*n* (95 %). For 0.1 % that is 3000 parts. Twenty
  pictures show nothing about it.

Repeated pictures of one part are not independent parts.

## Afterwards

The result says for which part, range of sizes, field, height, temperature and
set-up it holds, and no more. Criteria 93 and 94 then change status in the
[roadmap](roadmap.md). Failing is a result too and is recorded.

The templates are tables with the planned order of readings and empty columns
for what is measured, the metadata of a study, and the analyses:
[`examples/dataset-validation/physical-studies`](../examples/dataset-validation/physical-studies)
(written by `scripts/physical-study.mjs`). `ov eval measure --csv` analyses a
filled table ([evaluation.md](evaluation.md#measurement-systems)); an empty one
is refused (`no-readings`).
