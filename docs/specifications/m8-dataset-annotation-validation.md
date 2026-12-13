# Milestone 8 — Dataset Management, Annotation and Scientific Validation

Specification as given by the project owner on 2026-12-12 (brief, parts II to
XXI). Every requirement is kept in its section and under its number; lists
were only joined into sentences. The 120 acceptance criteria are verbatim.
*Design direction* at the end is the implementer's, binding once the ADRs it
names are accepted. Status lives in [../roadmap.md](../roadmap.md), never here.

Standing restriction: the desktop application is **not** driven or automated
on the development machine. Its scenarios run in CI only.

Read existing documentation. Before implementing M8, read: CLAUDE.md;
README.md; Product vision; Architecture documentation; Roadmap; Handoff;
Existing milestone specifications; M5 Vision Studio documentation; M6
classical vision specification; M6.5 inference specification; M7 calibration
specification; Extension SDK documentation; AI-native architecture
documentation; Resource architecture documentation; Dataset-related
documentation; Type-system documentation; Relevant ADRs; Existing benchmark
results; Independent real-world showcase assessment. In particular, review:
"examples/real-world-showcase/" Resolve actual paths from the repository.
Inspect existing implementations before designing new infrastructure. Do not
duplicate functionality that already exists.

### 10. Architectural invariants

Preserve all OpenVision architectural principles. In particular: The central
execution engine remains independent of specific dataset providers; Dataset
and annotation operations use public extension contracts where appropriate;
Semantic operations remain independent of the frontend; Desktop, CLI and MCP
share authoritative application services; Runtime values remain strongly
typed; Images remain immutable and efficiently shared; Large resources are not
unnecessarily embedded in JSON; Spatial coordinate frames remain explicit;
Calibration references remain versioned; Workflow files remain deterministic
and Git-friendly; Stable identifiers remain independent of display labels;
Existing workflows and datasets remain compatible; Model predictions remain
distinct from trusted ground truth; Execution validity remains distinct from
application-defined outcomes; Training remains separate from production
inference; Optional AI capabilities do not become mandatory dependencies;
Local and offline operation remains first-class; Third-party extensions use
the same public interfaces as built-in capabilities. Do not introduce a
separate incompatible geometry system for annotation. Do not introduce a
separate incompatible image resource system for datasets. Do not hardcode
every dataset type or annotation type into the central frontend.

### 11. M8 implementation sequence

Divide M8 into independently verifiable increments. M8-A — Dataset
architecture and immutable versioning M8-B — Import, export, storage and
indexing

**M8-C — Professional dataset browser**

M8-D — Annotation architecture and extensible annotation types M8-E —
Interactive geometric annotation editor M8-F — Semantic and instance
segmentation annotation M8-G — Classical and AI-assisted annotation M8-H —
Dataset partitions and leakage prevention M8-I — Dataset quality and bias
analysis M8-J — Workflow and model evaluation M8-K — Measurement System
Analysis and Gauge R&R M8-L — Robustness and augmentation experiments M8-M —
Experiment comparison and validation reports M8-N — Training dataset
preparation and M8.5 integration M8-O — Extension SDK, CLI and MCP M8-P —
Real-world demonstrations, benchmarking and acceptance Implement each
increment coherently. Verify each increment before substantially expanding it.
Continue autonomously through the milestone. Do not stop after every ordinary
implementation increment.

## Part III — Dataset architecture

### 12. First-class dataset resources

Extend the existing dataset system into a professional first-class resource
architecture. A dataset should have appropriate: Stable dataset identity;
Display name; Description; Dataset version; Creation and modification
metadata; Source information; License; Ownership metadata; Provenance; Dataset
schema; Annotation schema; Sample count; Associated resources; Parent-version
references; Partition definitions; Relevant compatibility information.
Distinguish: Dataset identity; Dataset version; Individual sample identity;
Individual image identity; Annotation identity; Annotation revision;
Evaluation run identity; Derived dataset identity. Do not use filenames as the
only stable sample identifiers. Support relocating or renaming source files
without unnecessarily changing logical identities.

### 13. Dataset samples

A sample must be able to represent more than one image. Support appropriate:
Primary image; Additional images; Multiple camera images; Multiple lighting
conditions; Reference images; Associated masks; Associated numerical
resources; Relevant sensor metadata; Associated measurements; Calibration
references. Prepare for future: Acquisition timestamps; Camera identities;
Trigger identities; Production lot identities; Component serial numbers; Robot
poses; Depth maps; Point clouds. Do not implement full 3D acquisition during
M8. Design the sample architecture so these resources can be added without
fundamental restructuring.

### 14. Sample metadata

Support extensible typed metadata. Examples: Product type; Product variant;
Component identity; Production lot; Camera; Lens; Exposure; Gain; Lighting
configuration; Working distance; Part height; Acquisition timestamp;
Temperature; Expected outcome; Defect categories; Review status; Annotation
status; Dataset partition; Difficulty; Tags. Allow users and extensions to
define appropriate custom metadata fields. Preserve: Field identity; Data
type; Units; Validation constraints; Optionality; Allowed values; Display
metadata. Do not force every metadata field into an untyped string. Support
missing and unknown metadata explicitly.

### 15. Immutable dataset versions

Dataset versions must be immutable once published or frozen. A version should
identify the exact: Samples; Image resources; Annotation revisions; Metadata
values; Partition membership; Calibration references; Derived resources;
Transformation lineage. Editing a published dataset should create a new
working revision or version. Support: Draft working datasets; Frozen versions;
Version comparison; Parent-child lineage; Version creation; Version
duplication or branching where appropriate; Explicit migration. Do not
silently change a dataset version already referenced by: A trained model; An
evaluation run; A measurement study; A validation report; A production
release. Avoid duplicating all image bytes when creating a new dataset
version. Use appropriate shared content-addressed or immutable resource
storage.

### 16. Dataset integrity and provenance

Establish appropriate integrity mechanisms. Record: Resource checksums;
Dataset manifest checksum; Annotation revisions; Original source; Import
history; Transformation history; License and attribution; Derived-resource
provenance. Detect: Missing files; Corrupted resources; Changed source files;
Invalid annotations; Broken resource references; Inconsistent manifests;
Incompatible schemas. If externally linked source files change, do not
silently pretend that the original immutable version still exists unchanged.
Support explicit re-import or version creation.

### 17. Storage and scalability

Design for datasets ranging from a few images to very large industrial
collections. Investigate appropriate storage strategies: Managed project
resources; External linked files; Content-addressed storage; Local indexed
metadata; Efficient thumbnail caches; Lazy resource loading; Extensible
storage providers. Select an appropriate indexing approach. SQLite or another
suitable embedded database may be evaluated. Document the decision in an ADR.
Distinguish authoritative dataset manifests from disposable indexes and
caches. Ensure indexes can be reconstructed from authoritative data where
appropriate. Avoid storing millions of individual image payloads inside
workflow files. Do not require loading all sample metadata and all image bytes
into memory when opening a dataset. Support: Pagination; Indexed queries; Lazy
loading; Bounded caches; Incremental indexing; Cancellation; Progress
reporting. Measure actual scalability. Do not claim million-image support
without evidence.

### 18. Dataset import

Implement professional dataset import workflows. Support appropriate:
Individual image files; Multiple selected files; Directory import; Recursive
directory import; Existing OpenVision dataset manifests; CSV metadata; JSON
metadata; Existing annotation formats; Image-mask directory structures;
Existing evaluation-result imports. Investigate recorded video import or
extraction where available. Do not make future camera acquisition a
prerequisite. Support configurable: File matching; Sample grouping; Label
mapping; Metadata mapping; Image-mask pairing; Resource ownership; Duplicate
handling; Import conflict resolution. Provide an import preview. Report: Valid
samples; Duplicate samples; Missing images; Unsupported image formats; Missing
annotations; Invalid annotations; Ambiguous matches. Import must not silently
discard problematic records.

### 19. Dataset export

Support appropriate exports for: OpenVision dataset packages; Dataset
manifests; Selected samples; Images and annotations; Metadata tables;
Evaluation results; Training dataset partitions. Preserve stable identities
and provenance where the target format permits. When a target format cannot
preserve an annotation or metadata capability, report the loss explicitly. Do
not silently approximate or discard meaningful information. Support
reproducible exports from exact immutable dataset versions.

## Part IV — Professional Dataset Studio

### 20. Dataset browser

Expand the existing dataset browser into a professional Dataset Studio. Use
the existing Tauri, Svelte 5 and shared component architecture. Provide
appropriate: Thumbnail grid; Table view; Detailed sample view; Image viewer;
Metadata inspector; Annotation inspector; Dataset statistics; Dataset version
selector; Partition selector; Search; Filtering; Sorting; Grouping;
Multi-selection. Support efficient virtualized rendering for large
collections. Do not create thousands of active full-resolution image viewers.
Load thumbnails and detailed resources only when needed. Preserve selected
samples and relevant viewport state.

### 21. Advanced search and filtering

Users should be able to filter by: Product; Defect type; Expected outcome;
Actual outcome; Review status; Annotation status; Dataset partition;
Production lot; Camera; Tags; Date ranges; Numerical metadata; Measurement
ranges; Prediction scores; Evaluation errors; Missing metadata. Support
combined filter conditions. Use typed, programmatically accessible query
definitions. Do not implement complex filters exclusively as frontend state.
Allow saving reusable views or filter configurations.

### 22. Sample review and bulk editing

Support: Editing sample metadata; Applying tags; Removing tags; Bulk label
editing; Assigning review status; Assigning dataset partitions; Moving samples
between draft groups; Comparing selected samples; Identifying missing
annotations; Reviewing invalid samples. Bulk operations must be: Explicit;
Previewable; Revision-aware; Undoable where appropriate; Transactional where
appropriate. Do not partially modify a dataset silently if a bulk operation
fails. Provide meaningful progress and cancellation behavior.

### 23. Dataset comparison

Support comparing: Different dataset versions; Different production lots;
Training versus validation samples; Normal versus anomalous samples; Human
labels versus predictions; Different model predictions; Different workflow
results. Use existing linked image-viewer architecture. Allow appropriate:
Synchronized zoom and pan; Spatially valid overlay comparisons; Side-by-side
images; Annotation visibility; Difference visualization; Metadata comparison.
Do not synchronize incompatible coordinate systems without an appropriate
spatial relationship.

## Part V — Annotation architecture

### 24. First-class annotation system

Create a coherent annotation architecture using existing OpenVision geometry,
types, spatial frames and resource contracts. Annotations must not exist only
as graphical overlays. An annotation should have appropriate: Stable
annotation identity; Associated sample identity; Associated image identity;
Annotation type; Class identity; Geometry or resource reference; Coordinate
frame; Annotation attributes; Author information where applicable; Source;
Creation metadata; Revision; Review status; Provenance; Optional confidence or
quality metadata. Distinguish: Human-created annotations; Imported
annotations; Classical vision proposals; Model-generated proposals; Propagated
annotations; Reviewed annotations; Rejected annotations; Independently
measured physical references. Do not automatically promote predictions to
trusted ground truth.

### 25. Annotation schemas and classes

Allow users to configure annotation schemas. Support: Stable class
identifiers; Display names; Descriptions; Colors; Class hierarchy; Required
attributes; Optional attributes; Allowed annotation types; Review
requirements; Class-specific validation rules. Support: Classification;
Multiclass labeling; Multi-label classification; Multiple defect categories;
Multiple annotations per object; Multiple objects per image. Class renaming
must not invalidate existing annotations or model references. Class deletion
and schema changes must have explicit compatibility and migration behavior.

### 26. Supported annotation types

Implement professional initial annotation support for:

**Image-level annotations**

Classification labels; Multiple labels; Normal/anomalous status;
Application-defined expected outcomes.

**Object-level annotations**

Points; Bounding boxes; Rotated bounding boxes; Polygons; Polylines; Line
segments; Circles; Ellipses.

**Pixel-level annotations**

Binary masks; Semantic segmentation; Instance segmentation; Multi-label masks
where appropriate; Anomaly masks; Ignore regions.

**Feature annotations**

Named keypoints; Landmark groups; Skeletons; Object orientation;
Two-dimensional poses.

**Text annotations**

Text regions; OCR transcriptions; Character attributes where appropriate.

**Industrial metrology annotations**

Expected distances; Expected diameters; Expected widths; Expected angles;
Expected areas; Nominal measurements; Tolerance intervals; Independently
measured reference values; Reference measurement uncertainty. Allow
extension-defined additional annotation types. Prepare future-compatible
contracts for 3D annotation. Do not implement the full 3D annotation workspace
in M8.

### 27. Geometry and spatial correctness

Reuse existing coordinate frame and geometry contracts. Support appropriate
annotation placement in: Original image coordinates; Cropped-image
coordinates; Resized-image coordinates; Fixture-relative coordinates;
Registered images; Rectified images; Calibrated physical planes. Preserve
original coordinate provenance. When transforming annotations: Points must
transform correctly; Polygons must preserve valid geometry; Rotated rectangles
must not silently become mathematically invalid representations; Masks must
use appropriate categorical interpolation; Keypoint visibility must remain
meaningful; Text orientation must remain appropriate. Where a transformation
cannot preserve a geometry type exactly, use an explicit supported conversion
or report the limitation. Do not invent calibrated physical coordinates for
uncalibrated images.

### 28. Annotation validation

Provide structured validation for: Missing class; Unknown class; Invalid
geometry; Invalid polygon; Out-of-bounds geometry; Invalid image reference;
Incorrect coordinate frame; Mask dimension mismatch; Invalid semantic label;
Missing required keypoint; Invalid skeleton connection; Missing OCR
transcription; Missing required measurement units; Missing calibration
reference; Incompatible annotation schema; Conflicting annotation attributes.
Distinguish errors from configurable warnings. Do not automatically clip or
modify annotations without an explicit policy.

### 29. Annotation review lifecycle

Implement an appropriate annotation lifecycle. Potential states: Unannotated;
In progress; Proposed; Awaiting review; Reviewed; Accepted; Rejected; Needs
correction. Allow configurable review workflows. Support: Review queues;
Accepted and rejected proposals; Correction requests; Reviewer notes; Review
history; Annotation revision comparison. Prepare future multi-user
collaboration and organizational approval workflows. Full distributed
collaboration infrastructure is not mandatory during M8.

## Part VI — Interactive Annotation Studio

### 30. Professional annotation editor

Implement an integrated annotation editor using the existing image viewer and
ROI editing architecture. Do not build an unrelated standalone image editor.
Users should be able to: Create annotations; Select annotations; Move
annotations; Resize annotations; Rotate annotations; Edit vertices; Add and
remove vertices; Delete annotations; Duplicate annotations; Change annotation
classes; Modify annotation attributes; Review annotation geometry numerically.
Support appropriate: Zoom; Pan; Fit image; Pixel-level viewing; Keyboard
shortcuts; Undo and redo; Cancel operation; Multi-selection; Visibility
controls; Layer controls; Locking; Annotation labels. Preserve the existing
high-DPI and image-coordinate correctness requirements. One completed drag or
editing gesture should normally correspond to one coherent semantic
transaction rather than hundreds of revisions.

### 31. Bounding box and rotated box tools

Implement professional box annotation tools. Support: Drawing; Moving;
Resizing; Rotating; Numeric editing; Class assignment; Instance identity; Copy
and paste; Duplicate. Test: Different zoom levels; Image boundaries; Very
small boxes; Rotated fixtures; Different image dimensions; Different display
scaling factors. Clearly distinguish axis-aligned and rotated geometry.

### 32. Polygon and geometric tools

Support: Polygon creation; Polygon editing; Vertex insertion; Vertex removal;
Polygon closure; Point annotations; Lines; Polylines; Circles; Ellipses. Reuse
existing geometry validity rules. Provide appropriate: Snapping; Constraints;
Numeric editing; Invalid-geometry feedback. Do not weaken polygon validity
merely to simplify the editor. Preserve the geometry distinctions established
during M6, M6.5 and M7.

### 33. Semantic segmentation editor

Implement a professional initial pixel-mask annotation editor. Support: Brush;
Eraser; Adjustable brush size; Polygon-to-mask conversion; Flood fill; Region
fill; Class selection; Background class; Ignore regions; Mask opacity; Class
visibility; Mask overlay. Preserve underlying categorical label identities. Do
not encode annotation classes solely as display colors. Use appropriate
compact mask or label-map resources. Support efficient editing of large
images. Undo and redo should not require copying the entire full-resolution
mask for every brush movement where a more efficient representation is
practical. Evaluate: Tiled editing; Changed-region tracking; Sparse edits;
Bounded mask history. Select a maintainable initial implementation.

### 34. Instance segmentation editor

Support independently identified instances. Users must be able to: Create an
instance; Assign a class; Edit its mask; Select an instance; Duplicate an
instance; Delete an instance; Change its class; Convert geometry into an
instance mask; Inspect instance geometry. Preserve overlapping instances where
appropriate. Do not silently flatten instances into one semantic label image.
Where conversion requires overlap resolution, use an explicit configurable
policy.

### 35. Keypoint, skeleton and pose editor

Support: Named keypoint schemas; Keypoint creation; Keypoint movement;
Visibility state; Occluded keypoints; Missing keypoints; Skeleton connections;
Object orientation; Two-dimensional pose annotations. Allow extension-defined
schemas for different industrial components. For example: Four corners of a
connector; Hole centers on a machined component; Contact points; Component
orientation landmarks. Do not hardcode a human-body skeleton as the only
supported keypoint representation.

### 36. OCR annotation editor

Support: Text region annotation; Transcription; Character sequence; Reading
order where relevant; Text orientation; Review status; Difficult or unreadable
text markers. Preserve raw transcription. Do not silently normalize visually
similar characters. Allow explicit application-defined normalization policies
for evaluation. For example, O and 0 must remain distinguishable unless a
particular identifier format explicitly permits normalization.

### 37. Measurement annotation editor

Allow engineers to annotate expected geometric and physical measurements.
Support appropriate: Distance references; Nominal diameter; Nominal width;
Angle; Region area; Tolerance interval; Independently measured physical value;
Reference uncertainty; Measurement method; Reference instrument metadata. Use
M7 calibration resources where appropriate. An annotated expected physical
measurement must identify its provenance. Distinguish: Engineering
specification; Nominal design value; Human estimate; Independently measured
reference; Workflow-generated measurement. These are not interchangeable.

## Part VII — Assisted annotation

### 38. Classical vision-assisted labeling

This is a strategic OpenVision advantage. Existing classical vision workflows
should be able to generate annotation proposals. For example: Blob analysis
produces component outlines; Pattern matching produces object poses; Calipers
produce edge or feature points; Find Circle produces circle annotations;
Contour extraction produces polygons; Surface inspection produces defect
regions; Registration propagates existing annotations. Provide a general
proposal contract. Do not implement separate ad hoc conversions for every
individual node. Allow users to configure a workflow that produces annotations
for one sample or an entire dataset. Preserve: Producing workflow; Workflow
revision; Effective configuration; Resource versions; Relevant output
identities; Proposal provenance; Review status.

### 39. Deep-learning-assisted labeling

Reuse the M6.5 inference architecture. Support generating annotation proposals
from appropriate: Classification models; Object-detection models; Semantic
segmentation models; Instance segmentation models; Keypoint models; Anomaly
models; OCR models. Use actual supported inference and result contracts.
Allow: Single-sample prediction; Batch prediction; Score filtering; Class
mapping; Proposal inspection; Individual acceptance; Bulk acceptance according
to explicit policy; Rejection; Correction. Never overwrite existing trusted
annotations silently.

### 40. Interactive AI segmentation

Investigate appropriate interactive segmentation models for annotation
assistance. Potential candidates include suitably licensed models using:
Positive point prompts; Negative point prompts; Box prompts; Previous mask
prompts. Evaluate SAM-style and other maintained interactive segmentation
models. Verify: Exact model-weight license; Redistribution conditions; Model
size; Runtime requirements; ONNX compatibility or another supported backend;
Memory requirements; CPU suitability; GPU suitability; Prompt coordinate
semantics. Prefer at least one actual working interactive segmentation
integration where practical. Do not hardcode one model family into the
annotation editor. Use an extensible prompt-based annotation assistance
contract. A model should be able to produce a mask proposal that the user can
refine and approve. Do not make interactive AI segmentation mandatory for
ordinary manual annotation. If a genuine model, licensing or runtime blocker
exists, document it precisely and propose the minimum necessary deferral. Do
not claim functionality using mocked segmentation results.

### 41. Annotation propagation

Implement or demonstrate appropriate annotation propagation between related
images. Reuse: Classical registration; Pattern localization; Dynamic fixtures;
Spatial transformations. Support: Propagating boxes; Propagating polygons;
Propagating keypoints; Propagating appropriate masks; Propagating measurement
feature locations. Propagated annotations remain proposals. Record their
source and transformation. Handle: Registration failure; Insufficient matching
quality; Invalid spatial transformations; Partial visibility; Objects leaving
the image. Do not automatically treat propagated annotations as correct.

### 42. Human review of proposals

Provide professional proposal-review functionality. Support: Accepted
proposals; Rejected proposals; Modified proposals; Confidence filtering;
Proposal comparison; Review queues; Keyboard-driven annotation review; Review
statistics; Batch acceptance with explicit criteria. Preserve provenance after
correction. A corrected model proposal should not lose the fact that it
originated from a model. Prepare future active-learning integration for M8.5.

## Part VIII — Dataset format interoperability

### 43. Common annotation formats

Implement appropriate import and export support. Prioritize:

**COCO**

Image identities; Categories; Bounding boxes; Polygon segmentation; Supported
run-length encoded masks; Instance annotations; Keypoints where applicable.

**YOLO-compatible formats**

Classification; Detection; Rotated detection where supported; Segmentation;
Keypoints where supported; Explicit format-version distinctions.

**Pascal VOC**

Detection annotations; Relevant metadata; Segmentation where supported.

**Mask directory formats**

Binary masks; Semantic label maps; Instance masks where defined.

**CSV and JSON**

Classification; OCR; Measurements; Custom metadata; Evaluation labels.
Investigate additional formats such as CVAT, Label Studio or industrial
dataset conventions where useful. Do not attempt to support every possible
format during M8. Use extensible format adapters. Verify actual specifications
rather than assuming all tools use identical conventions.

### 44. Import/export round-trip correctness

Test representative round trips. Verify: Stable class mapping; Bounding box
coordinates; Pixel-center conventions; Normalized coordinates; Polygon
geometry; Mask dimensions; Instance identities; Keypoint visibility; OCR text
encoding; Missing annotations; Ignore regions; Annotation attributes. Document
unavoidable information loss in limited target formats. Preserve full
OpenVision semantics through the native dataset format. Do not silently change
annotations during export.

## Part IX — Dataset partitions and scientific integrity

### 45. Dataset partitions

Support first-class dataset partitions. Include: Training; Validation; Test;
Reference; Calibration; Development; Unassigned; Custom partitions. Support:
Manual assignment; Deterministic random splitting; Stratified splitting;
Group-aware splitting; Temporal splitting; Production-lot splitting. Record:
Splitting method; Random seed; Grouping constraints; Relevant metadata; Exact
resulting membership. Do not rely on directory names as the sole partition
definition.

### 46. Locked test datasets

Support freezing or locking evaluation partitions. The intent is to prevent
accidental use of final evaluation samples for: Model training; Threshold
selection; Parameter tuning; Reference-model preparation; Automated
optimization. A lock is an engineering governance mechanism, not a claim of
cryptographic secrecy from an authorized local user. Make unlocking an
explicit operation. Record changes and provenance. If a previously locked test
partition is used for development, mark that fact clearly. Do not silently
continue describing it as unseen independent evaluation data. Prepare M9
optimization and M8.5 training APIs to respect these partition policies.

### 47. Duplicate and near-duplicate detection

Implement exact duplicate detection using appropriate content hashes.
Investigate near-duplicate detection using: Perceptual hashes; Image
similarity; Existing learned embeddings; Metadata relationships. Support:
Duplicate groups; Near-duplicate candidates; Cross-partition duplicate
detection; Repeated images of the same physical component; Related
acquisitions; Derived augmented images. Do not automatically delete
near-duplicate images. In metrology, repeated acquisitions of the same
component may be intentional and scientifically important. Allow users to
distinguish accidental duplicates from valid repeated measurements.

### 48. Data leakage prevention

Implement checks for representative leakage cases: The same image in training
and test; Near-duplicate images across partitions; The same physical component
across partitions where inappropriate; Augmented images crossing partitions;
Derived crops from the same source crossing partitions; Reference-model
preparation using held-out test samples; Evaluation partitions reused for
threshold tuning. Provide warnings and relevant evidence. Do not claim leakage
prevention is exhaustive. Prepare extension-defined additional leakage checks.

## Part X — Dataset Quality and Bias Analysis

### 49. Dataset quality workspace

Implement a dedicated dataset quality analysis workspace. This is a mandatory
requirement derived from the independent VisA showcase. That showcase
discovered that PCB orientation correlated strongly with normal/anomalous
labels. An orientation-only rule achieved a balanced accuracy of approximately
0.85 without examining actual defects. OpenVision should help engineers
identify these problems before model training or production validation.
Support inspection of: Class distribution; Label distribution; Missing labels;
Missing annotations; Missing metadata; Image dimensions; Aspect ratios;
Brightness; Contrast; Sharpness or blur indicators; Saturation; Color
statistics; Component size; Component orientation; Component position; Defect
size; Acquisition timestamps; Camera identity; Production lots. Reuse existing
classical vision and numerical operations where appropriate. Allow users to
define custom dataset-quality feature extraction workflows.

### 50. Confounding-variable analysis

Support comparing distributions across labels and partitions. Examples:
Orientation by defect label; Brightness by outcome; Camera identity by
classification; Production lot by defect category; Image resolution by dataset
partition; Acquisition date by defect type; Background appearance by class.
Implement useful statistical summaries and association measures where
appropriate. Report: Sample counts; Missing data; Effect sizes; Relevant
uncertainty; Potential confounding indicators. Where practical, provide simple
metadata-only baseline predictors. For example: Can defect labels be predicted
from orientation, brightness or camera identity alone? Do not interpret
correlation as proof of causation. Do not claim that every discovered
association represents dataset bias. Provide reviewable evidence.

### 51. Embedding-based dataset exploration

Reuse M6.5 learned embeddings where appropriate. Support investigating:
Similar samples; Unusual samples; Potentially mislabeled samples;
Underrepresented groups; Near-duplicate candidates; Visually diverse subsets.
Provide an appropriate initial embedding exploration interface. Evaluate
suitable dimensionality-reduction methods if useful. Any PCA, UMAP or t-SNE
visualization must clearly identify its method and limitations. Do not
interpret distances in a projected visualization as exact original-space
distances. Do not require external cloud services. Large-scale vector
databases are not mandatory during M8.

### 52. Annotation quality analysis

Support checks for: Inconsistent classes; Conflicting image-level labels;
Missing required annotations; Overlapping annotations where prohibited;
Unexpected object counts; Abnormally small or large annotations; Suspicious
mask geometry; Missing keypoints; Unreviewed model proposals; Inconsistent
measurement units. Where multiple annotations exist for the same sample,
support appropriate agreement analysis. Potential metrics: Classification
agreement; Cohen's kappa where suitable; Bounding-box overlap; Mask IoU;
Keypoint distance; Measurement disagreement. Do not automatically decide which
annotator is correct.

## Part XI — Workflow and model evaluation

### 53. First-class evaluation studies

An evaluation should be a persistent, reproducible engineering resource. An
evaluation study should record: Stable study identity; Workflow identity and
revision; Dataset identity and immutable version; Selected partition; Model
versions; Calibration versions; Resource checksums; Effective configuration;
Evaluation metric definitions; Outcome mapping; Execution policy; Hardware
information; Software versions; Random seeds where applicable; Start and
completion metadata; Results; Failure information. Do not store only an
aggregate accuracy number. Preserve sufficient per-sample evidence for future
analysis.

### 54. Evaluation execution

Extend existing batch execution. Support: Dataset selection; Partition
selection; Workflow selection; Model configuration selection; Input overrides;
Parameter overrides; Calibration selection where appropriate; Progress
reporting; Cancellation; Resource limits; Execution validity; Failure
reporting; Bounded result retention. Where practical, support resuming
incomplete evaluation studies without silently mixing incompatible
configurations. Preserve reproducibility. Use exact resource identities. Do
not allow a changed model or workflow to silently continue an existing
immutable evaluation run.

### 55. Ground truth and prediction separation

This is mandatory. The workflow must not consume trusted expected labels
merely to produce the expected outcome. Ground truth may be used for:
Evaluation; Independent assertions; Comparison overlays; Annotation review;
Explicit training processes in future milestones. Ground truth must not
silently become an inspection input. Preserve distinct namespaces or contracts
for: Input data; Expected annotations; Predicted annotations; Actual outcomes;
Evaluation results. Prevent accidental leakage through ordinary evaluation
configuration.

### 56. Application-defined outcome evaluation

Extend the existing non-binary outcome architecture. Support: Binary outcomes;
Multiclass outcomes; Multiple simultaneous findings; Per-component outcomes;
Assembly-level outcomes; Unknown; Manual review; Rework; To clean; Other
custom outcomes. Distinguish: Valid business outcomes; Invalid execution;
Missing expected outcome; Cancelled execution; Timeout; Missing resource;
Unsupported capability. Do not force every application into Good versus Bad.
Support configurable acceptance-category mappings. Report exact outcome
agreement separately from mapped acceptance agreement. Define denominators
explicitly. Do not silently exclude invalid results to inflate accuracy.

### 57. Classification metrics

Implement scientifically appropriate reusable metrics. Include: Accuracy;
Balanced accuracy; Precision; Recall; Specificity; F1; Confusion matrices;
False acceptance rate; False rejection rate; Per-class metrics; Macro
averaging; Micro averaging; Weighted averaging where appropriate; Multilabel
metrics. Handle: Missing classes; Empty datasets; Zero denominators; Missing
labels; Invalid results; Abstention policies. Undefined metrics must remain
explicitly undefined rather than silently returning plausible zeros.

### 58. Detection evaluation

Implement appropriate object-detection evaluation. Support: Bounding-box IoU;
Rotated geometry overlap where supported; Class-aware matching; One-to-one
matching; Configurable matching thresholds; Missed objects; False detections;
Duplicate detections; Precision; Recall; Appropriate AP and mAP variants.
Document the exact metric definitions. Different benchmark protocols may
calculate AP differently. Do not label an arbitrary detection score as mAP.
Where standard benchmark compatibility is claimed, verify against an
independent implementation.

### 59. Segmentation evaluation

Support: Pixel accuracy; Per-class IoU; Mean IoU; Dice; Pixel precision; Pixel
recall; False-positive area; False-negative area; Instance-level matching
where appropriate; Region-level detection. Respect: Ignore regions; Missing
annotations; Model-output resolution; Source-coordinate mappings; Overlapping
instances; Class identities. Do not compare incompatible raster grids without
an explicit mapping policy. Do not silently resize categorical masks using
inappropriate interpolation. Preserve the distinction between geometric
coverage and calibrated physical area.

### 60. Anomaly evaluation

Implement appropriate anomaly-detection evaluation. Support: Image-level
AUROC; Image-level precision-recall curves; Average precision where
appropriate; Pixel-level AUROC; Pixel-level overlap; Defect-region detection;
Threshold-based false acceptance; Threshold-based false rejection; Score
distributions; Region-level metrics where correctly defined. Distinguish
image-level and pixel-level metrics. Handle datasets containing only normal or
only anomalous samples appropriately. Do not report AUROC when its required
class populations are absent. Support threshold analysis using validation
data. Do not optimize thresholds against locked final test partitions.

### 61. Keypoint, pose and OCR evaluation

Implement appropriate metrics for:

**Keypoints**

Localization error; Per-keypoint error; Visibility-aware evaluation;
Normalized distance where configured.

**Pose**

Position error; Orientation error; Appropriate angular wrapping;
Symmetry-aware evaluation where defined.

**OCR**

Exact string match; Character error rate; Word error rate where appropriate;
Edit distance; Raw recognition accuracy; Explicit normalized recognition
accuracy. Preserve raw and normalized text comparisons separately. Do not
treat application-specific normalization as improved raw OCR recognition.

### 62. Threshold analysis

Provide a professional threshold-analysis workspace. Support: Score
histograms; Normal versus defective score distributions; ROC curves;
Precision-recall curves; Threshold-dependent confusion matrices; False
acceptance versus threshold; False rejection versus threshold; Configurable
business error costs; Per-class thresholds where appropriate. Allow engineers
to explore potential operating points. Separate exploratory threshold analysis
from approved workflow changes. Provide a revision-aware operation for
applying a chosen configuration. Record the dataset partition used to select
the threshold. Full automated multi-parameter optimization remains M9.

### 63. Statistical confidence and uncertainty

Provide appropriate statistical confidence information. Support
representative: Sample counts; Proportion confidence intervals; Bootstrap
confidence intervals where appropriate; Group-aware bootstrap where relevant;
Metric uncertainty; Comparison of evaluation results; Small-sample warnings.
Document assumptions. Do not assume repeated images of the same physical
component are statistically independent. Handle grouped and correlated samples
appropriately. Do not claim statistically significant improvement merely
because one point estimate is larger. Do not claim zero production defect
escapes because no false acceptances occurred in a small dataset.

## Part XII — Measurement System Analysis

### 64. Metrology dataset architecture

Build upon M7. Support measurement-study datasets containing: Physical part
identity; Reference measurement identity; Reference value; Reference
uncertainty; Measurement units; Measurement method; Calibration version;
Calibration checksum; Camera identity; Inspection station; Operator identity
where applicable; Acquisition condition; Repeated trial identity; Timestamp;
Workflow revision; Actual measurement; Reported measurement uncertainty;
Conformity outcome. Distinguish different physical parts from repeated
acquisitions of the same part. Do not interpret ordinary between-part
variation as measurement repeatability.

### 65. Measurement error analysis

Provide appropriate: Signed measurement error; Absolute error; Mean error;
Mean absolute error; RMS error; Standard deviation; Maximum absolute error;
Measurement bias; Error distributions; Error versus reference value; Error
versus image position; Error versus component orientation; Error versus
declared part height. Preserve measurement units. Do not combine incompatible
physical dimensions. Support appropriate unit conversion. Use independently
measured physical reference values when available. Synthetic reference studies
must remain explicitly identified as synthetic.

### 66. Repeatability and reproducibility

Implement initial Measurement System Analysis capabilities. Support: Repeated
acquisition studies; Within-part variation; Between-part variation;
Repeatability; Reproducibility; Operator effects; Camera effects; Station
effects. Implement appropriate Gauge R&R methodology. Evaluate crossed
ANOVA-based Gauge R&R for suitable balanced studies. Support nested or
unbalanced study designs only where the implementation and statistical
assumptions are justified. Otherwise reject unsupported study designs with a
clear diagnostic. Report relevant: Variance components; Repeatability
contribution; Reproducibility contribution; Part-to-part contribution; Total
measurement-system variation; Percentage study variation; Percentage tolerance
where available; Relevant uncertainty and assumptions. Do not claim compliance
with AIAG, ISO or another formal methodology unless the exact requirements
have been implemented and verified.

### 67. Bias, linearity and stability studies

Implement appropriate initial support for: Measurement bias; Bias across
reference values; Measurement linearity; Measurement stability over time;
Drift indicators; Reference comparison. Provide useful: Scatter plots;
Residual plots; Histograms; Time-series plots; Summary tables. Distinguish
observed measurement variability from declared uncertainty. Do not silently
replace uncertainty estimates with observed standard deviations. Full
production SPC monitoring remains M16.

### 68. Conformity evaluation studies

Reuse the M7 conformity rules. Evaluate measurement systems against: Nominal
dimensions; Tolerance limits; Measurement uncertainty; Configurable guard
bands; Explicit decision rules. Preserve outcomes such as: Conforming;
Nonconforming; Indeterminate; Invalid. Analyze: False acceptance; False
rejection; Indeterminate decisions; Measurement-system limitations. Do not
claim that a particular decision rule is universally appropriate. The engineer
must explicitly choose the applicable decision policy.

### 69. Prepare the deferred physical validation

Create actual study templates for M7 criteria 93 and 94. Include: Calibration
validation study; Physical width and diameter measurement study; Repeatability
study; Part-height compensation study; Camera displacement study; Measurement
uncertainty comparison. Verify the analysis tools with synthetic datasets
having independently known statistical properties. Use real calibration images
where suitable for reprojection studies. Do not claim the physical validation
deferrals are completed without actual independently measured physical data.

## Part XIII — Robustness and augmentation experiments

### 70. Extensible image transformations

Implement an appropriate reusable transformation architecture for dataset
experiments. Support representative: Translation; Rotation; Scaling; Cropping;
Padding; Perspective transformations; Brightness changes; Contrast changes;
Noise; Blur; Compression artifacts; Partial occlusion; Color changes where
appropriate. Reuse existing OpenVision image-processing and spatial
operations. Make transformations deterministic when configured with a seed.
Record transformation parameters. Do not unnecessarily duplicate full datasets
when derived samples can be represented reproducibly.

### 71. Annotation-aware transformations

Transform associated annotations correctly. Verify: Bounding boxes; Rotated
boxes; Polygons; Masks; Keypoints; Visibility states; Text regions; Poses;
Ignore regions. Define behavior for: Partially cropped objects; Completely
cropped objects; Occluded keypoints; Invalid transformed geometry; Unsupported
transformations. Do not silently retain annotations that no longer correspond
to visible objects. Physical measurement annotations require particular care.
An artificial image transformation must not silently imply a real physical
change or a valid new camera calibration.

### 72. Robustness testing workspace

Allow engineers to evaluate workflows under controlled variations. Examples:
Increasing rotation; Increasing noise; Decreasing contrast; Different
translations; Different blur levels; Different occlusion ratios; Different
image resolutions. Provide: Parameter sweeps; Reproducible experiment
definitions; Evaluation metrics; Failure breakdowns; Representative failed
images; Robustness curves; Performance measurements. Distinguish: Original
real images; Derived transformed images; Independent acquisitions. Do not
inflate independent sample counts using augmented derivatives. This
infrastructure should later support M9 automatic parameter optimization.

### 73. Training augmentation foundations

Prepare reusable augmentation specifications for M8.5. Support: Transformation
ordering; Random parameter ranges; Probabilities; Seeds; Annotation
transformations; Task compatibility; Physical plausibility constraints. Do not
implement full neural-network training during M8. Do not assume every
augmentation is suitable for every task. For example: Horizontal flipping may
invalidate OCR text; Rotation may change the meaning of directional labels;
Cropping may remove required assembly components; Color changes may invalidate
color-inspection ground truth. Preserve application-specific constraints.

## Part XIV — Evaluation comparison and reports

### 74. Evaluation results browser

Provide a professional results workspace. Users should be able to inspect:
Aggregate metrics; Per-class metrics; Per-sample results; False acceptances;
False rejections; Invalid executions; Unknown outcomes; Manual-review
outcomes; Failed measurements; Incorrect detections; Missed defects;
Prediction overlays; Ground-truth overlays. Selecting a confusion-matrix cell
should allow reviewing the corresponding samples where appropriate. Selecting
a measurement outlier should allow inspecting its image, annotations, workflow
results and relevant diagnostics. Do not make aggregate metrics disconnected
from underlying evidence.

### 75. Workflow and model comparison

Support comparing evaluation studies using: Different workflow revisions;
Different parameter configurations; Different model versions; Different
calibration versions; Different inspection strategies; Different inference
backends. Where comparisons are intended to measure improvement, use
compatible evaluation datasets and metric definitions. Report differences in:
Accuracy; False acceptance; False rejection; Invalid execution; Measurement
errors; Segmentation quality; Detection quality; Latency; Memory. Use paired
comparisons where appropriate. Warn when studies are not directly comparable.
Do not silently compare metrics computed on different sample populations.

### 76. Validation gates

Implement initial configurable evaluation acceptance criteria. Examples:
Minimum defect recall; Maximum false acceptance rate; Maximum false rejection
rate; Maximum invalid execution rate; Minimum segmentation IoU; Maximum
measurement bias; Maximum measurement uncertainty; Maximum median latency;
Maximum percentile latency. Support: Pass; Fail; Insufficient evidence; Not
applicable. Record exact threshold definitions. Preserve the underlying
evidence. Passing an evaluation gate does not automatically constitute
production approval. Full deployment governance remains M16.

### 77. Validation reports

Generate reproducible human-readable and machine-readable reports. Include:
Inspection objective; Dataset version; Selected partitions; Annotation schema;
Workflow revision; Model versions; Calibration versions; Evaluation
configuration; Statistical methodology; Results; Failure cases; Confidence
intervals; Performance; Known limitations; Validation-gate outcomes. Support
appropriate exports: JSON; CSV; Markdown; HTML or another suitable report
format. Evaluate PDF export using an appropriate maintained mechanism where
practical. Do not introduce a large unrelated report-design subsystem.
Preserve extensible reporting interfaces for future production traceability.

## Part XV — M8.5 training foundations

### 78. Training dataset contracts

Prepare a coherent training dataset contract. A training backend should be
able to consume: Exact dataset identity and version; Training partition;
Validation partition; Locked test partition reference; Annotation schema;
Class mapping; Input resources; Annotation resources; Preprocessing
specification; Augmentation specification; Provenance; Resource checksums.
Distinguish: Dataset preparation; Dataset export; Training execution; Model
evaluation; Model deployment. Do not implement an entire training framework in
M8.

### 79. Training dataset exports

Verify representative exports for future: Classification training; Object
detection; Rotated detection; Semantic segmentation; Instance segmentation;
Keypoint detection; OCR; Anomaly detection. For anomaly training, support
explicit normal-reference subsets. Preserve abnormal samples for appropriate
validation and evaluation. Do not require all anomaly methods to use identical
dataset layouts. Use backend-specific adapters where appropriate.

### 80. Active-learning foundations

Prepare interfaces for future active learning. Support storing:
Model-generated proposals; Prediction scores; Uncertainty indicators;
Embeddings; Review status; Difficulty; Novelty indicators; Selection
provenance. Enable future selection of: Uncertain samples; Diverse samples;
Hard negatives; Misclassified samples; Underrepresented conditions. Do not
implement automatic retraining during M8. Do not automatically replace
production models. M8.5 will introduce the actual training and active-learning
orchestration.

## Part XVI — Extensibility and AI-native architecture

### 81. Dataset and annotation extension SDK

Extend the public SDK to support appropriate contributions for: Dataset import
formats; Dataset export formats; Storage providers; Metadata types; Annotation
types; Annotation validators; Annotation editors; Annotation proposal
providers; Dataset quality analyzers; Evaluation metrics; Robustness
transformations; Measurement-study analyzers; Report generators; Relevant
frontend inspectors. Built-in functionality should use the same public
contribution contracts where practical. Do not require modifying the central
engine to add a new dataset format, metric or annotation type.

### 82. Independent extension proof

Create a meaningful independent extension proof. Demonstrate contributions
such as: A custom dataset metadata field; A custom annotation type or
attribute schema; A custom annotation validator; A custom evaluation metric; A
custom dataset-quality analyzer. Use public SDK contracts. Verify:
Registration; Discovery; Persistence; CLI access; MCP access; Desktop
presentation where applicable. Distinguish static registration from dynamic
extension loading. Full dynamic extension loading remains M11.

### 83. Shared semantic application services

All significant dataset, annotation and evaluation operations must use shared
application services. Do not implement essential capabilities exclusively in
the frontend. Use common services for: Dataset creation; Dataset import;
Dataset versioning; Dataset queries; Annotation editing; Proposal generation;
Annotation review; Partition management; Evaluation configuration; Evaluation
execution; Metric calculation; Study persistence. Preserve revision-aware
edits and atomic transactions. Support undo and redo for appropriate editing
operations. Ensure destructive operations are explicit and recoverable
according to documented policies.

### 84. CLI capabilities

Extend the CLI using existing conventions. Provide appropriate capabilities
for: Dataset discovery; Dataset creation; Dataset import; Dataset inspection;
Dataset queries; Dataset versioning; Dataset export; Annotation import;
Annotation export; Annotation validation; Partition creation; Duplicate
detection; Dataset quality analysis; Proposal generation; Evaluation
execution; Evaluation inspection; Evaluation comparison; Measurement studies;
Robustness experiments; Validation reports. Discover and follow actual
existing command conventions. Preserve structured JSON output. Avoid printing
large annotation resources or image buffers by default. Maintain useful exit
codes and structured diagnostics.

### 85. MCP and external AI agents

Expose significant engineering capabilities through MCP. An external agent
should be able to: Discover datasets; Inspect dataset schemas; Inspect dataset
versions; Query samples; Retrieve bounded image previews; Inspect annotations;
Inspect annotation schemas; Create annotation proposals; Modify annotations
through revision-aware operations; Validate annotations; Inspect partition
membership; Detect dataset leakage; Run quality analyses; Configure evaluation
studies; Run evaluations; Retrieve aggregate metrics; Retrieve relevant failed
samples; Inspect prediction and ground-truth differences; Analyze measurement
studies; Run controlled robustness experiments; Compare workflow versions;
Generate validation reports. Respect existing permission and resource
boundaries. Do not transmit entire datasets to agents. Use: Pagination;
Filters; Compact projections; Structured summaries; Resource references;
Bounded image previews; Selective annotation retrieval. Prepare the future
M9.5 embedded engineering assistant. Do not implement the embedded LLM
assistant during M8.

### 86. AI-agent security and data privacy

Treat imported datasets, annotations, metadata and OCR text as untrusted data.
Do not allow data content to issue privileged commands. Respect: Filesystem
boundaries; Network permissions; Explicit resource access; External service
authorization; Credential security; Dataset confidentiality; Resource budgets.
Do not automatically upload industrial images to external AI services. Remote
annotation assistance must require explicit configuration and permission. An
agent must not silently overwrite trusted annotations or unlock evaluation
partitions.

## Part XVII — Real-world showcase

### 87. Extend the existing independent showcase

Build on: "examples/real-world-showcase/" Preserve historical: Dataset
baselines; Workflow versions; Original predictions; Original metrics; Original
screenshots; Original benchmarks. Do not overwrite original results. Create
versioned M8 evaluation studies. Use real, appropriately licensed datasets.
Prefer the existing VisA resources where suitable. Verify dataset and model
licenses. Do not commit unnecessarily large datasets into Git.

### 88. Demonstration A — Professional annotation workflow

Create a real industrial annotation example. The demonstration should: Import
industrial images; Create a dataset version; Define annotation classes;
Annotate components manually; Generate classical vision proposals; Generate AI
proposals where supported; Review and correct proposals; Validate annotations;
Create training and validation partitions; Export a reproducible training
dataset. Use actual annotation resources. Verify through appropriate desktop
CI, CLI and MCP operations.

### 89. Demonstration B — PCB dataset bias analysis

Reproduce the independent showcase orientation finding. Use the actual
recorded dataset subset or an appropriately reproduced equivalent. Analyze:
Orientation by label; Class distributions; Relevant acquisition conditions;
Orientation-only baseline; Classical inspection results; AI-only results;
Hybrid inspection results. Provide orientation-stratified evaluation. Use
appropriate sample counts and confidence information. Preserve the original
independent showcase evidence. Do not tune against the original held-out
evaluation partition.

### 90. Demonstration C — Classical versus AI versus hybrid validation

Evaluate the existing comparable inspection workflows using M8's new
evaluation system. Use: The same dataset version; Compatible evaluation
partitions; Explicit metric definitions; Comparable operating conditions.
Report: Classification metrics; Anomaly metrics; Segmentation metrics; False
acceptance; False rejection; Invalid execution; Latency; Memory; Failure
cases. Do not assume hybrid inspection must always outperform the
alternatives. Show actual results.

### 91. Demonstration D — Measurement System Analysis

Create a deterministic measurement-study example. Use synthetic data with
independently known: Part-to-part variation; Repeatability variation;
Reproducibility variation; Bias; Reference dimensions; Measurement
uncertainty. Verify the implemented statistical analysis against independent
calculations or trusted reference software. Include a study using M7 workflow
measurement records. Clearly distinguish synthetic statistical verification
from real physical measurement-system capability. Prepare the deferred M7
physical validation study templates.

### 92. Demonstration E — Robustness validation

Use a real industrial dataset. Evaluate an existing workflow under controlled:
Rotation; Translation; Brightness changes; Blur; Noise; Occlusion. Transform
appropriate annotations consistently. Report actual performance degradation
and failure conditions. Preserve original and derived sample identities. Show
which workflow operations become unreliable under different conditions.

### 93. Demonstration F — Annotation-to-training preparation

Create a complete training-ready dataset example. Demonstrate: Dataset import;
Annotation; Proposal review; Schema validation; Duplicate detection;
Group-aware splitting; Locked test partition; Training dataset export; Exact
dataset-version references. Include representative classification, detection
and segmentation exports. Do not perform full model training. The exported
dataset should provide a verified starting point for M8.5.

## Part XVIII — Numerical verification and performance

### 94. Independent metric verification

Verify statistical and evaluation metrics independently. Use: Hand-calculated
cases; Deterministic numerical fixtures; Published reference examples where
appropriate; Independent maintained implementations where practical. Verify:
Classification metrics; Multiclass confusion matrices; Detection matching; AP
and mAP; Segmentation metrics; AUROC; Precision-recall calculations; OCR edit
distance; Measurement errors; Confidence intervals; Gauge R&R; Variance
components. Do not calculate expected results using the same implementation
under test. Document numerical tolerances. Test degenerate and undefined
cases.

### 95. Annotation correctness verification

Test: Annotation creation; Annotation editing; Annotation deletion; Undo and
redo; Revision conflicts; Resource persistence; Coordinate transformations;
High-DPI behavior; Polygon validity; Mask edits; Overlapping instances; Class
changes; Annotation round trips; Large-image editing; Missing resources;
Invalid schemas. Verify that annotations saved and reopened retain their
actual semantic meaning. Do not validate only the presence of graphical
elements.

### 96. Dataset scalability benchmarks

Create representative scalability benchmarks. Include practical workloads such
as: 1,000 samples; 10,000 samples; 100,000 sample metadata records; Larger
workloads where justified and feasible. Distinguish actual image collections
from synthetic metadata-only scale tests. Measure: Dataset import; Index
creation; Dataset opening; Metadata queries; Filtering; Sorting; Thumbnail
generation; Thumbnail retrieval; Sample navigation; Annotation loading;
Annotation editing; Dataset version creation; Duplicate detection; Dataset
export. Record: Median latency; Relevant percentile latency; Throughput; Peak
memory; Cache size; Storage overhead. Do not require storing enormous
duplicate image collections merely to benchmark metadata scalability.

### 97. Evaluation and annotation benchmarks

Measure representative: Batch evaluation; Metric calculation; Result indexing;
Result filtering; Confusion-matrix construction; Per-sample result retrieval;
Robustness experiment execution; Mask editing; Mask serialization; Polygon
editing; Proposal generation; Model inference during assisted annotation. Use
image sizes including: 640 × 480; 1920 × 1200; 4096 × 3000. Measure actual
frontend and application-service overhead where possible. Verify memory
remains bounded during large dataset browsing and batch evaluation. Do not
block the user interface unnecessarily during expensive operations. Preserve
the M9 optimization roadmap.

### 98. Cross-platform verification

Preserve existing CI configurations. Verify: Core-only builds; OpenCV-enabled
builds; ONNX-enabled builds; Combined OpenCV and ONNX builds; Calibration
functionality; Dataset functionality without AI dependencies; Assisted
annotation with applicable optional capabilities. Verify Windows, Linux and
macOS according to actual supported configurations. Preserve documented ONNX
runtime restrictions. Do not re-enable a runtime configuration known to
produce incorrect numerical results. Add appropriate CI tests for: Dataset
import; Dataset versioning; Annotation editing; Format round trips;
Evaluation; Measurement studies; CLI; MCP; Desktop application behavior.
Respect the restriction against locally driving the desktop application. Use
CI graphical infrastructure for built-application tests. Distinguish:
Component testing; Headless execution; Desktop compilation; Actual graphical
interaction; Actual accelerated inference.

### 99. Mandatory desktop E2E scenarios

Add representative CI graphical scenarios covering:

**Dataset management**

Import images; Browse samples; Filter samples; Edit metadata; Create a dataset
version; Reopen the dataset.

**Annotation**

Create bounding boxes; Create polygons; Edit geometry; Edit a mask; Assign a
class; Undo and redo; Save and reopen annotations.

**Assisted annotation**

Generate an actual proposal; Inspect the proposal; Correct it; Accept or
reject it.

**Evaluation**

Select a dataset partition; Execute an evaluation; Inspect aggregate metrics;
Select a failed sample; Inspect predicted and expected annotations.

**Measurement studies**

Open a study; Inspect measurement records; Inspect relevant statistics and
plots. Use actual built-application interaction in CI. Do not replace E2E
evidence with mocked frontend screenshots. Verify actual semantic results.

### 100. MCP verification

Use an actual MCP client. Verify: Dataset discovery; Paginated dataset
queries; Sample inspection; Annotation schema discovery; Annotation editing;
Revision conflict handling; Proposal generation; Partition management; Dataset
quality analysis; Evaluation execution; Evaluation result retrieval;
Measurement-study inspection; Report generation; Permission enforcement;
Bounded resource retrieval. Do not require a paid external LLM for
deterministic protocol tests.

## Part XIX — M8 mandatory acceptance checklist

## Part XX — Scope control and future compatibility

### 102. Preserve M8.5 scope

M8 must prepare the foundations for model training. Do not implement the full
training platform. The following primarily belong to M8.5: Neural-network
training; Fine-tuning; Training-worker orchestration; Training experiment
tracking; Checkpoint management; Training architecture selection; Full
anomaly-model training; Active-learning orchestration; Training hyperparameter
optimization; Model export workflows; Training-job scheduling; Remote GPU
training. Small development-time model preparation scripts may be appropriate
for annotation assistance or verification. Do not silently expand M8 into
M8.5.

### 103. Preserve M9 scope

M8 must provide reliable evaluation and robustness infrastructure. M9 will use
this infrastructure for: Automatic parameter optimization; Grid search; Random
search; Bayesian optimization; Evolutionary search; Multi-objective
optimization; Pareto analysis; Latency optimization; Memory optimization;
Parallel workflow execution; Efficient resource planning. Do not implement a
comprehensive optimization engine during M8. Provide appropriate reusable
evaluation APIs and experiment contracts.

### 104. Preserve M9.5 scope

M8 should expose dataset, annotation and evaluation capabilities
programmatically. M9.5 will introduce the embedded multimodal AI engineering
assistant. Prepare the assistant to: Inspect datasets; Discover data quality
problems; Propose annotations; Review evaluation failures; Analyze false
acceptances; Diagnose measurement variability; Suggest controlled experiments;
Compare model versions; Explain statistical results. Do not introduce
mandatory LLM dependencies. Do not embed an LLM provider in ordinary dataset
execution.

### 105. Preserve later milestones

Maintain compatibility with: M10 standalone runtime; M11 dynamic extensions
and reusable libraries; M12 cameras and acquisition; M13 PLC and robot
communication; M14 recipes; M15 operator HMI; M16 production deployment and
traceability; M17 advanced hardware acceleration; M18 3D vision. In
particular, prepare future dataset ingestion from production inspection
systems. Do not require the entire annotation and scientific evaluation
environment to be distributed with the standalone production runtime.

## Part XXI — Documentation, verification and Git

### 106. Documentation requirements

Create or update appropriate documentation for: M8 specification; Dataset
architecture; Dataset storage; Dataset versioning; Dataset import and export;
Dataset Studio; Annotation architecture; Annotation schemas; Interactive
annotation tools; Semantic segmentation editing; Instance segmentation
editing; Classical assisted annotation; AI-assisted annotation; Annotation
review; Interoperability formats; Dataset partitioning; Leakage detection;
Dataset quality analysis; Bias and confounding analysis; Evaluation metrics;
Evaluation studies; Threshold analysis; Statistical confidence; Measurement
System Analysis; Gauge R&R; Physical validation protocol; Robustness
experiments; Training dataset preparation; Extension SDK; CLI; MCP; Benchmark
results; Relevant ADRs; Acceptance review; Roadmap; Handoff; Product vision.
Adapt paths to established repository conventions. Avoid conflicting
authoritative documents. Document important architecture and statistical
decisions.

### 107. Final regression verification

Before declaring M8 complete, run the required complete verification suite.
Include: Formatting; Clippy; Core-only Rust tests; OpenCV-enabled tests;
ONNX-enabled tests; Combined OpenCV and ONNX tests; Calibration tests; Dataset
tests; Annotation tests; Import/export tests; Independent numerical metric
tests; Statistical reference tests; Measurement System Analysis tests;
Resource ownership tests; Data integrity tests; Permission and security tests;
Frontend type checking; Frontend tests; Frontend builds; Deterministic code
generation; Generated bindings; Existing example suites; New M8 example
suites; Real-world showcase regression; MCP protocol tests; Relevant
performance benchmarks; Actual desktop E2E through CI. Do not locally automate
the desktop application. Verify final required CI on the actual final branch
head. Do not rely on older successful commits. Do not weaken tests or remove
meaningful verification to obtain green CI.

### 108. Independent showcase agent coordination

Where the independent showcase agent is available, coordinate
application-level verification. Request independent exercises involving:
Dataset import; Dataset versioning; Annotation; Proposal review; Dataset
quality analysis; PCB orientation bias analysis; Evaluation metrics;
Measurement studies; Robustness experiments; Training dataset export. Do not
modify the independent agent's worktree or branch. Do not claim independent
verification that has not occurred. Preserve the distinction between developer
verification and independent application-engineering assessment. Record new
defects and usability findings. Address genuine correctness issues before
final milestone acceptance.

### 109. Final M8 report

Provide an evidence-based final milestone report containing: Implemented
architecture; Dataset resource capabilities; Immutable versioning behavior;
Import and export formats; Supported metadata types; Supported annotation
types; Annotation editor capabilities; Mask editing capabilities; Assisted
annotation capabilities; Actual interactive segmentation model verification;
Annotation proposal provenance; Dataset partitioning capabilities; Leakage
detection capabilities; Dataset quality analysis; Dataset bias findings;
Supported evaluation metrics; Independent metric verification; Statistical
confidence methodology; Measurement System Analysis capabilities; Gauge R&R
verification; Deferred physical validation protocol status; Robustness testing
capabilities; Training dataset exports; Extension contribution verification;
CLI verification; MCP verification; Desktop verification; Dataset scalability
benchmarks; Annotation performance benchmarks; Evaluation performance
benchmarks; Peak memory results; Real-world demonstration results; Independent
showcase findings; Rust test counts; Frontend test counts; Desktop E2E
results; Final CI results; Acceptance checklist status; Exact remaining
limitations; Proposed deferrals requiring approval; Recommended M8.5 starting
architecture. Do not claim that statistical verification on synthetic studies
establishes physical production accuracy. Do not claim that dataset review
alone establishes production readiness.

### 110. Git and working instructions

Continue autonomously through M8. Do not stop to ask permission for routine
engineering decisions. Commit and push coherent changes regularly. Verify
remote HEAD after each push. Maintain the draft pull request. Keep:
Specification; Roadmap; Handoff; Acceptance checklist; ADRs; Benchmark
documentation; PR description. Current. Do not commit: Secrets; Credentials;
Private industrial images; Unlicensed datasets; Unlicensed model weights;
Unnecessary large data archives; Native development caches; Temporary
evaluation logs; Unnecessary generated artifacts. Do not push directly to
main. Do not force-push. Do not delete branches without authorization. Do not
merge the M8 pull request without explicit authorization. Avoid repeatedly
cancelling nearly completed CI runs unnecessarily. Do not install substantial
system-wide dependencies without applicable authorization. If a genuine
external blocker exists, document it and continue independent work where
practical. Do not fabricate results. Do not silently waive acceptance
criteria. Do not begin M8.5 without separate authorization. Only stop for: A
genuine blocker requiring user intervention; A significant architectural
decision requiring explicit approval; A required deferral requiring explicit
approval; The final M8 milestone acceptance review.

### 111. Begin

Start by: Verifying final M7 CI; Recording the two approved
physical-validation deferrals; Completing the authorized PR #8 merge;
Synchronizing with main; Creating the dedicated M8 feature branch; Opening a
draft M8 pull request; Reviewing existing dataset, resource, annotation,
geometry and evaluation capabilities; Reviewing the independent showcase
findings; Writing the authoritative M8 specification; Establishing baseline
tests and performance measurements; Designing immutable dataset versions;
Establishing first-class sample and annotation contracts; Implementing dataset
import, export and indexing; Building the professional Dataset Studio;
Building the interactive Annotation Studio; Implementing classical and
AI-assisted annotation; Establishing dataset partitions and leakage
prevention; Implementing dataset quality and bias analysis; Implementing
scientific workflow and model evaluation; Implementing Measurement System
Analysis; Implementing robustness experiments; Preparing M8.5 training dataset
contracts; Completing real-world demonstrations; Performing complete final
verification. The objective is to establish OpenVision as a comprehensive,
scientifically grounded industrial vision engineering environment. OpenVision
must not merely execute an inspection workflow. It must enable engineers to
understand their data, create trustworthy annotations, evaluate inspection
reliability, identify misleading results, measure uncertainty and produce
reproducible evidence that an inspection system meets its intended
requirements. Begin now with the authorized M7 completion procedure, then
continue directly into M8.

## Mandatory acceptance criteria (§101, verbatim)

**Architecture and datasets**

1. Existing OpenVision workflows remain compatible.
2. Dataset operations use shared application services.
3. Dataset identity is stable.
4. Dataset versions are immutable when frozen.
5. Sample identities are stable.
6. Samples support multiple associated resources.
7. Typed metadata is supported.
8. Custom metadata schemas are supported.
9. Dataset provenance is preserved.
10. Dataset resource integrity is verifiable.
11. Exact resource versions are recorded.
12. Dataset versions reuse unchanged resources efficiently.
13. Missing resources produce structured diagnostics.
14. Changed external resources cannot silently alter frozen datasets.
15. Dataset storage and indexing architecture is documented.

**Import, export and browsing**

16. Image-file import works.
17. Directory import works.
18. Native dataset import and export work.
19. Metadata import works.
20. Import preview and diagnostics exist.
21. Duplicate import handling exists.
22. Large datasets use lazy resource loading.
23. Dataset thumbnails use bounded caching.
24. Dataset grid or table browsing works.
25. Typed dataset filtering works.
26. Sorting and grouping work.
27. Sample metadata editing works.
28. Bulk metadata operations work.
29. Dataset version comparison works.
30. Dataset scalability is benchmarked.

**Annotation architecture**

31. First-class annotation identities exist.
32. Annotation schemas are versioned.
33. Annotation class identities are stable.
34. Human annotations and predictions are distinct.
35. Annotation provenance is preserved.
36. Annotation review states exist.
37. Classification annotations work.
38. Multi-label annotations work.
39. Bounding boxes work.
40. Rotated bounding boxes work.
41. Polygon annotations work.
42. Line and polyline annotations work.
43. Circle and ellipse annotations work.
44. Keypoint and skeleton annotations work.
45. OCR annotations work.
46. Semantic segmentation annotations work.
47. Instance segmentation annotations work.
48. Anomaly and ignore-region annotations work.
49. Measurement annotations work.
50. Calibration references can be associated with annotations.

**Annotation Studio**

51. Interactive annotation creation works.
52. Interactive geometry editing works.
53. Annotation class editing works.
54. Annotation selection and visibility work.
55. Annotation undo and redo work.
56. Numeric geometry editing works.
57. Mask brush and eraser work.
58. Appropriate region-fill operations work.
59. Independent overlapping instance masks are preserved.
60. Annotation persistence is verified.
61. Annotation coordinate mappings are correct.
62. Annotation validation produces useful diagnostics.
63. Large-image annotation behavior is measured.
64. Built-application annotation E2E is verified through CI.
65. Extension-defined annotation contributions are demonstrated.

**Assisted annotation and interoperability**

66. Classical vision annotation proposals work.
67. Deep-learning annotation proposals work.
68. Proposal provenance is preserved.
69. Proposal review and correction work.
70. Batch proposal generation works.
71. Interactive AI segmentation is implemented and verified, or its exact genuine external blocker is disclosed.
72. Registration-based annotation propagation is demonstrated.
73. COCO interoperability is verified.
74. Representative YOLO interoperability is verified.
75. Representative Pascal VOC interoperability is verified.
76. Mask-directory interoperability is verified.
77. Format limitations and information loss are explicit.
78. Representative annotation round trips preserve supported semantics.

**Dataset quality and partitions**

79. Deterministic dataset splitting exists.
80. Stratified splitting exists.
81. Group-aware splitting exists.
82. Locked test partitions exist.
83. Exact duplicate detection exists.
84. Near-duplicate candidate detection exists.
85. Cross-partition leakage checks exist.
86. Dataset quality statistics exist.
87. Confounding-variable analysis exists.
88. The VisA PCB orientation finding is demonstrated in the new analysis infrastructure.
89. Annotation quality analysis exists.
90. Embedding-based dataset exploration is demonstrated.

**Scientific evaluation**

91. Persistent reproducible evaluation studies exist.
92. Ground truth remains separate from predictions.
93. Non-binary outcome evaluation works.
94. Classification metrics are independently verified.
95. Detection metrics are independently verified.
96. Segmentation metrics are independently verified.
97. Anomaly metrics are independently verified.
98. Keypoint, pose and OCR evaluation is supported.
99. Threshold analysis works.
100. Statistical confidence information is provided.
101. Evaluation results can be inspected per sample.
102. Evaluation studies can be compared.
103. Configurable validation gates work.
104. Reproducible evaluation reports can be exported.

**Measurement analysis and robustness**

105. Measurement-study resources exist.
106. Physical reference provenance and uncertainty are supported.
107. Measurement error and bias analysis work.
108. Repeatability and reproducibility analysis are verified.
109. Representative Gauge R&R analysis is independently verified.
110. Conformity evaluation studies work.
111. Deferred M7 physical validation protocols and study templates exist.
112. Reproducible annotation-aware robustness transformations work.
113. Robustness evaluation is demonstrated on real images.

**Training foundations and final verification**

114. Reproducible training dataset exports exist.
115. Training contracts preserve immutable dataset versions and partitions.
116. Independent extension contributions use public contracts.
117. CLI and actual MCP protocol verification pass.
118. Real-world demonstrations and representative benchmarks are documented.
119. Final regression tests and required CI pass on the actual final commit.
120. The acceptance review, roadmap, handoff, documentation and remote branch are current.

## Design direction (implementer's)

Decisions: [ADR 0066](../adr/0066-dataset-storage-and-versions.md),
[ADR 0067](../adr/0067-annotations-are-values.md),
[ADR 0068](../adr/0068-evaluation-studies.md).

| Crate | Holds | Depends on |
| --- | --- | --- |
| `ov-core::data` | the public contract: samples, annotations, schemas, metadata fields, and what an extension contributes (formats, rules, analyzers, metrics, reports) | — |
| `ov-metrics` | metrics and statistics as pure functions | — |
| `ov-data` | the dataset service: storage, versions, index, queries, edits with undo, import and export, partitions, quality, proposals | `ov-core`, `ov-engine`, `ov-metrics` |
| `ov-eval` | the evaluation service: studies, metrics over a dataset, thresholds, measurement studies, robustness, gates, reports | `ov-data`, `ov-metrics`, `ov-engine`, `ov-session` |

The desktop, `ov data` / `ov eval` and the MCP tools are three faces of the
two services. The engine and `ov-session` learn nothing about datasets.

- **A dataset is a folder** with a small main file, content-addressed objects,
  an append-only journal of the working draft, and a disposable index.
- **Geometry of an annotation is a value of a registered type**, drawn,
  created and dragged through the overlay contract of its type. A new
  geometric annotation type is a registered type; nothing else changes.
- **Masks** are binary, one per region or instance, run-length encoded.
- **Proposals come from workflows**: whatever a workflow publishes of a type
  with an overlay can become annotations. Interactive segmentation is a node
  found by its signature (image and prompts in, mask out).
- **Ground truth is never an input of an evaluated workflow**: the service
  offers no way to connect it.
- `*.ovdata.json` (M5) stays readable and usable; a dataset imports it.
- **Not in M8**: training (M8.5), optimisation (M9), an embedded assistant
  (M9.5), dynamic loading (M11), cameras (M12).
