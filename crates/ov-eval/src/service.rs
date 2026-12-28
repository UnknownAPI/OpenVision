//! Everything that can be asked of datasets and studies, as one table of
//! operations. The command line, MCP and the desktop all use it, so each
//! of them can do exactly what the others can, with the same names.
//!
//! An operation is a [`Request`]: JSON with `op` and its own fields. Its
//! answer is JSON as well, of the type [`Answers`] gives it; pictures are
//! not part of it (see [`Desk::pixels`] and [`Desk::thumbnail`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

use ov_core::data::{
    Analysis, DataContributionDescription, DataError, Parameters, ResourceLink, Sample, SampleId,
    Shapes,
};
use ov_core::{Image, Registry};
use ov_data::{
    AgreementReport, AgreementRequest, AlikeRequest, Applied, AssistRequest, AssociationReport,
    AssociationRequest, Author, CheckReport, CheckRequest, Comparison, DataEdit, Dataset,
    DistributionRequest, DuplicateReport, DuplicateRequest, ExploreReport, ExploreRequest,
    ExportRequest, Exported, FreezeRequest, Header, ImportReport, ImportRequest, IntegrityReport,
    LeakageReport, LeakageRequest, MAIN_FILE, NewDataset, Page, PageRequest, Prepared,
    PreparedWorkflow, PropagateRequest, Proposal, ProposeRequest, Purpose, QualityReport, Query,
    Result, RunHost, SampleChange, Snapshot, SplitReport, SplitRequest, StorageChoice, Suggestion,
    TrainingRequest, UseReport, Variable, VersionRecord, Watch, WorkflowInterface, WorkflowSetup,
    WorkflowSource, error, folder_of, is_dataset, replace, resource_link,
};
use ov_tasks::{Long, tracked};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::browse::ResultFilter;
use crate::carried::{Carried, CarryRequest};
use crate::compare::{CompareRequest, StudyComparison, compare};
use crate::{
    ChooseRequest, DrawRequest, Drawing, MeasurementAnalysis, MeasurementReport,
    MeasurementRequest, MeasurementTable, ReportRequest, ResultDetail, ResultPage, ResultRequest,
    SampleInputs, Study, StudyDefinition, StudyRecord, StudySummary, ThresholdAnalysis,
    ThresholdChoice, ThresholdRequest, analyse_measurements, thresholds, write_report,
};

/// What an operation does beside answering.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Needs {
    /// Nothing: no file but the dataset's cache changes.
    Read,
    /// It runs a workflow and changes no data.
    Run,
    /// It changes the dataset or writes files.
    Write,
}

/// What is known of a dataset without reading its samples.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Serialize)]
pub struct Overview {
    pub id: String,
    /// The folder.
    pub path: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub revision: u64,
    /// Whether the draft has changes no version has.
    pub changed: bool,
    /// The version the draft began from.
    pub base_version: Option<String>,
    /// What undo and redo would do.
    pub undo: Option<String>,
    pub redo: Option<String>,
    /// What is shown: a version, or the draft.
    pub version: Option<String>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub samples: u64,
    pub header: Header,
    pub versions: Vec<VersionRecord>,
    /// What can be grouped, filtered and analysed by.
    pub variables: Vec<Variable>,
    /// What opening found and repaired.
    pub notices: Vec<String>,
}

/// A dataset found in a folder.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "data/"))]
#[derive(Clone, Debug, Serialize)]
pub struct DatasetEntry {
    pub path: String,
    /// `None` when it cannot be read; `problem` says why.
    pub name: Option<String>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub samples: u64,
    pub versions: u32,
    pub problem: Option<String>,
}

/// A workflow to run, and what it gets.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowUse {
    pub path: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<WorkflowSetup>", optional))]
    pub setup: WorkflowSetup,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Serialize)]
pub struct Imported {
    pub report: ImportReport,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub revision: u64,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Serialize)]
pub struct Proposed {
    /// `edit` is the change to apply; `None` once it has been applied.
    pub proposal: Proposal,
    pub applied: Option<Applied>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Serialize)]
pub struct Divided {
    pub report: SplitReport,
    pub applied: Option<Applied>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Serialize)]
pub struct StudyList {
    /// The latest first.
    pub studies: Vec<StudyRecord>,
    pub broken: Vec<BrokenRecord>,
}

/// A study that cannot be read.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Serialize)]
pub struct BrokenRecord {
    pub id: String,
    pub problem: String,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Serialize)]
pub struct StudyView {
    pub record: StudyRecord,
    /// `None` until it is complete.
    pub summary: Option<StudySummary>,
    pub choices: Vec<ThresholdChoice>,
    /// By metric: which results keep it from being perfect. Only for numbers of
    /// which that can be said exactly.
    pub behind: BTreeMap<String, ResultFilter>,
}

impl StudyView {
    pub fn new(
        record: StudyRecord,
        summary: Option<StudySummary>,
        choices: Vec<ThresholdChoice>,
    ) -> Self {
        let behind = summary
            .iter()
            .flat_map(|s| &s.levels)
            .flat_map(|l| &l.metrics)
            .filter_map(|m| Some((m.id.clone(), ResultFilter::behind(&m.id)?)))
            .collect();
        Self {
            record,
            summary,
            choices,
            behind,
        }
    }
}

/// A report of a study.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WriteReport {
    pub study: String,
    /// `openvision.report.html`, `.markdown`, `.csv`, `.json` or an
    /// extension's.
    pub format: String,
    /// The file to write; the text is the answer when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub to: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub overwrite: bool,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
    pub limitations: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
    pub conclusion: String,
    /// Measurement analyses of the study to include.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<MeasurementRequest>>", optional))]
    pub measurements: Vec<MeasurementRequest>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<CompareRequest>>", optional))]
    pub comparisons: Vec<CompareRequest>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Serialize)]
pub struct WrittenReport {
    /// The extension of its files.
    pub extension: String,
    pub path: Option<String>,
    pub text: Option<String>,
}

/// The table: name, variant, fields, answer, an example and what it does.
/// Everything that lists operations is made from it.
#[macro_export]
#[doc(hidden)]
macro_rules! operations {
    (in $folder:tt; $($(#[$meta:meta])* $name:ident $variant:ident $body:tt -> $answer:ty, $example:literal, $about:literal;)*) => {
        /// What can be asked of a dataset.
        #[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = $folder))]
        #[derive(Clone, Debug, Serialize, Deserialize)]
        #[serde(tag = "op", rename_all = "snake_case")]
        #[allow(clippy::large_enum_variant)]
        pub enum Request { $($(#[$meta])* $variant $body,)* }

        /// The answer of each operation, by its name.
        #[cfg(feature = "ts")]
        #[derive(ts_rs::TS)]
        #[ts(export, export_to = $folder)]
        #[allow(dead_code)]
        pub struct Answers { $(pub $name: $answer,)* }

        /// The same for the compiler, so that the table is right.
        #[allow(non_camel_case_types, dead_code)]
        mod answers {
            use super::*;
            $(pub type $name = $answer;)*
        }

        /// Every operation: its name, what it does and an example.
        pub const OPERATIONS: &[$crate::service::Operation] = &[$($crate::service::Operation {
            name: stringify!($name), about: $about, example: $example,
        },)*];

        impl Request {
            pub fn name(&self) -> &'static str {
                match self { $(Self::$variant { .. } => stringify!($name),)* }
            }
        }
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Operation {
    pub name: &'static str,
    pub about: &'static str,
    /// A request, as JSON text.
    pub example: &'static str,
}

operations! {
    in "data/";
    create Create {
        name: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
        description: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
        license: String,
        /// An object store an extension registered, instead of the folder.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        storage: Option<StorageChoice>,
    } -> Overview, r#"{"op": "create", "name": "Housings"}"#,
        "Makes a dataset in an empty or new folder.";
    overview Overview {} -> Overview, r#"{"op": "overview"}"#,
        "Classes, metadata fields, partitions, versions, saved views and the state of the draft.";
    page Page(PageRequest) -> Page,
        r#"{"op": "page", "query": {"condition": {"is": "partition", "partition": "test"}}, "limit": 20}"#,
        "Samples a query finds, a page at a time, sorted and grouped; annotations without their geometry.";
    sample Sample { sample: SampleId } -> Sample, r#"{"op": "sample", "sample": "s000001"}"#,
        "One sample with its images, metadata and complete annotations.";
    draw Draw(DrawRequest) -> Drawing, r#"{"op": "draw", "of": "sample", "sample": "s000001"}"#,
        "How annotations are drawn over their image: shapes, handles and colours.";
    history History { sample: SampleId } -> Vec<SampleChange>, r#"{"op": "history", "sample": "s000001"}"#,
        "Every recorded change of a sample: when, by whom, and the sample afterwards.";
    edit Edit {
        edit: DataEdit,
        /// The revision it was made for; refused if the draft has moved on.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional, type = "number"))]
        expected_revision: Option<u64>,
    } -> Applied,
        r#"{"op": "edit", "edit": {"edit": "label", "samples": ["s000001"], "class": "good", "present": true}, "expected_revision": 3}"#,
        "Changes the draft: classes, fields, partitions, samples, annotations, reviews. One change or a `batch`; all of it or nothing.";
    undo Undo {} -> Applied, r#"{"op": "undo"}"#, "Takes the last change of the draft back.";
    redo Redo {} -> Applied, r#"{"op": "redo"}"#, "Carries out again what undo took back.";
    check Check(CheckRequest) -> CheckReport, r#"{"op": "check"}"#,
        "Checks samples and annotations with the registered rules.";
    preview_import PreviewImport(ImportRequest) -> ImportReport,
        r#"{"op": "preview_import", "source": "pictures"}"#,
        "Reads a folder or file as an import would and says what it would bring; changes nothing.";
    import Import(ImportRequest) -> Imported,
        r#"{"op": "import", "source": "coco", "format": "openvision.format.coco"}"#,
        "Adds samples and annotations of a folder of images or a dataset in another format.";
    export Export(ExportRequest) -> Exported,
        r#"{"op": "export", "format": "openvision.format.coco", "target": "out", "version": "v0001"}"#,
        "Writes samples as files of another format, with a list of what that format cannot hold.";
    freeze Freeze(FreezeRequest) -> VersionRecord, r#"{"op": "freeze", "message": "first labels"}"#,
        "Makes the draft a version, which never changes again.";
    verify Verify {} -> IntegrityReport, r#"{"op": "verify"}"#,
        "Checks every file of a version against its checksum.";
    compare_versions CompareVersions {
        /// `None`: the draft.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        from: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        to: Option<String>,
    } -> Comparison, r#"{"op": "compare_versions", "from": "v0001"}"#,
        "What changed from one version to another, or to the draft.";
    restart Restart {
        version: String,
        /// Give up the changes no version has.
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        discard: bool,
    } -> Overview, r#"{"op": "restart", "version": "v0001"}"#,
        "Begins the draft again from a version. Only a person can.";
    branch Branch { version: String, target: String, name: String } -> Overview,
        r#"{"op": "branch", "version": "v0001", "target": "housings-b", "name": "Housings B"}"#,
        "Makes a version the beginning of a new dataset.";
    manage_images ManageImages {} -> u64, r#"{"op": "manage_images"}"#,
        "Copies linked images into the dataset; answers how many.";
    preview_split PreviewSplit(SplitRequest) -> Divided,
        r#"{"op": "preview_split", "shares": [{"partition": "train", "share": 0.8}, {"partition": "test", "share": 0.2}], "method": {"method": "random", "seed": 1}}"#,
        "How a division into partitions would turn out.";
    split Split(SplitRequest) -> Divided,
        r#"{"op": "split", "shares": [{"partition": "train", "share": 0.8}, {"partition": "test", "share": 0.2}], "method": {"method": "stratified", "seed": 1, "by": ["label"]}}"#,
        "Divides samples into partitions, keeping groups together, and records how.";
    may_use MayUse {
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<Query>", optional))]
        query: Query,
        purpose: Purpose,
    } -> UseReport, r#"{"op": "may_use", "purpose": "tuning"}"#,
        "Whether samples may serve a purpose: refused for locked partitions and anything that tunes.";
    duplicates Duplicates(DuplicateRequest) -> DuplicateReport, r#"{"op": "duplicates", "near": {}}"#,
        "Samples with the same or, with `near`, nearly the same image. Nothing is removed.";
    leakage Leakage(LeakageRequest) -> LeakageReport, r#"{"op": "leakage", "near": {}}"#,
        "Ways in which data of one partition is known to another. Finding none proves nothing.";
    quality Quality(DistributionRequest) -> QualityReport, r#"{"op": "quality"}"#,
        "Distributions of metadata, labels and image values, and what is missing.";
    associations Associations(AssociationRequest) -> AssociationReport,
        r#"{"op": "associations", "target": "label"}"#,
        "What goes together with a label or partition and could be mistaken for it; no proof of a cause.";
    agreement Agreement(AgreementRequest) -> AgreementReport,
        r#"{"op": "agreement", "first": {"author": "Ada"}, "second": {"author": "Ben"}}"#,
        "Where two annotators agree; it does not say who is right.";
    explore Explore {
        request: ExploreRequest,
        /// For vectors of a workflow's output.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        workflow: Option<WorkflowUse>,
    } -> ExploreReport,
        r#"{"op": "explore", "request": {"similar_to": "s000001"}}"#,
        "Similar, unusual, doubtful and diverse samples, and a map of all of them.";
    analyze Analyze {
        analyzer: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<Parameters>", optional))]
        parameters: Parameters,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<Query>", optional))]
        query: Query,
    } -> Analysis, r#"{"op": "analyze", "analyzer": "example.analysis.tool_wear"}"#,
        "Runs an analyzer an extension registered.";
    workflow Workflow { path: String } -> WorkflowInterface,
        r#"{"op": "workflow", "path": "find.ovwf.json"}"#,
        "What a workflow takes and gives, and what its inputs usually get: to set it up.";
    resource Resource { path: String } -> ResourceLink,
        r#"{"op": "resource", "path": "bench.ovcalib.json"}"#,
        "Names a file exactly, with its type and checksum: to say which calibration an image or a measurement used.";
    propose Propose {
        workflow: WorkflowUse,
        request: ProposeRequest,
        /// Store the proposals; they are never ground truth by themselves.
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        apply: bool,
    } -> Proposed,
        r#"{"op": "propose", "workflow": {"path": "find.ovwf.json"}, "request": {"rules": [{"output": "blobs", "becomes": {"as": "annotations", "class": "scratch"}}]}, "apply": true}"#,
        "Runs a workflow on samples and makes proposals of its results.";
    assist Assist { workflow: WorkflowUse, request: AssistRequest } -> Suggestion,
        r#"{"op": "assist", "workflow": {"path": "segment.ovwf.json"}, "request": {"sample": "s000001", "prompts": {"positive": [[40.0, 30.0]]}, "rules": [{"output": "mask", "becomes": {"as": "annotations", "class": "scratch"}}]}}"#,
        "Runs a workflow on one image with points or a box someone gave.";
    propagate Propagate {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        workflow: Option<WorkflowUse>,
        request: PropagateRequest,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        apply: bool,
    } -> Proposed,
        r#"{"op": "propagate", "request": {"from": "s000001", "to": {}, "carrier": {"by": "matrix", "matrix": [1, 0, 5, 0, 1, 0, 0, 0, 1]}}, "apply": true}"#,
        "Carries annotations of one sample to others by a transform.";
    propose_alike ProposeAlike {
        /// For vectors of a workflow's output.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        workflow: Option<WorkflowUse>,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<AlikeRequest>", optional))]
        request: AlikeRequest,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        apply: bool,
    } -> Proposed,
        r#"{"op": "propose_alike", "request": {"neighbours": 5}, "apply": true}"#,
        "Proposes for samples without a label the one most of the labelled samples that look most like them have.";
    carry Carry(CarryRequest) -> Carried,
        r#"{"op": "carry", "sample": "s000001", "class": "scratch", "shape": {"type": "std.rectangle", "value": {"center": {"x": 40, "y": 30, "frame": "image"}, "width": 20, "height": 10}}, "from": {"name": "load.image", "picture": {"width": 640, "height": 480, "frame": "image", "to_frame": {"a": 1, "b": 0, "c": 0, "d": 1, "tx": 0, "ty": 0}, "to_source": {"a": 1, "b": 0, "c": 0, "d": 1, "tx": 0, "ty": 0}, "source": 1}}, "assume": "same_pixels", "apply": true}"#,
        "Puts a shape drawn on another picture on a sample, as a proposal. Pictures nothing relates need an assumption, which is written down with it.";
    prepare_training PrepareTraining(TrainingRequest) -> Prepared,
        r#"{"op": "prepare_training", "task": "detection", "version": "v0001", "target": "training-data", "training": {"condition": {"is": "partition", "partition": "train"}}}"#,
        "Writes data a training program reads, with a contract that says what it is. Trains nothing.";
    studies Studies {} -> StudyList, r#"{"op": "studies"}"#, "The evaluation studies of the dataset.";
    study Study { study: String } -> StudyView, r#"{"op": "study", "study": "e0001"}"#,
        "A study: what was asked, of which data, with what, and its results.";
    create_study CreateStudy {
        definition: StudyDefinition,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        run: bool,
    } -> StudyView,
        r#"{"op": "create_study", "definition": {"name": "Find scratches", "version": "v0001", "predictions": {"from": "workflow", "path": "find.ovwf.json", "outputs": [{"output": "blobs", "becomes": {"as": "annotations", "class": "scratch"}}]}}, "run": true}"#,
        "Writes a study down: a version, a workflow or file of predictions, conditions, metrics and criteria.";
    run_study RunStudy { study: String } -> StudyView, r#"{"op": "run_study", "study": "e0001"}"#,
        "Runs a study, or goes on with one that was stopped.";
    delete_study DeleteStudy { study: String } -> StudyList,
        r#"{"op": "delete_study", "study": "e0001"}"#,
        "Deletes a study and its results for good. Only a person can.";
    results Results {
        study: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<ResultRequest>", optional))]
        request: ResultRequest,
    } -> ResultPage,
        r#"{"op": "results", "study": "e0001", "request": {"filters": [{"is": "wrong_label"}]}}"#,
        "Samples of a study by what came out: wrong, missed, invented, failed.";
    result Result {
        study: String,
        sample: SampleId,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
        level: u32,
    } -> ResultDetail, r#"{"op": "result", "study": "e0001", "sample": "s000001"}"#,
        "One sample of a study: what is known, what was found, and how they were matched.";
    sample_inputs SampleInputs {
        sample: SampleId,
        /// What its workflow got for the sample; absent: only the image.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        study: Option<String>,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
        level: u32,
    } -> SampleInputs, r#"{"op": "sample_inputs", "study": "e0001", "sample": "s000001"}"#,
        "What to run or debug the workflow with to see one sample in it, and what is not as the study had it. Runs nothing.";
    compare_studies CompareStudies(CompareRequest) -> StudyComparison,
        r#"{"op": "compare_studies", "first": "e0001", "second": "e0002"}"#,
        "Two studies on the samples both have, with what else differs between them.";
    thresholds Thresholds { study: String, request: ThresholdRequest } -> ThresholdAnalysis,
        r#"{"op": "thresholds", "study": "e0001", "request": {"subject": {"on": "score"}}}"#,
        "What every threshold would mean. Refused for partitions kept for a final test.";
    choose_threshold ChooseThreshold { study: String, request: ChooseRequest } -> ThresholdChoice,
        r#"{"op": "choose_threshold", "study": "e0001", "request": {"subject": {"on": "score"}, "threshold": 0.5, "reason": "no defect missed"}}"#,
        "Writes a threshold down with its reason; the answer has the patch for the workflow.";
    measurements Measurements { study: String, request: MeasurementRequest } -> MeasurementReport,
        r#"{"op": "measurements", "study": "e0001", "request": {"class": "width", "quantity": "width"}}"#,
        "Bias, repeatability, gauge study, linearity and stability of a study's measurements.";
    analyze_measurements AnalyzeMeasurements {
        /// A table: `part`, `measured` and, where known, `operator`,
        /// `trial`, `reference`, `time` and conditions.
        csv: String,
        quantity: String,
        unit: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<MeasurementAnalysis>", optional))]
        analysis: MeasurementAnalysis,
    } -> MeasurementReport,
        r#"{"op": "analyze_measurements", "csv": "part,measured\na,1.0\na,1.1\nb,2.0\nb,2.1\n", "quantity": "width", "unit": "mm"}"#,
        "The same analyses of readings taken elsewhere.";
    report Report(WriteReport) -> WrittenReport,
        r#"{"op": "report", "study": "e0001", "format": "openvision.report.markdown"}"#,
        "A report of a study in any registered format.";
    contributions Contributions {} -> Vec<DataContributionDescription>, r#"{"op": "contributions"}"#,
        "Formats, rules, analyzers, metrics, transformations and reports, extensions' included.";
}

/// What a path in a request is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathUse {
    Read,
    Write,
}

impl Request {
    /// What it does beside answering.
    pub fn needs(&self) -> Needs {
        match self {
            Self::Overview {}
            | Self::Page(_)
            | Self::Sample { .. }
            | Self::Draw(_)
            | Self::Workflow { .. }
            | Self::History { .. }
            | Self::Check(_)
            | Self::PreviewImport(_)
            | Self::Verify {}
            | Self::CompareVersions { .. }
            | Self::PreviewSplit(_)
            | Self::MayUse { .. }
            | Self::Duplicates(_)
            | Self::Leakage(_)
            | Self::Quality(_)
            | Self::Associations(_)
            | Self::Agreement(_)
            | Self::Explore { workflow: None, .. }
            | Self::Analyze { .. }
            | Self::Studies {}
            | Self::Study { .. }
            | Self::Results { .. }
            | Self::Result { .. }
            | Self::SampleInputs { .. }
            | Self::CompareStudies(_)
            | Self::Thresholds { .. }
            | Self::Measurements { .. }
            | Self::AnalyzeMeasurements { .. }
            | Self::Report(WriteReport { to: None, .. })
            | Self::Propagate {
                workflow: None,
                apply: false,
                ..
            }
            | Self::ProposeAlike {
                workflow: None,
                apply: false,
                ..
            }
            | Self::Carry(CarryRequest { apply: false, .. })
            | Self::Resource { .. }
            | Self::Contributions {} => Needs::Read,
            Self::Explore { .. }
            | Self::Propose { apply: false, .. }
            | Self::Propagate { apply: false, .. }
            | Self::ProposeAlike { apply: false, .. }
            | Self::Assist { .. } => Needs::Run,
            Self::Create { .. }
            | Self::Edit { .. }
            | Self::Undo {}
            | Self::Redo {}
            | Self::Import(_)
            | Self::Export(_)
            | Self::Freeze(_)
            | Self::Restart { .. }
            | Self::Branch { .. }
            | Self::ManageImages {}
            | Self::Split(_)
            | Self::Propose { .. }
            | Self::Propagate { .. }
            | Self::ProposeAlike { .. }
            | Self::Carry(_)
            | Self::PrepareTraining(_)
            | Self::CreateStudy { .. }
            | Self::RunStudy { .. }
            | Self::DeleteStudy { .. }
            | Self::ChooseThreshold { .. }
            | Self::Report(_) => Needs::Write,
        }
    }

    /// Every path it names, so that a host can resolve and confine them.
    pub fn paths(&mut self) -> Vec<(PathUse, &mut String)> {
        use crate::definition::Predictions;
        match self {
            Self::PreviewImport(r) | Self::Import(r) => vec![(PathUse::Read, &mut r.source)],
            Self::Export(r) => vec![(PathUse::Write, &mut r.target)],
            Self::PrepareTraining(r) => {
                let mut all = vec![(PathUse::Write, &mut r.target)];
                all.extend(r.preprocessing.as_mut().map(|p| (PathUse::Read, p)));
                all
            }
            Self::Workflow { path } | Self::Resource { path } => vec![(PathUse::Read, path)],
            Self::Branch { target, .. } => vec![(PathUse::Write, target)],
            Self::Propose { workflow, .. } | Self::Assist { workflow, .. } => {
                vec![(PathUse::Read, &mut workflow.path)]
            }
            Self::Propagate { workflow, .. }
            | Self::ProposeAlike { workflow, .. }
            | Self::Explore { workflow, .. } => workflow
                .iter_mut()
                .map(|w| (PathUse::Read, &mut w.path))
                .collect(),
            Self::CreateStudy { definition, .. } => match &mut definition.predictions {
                Predictions::Workflow { path, .. } | Predictions::File { path } => {
                    vec![(PathUse::Read, path)]
                }
            },
            Self::Report(r) => r.to.iter_mut().map(|p| (PathUse::Write, p)).collect(),
            _ => Vec::new(),
        }
    }
}

type Shared = Arc<RwLock<Dataset>>;

/// The open datasets of a program, and the operations on them.
pub struct Desk {
    registry: Arc<Registry>,
    /// What runs may use.
    host: RunHost,
    /// Folders linked images must lie in; empty: anywhere.
    roots: Vec<PathBuf>,
    open: Mutex<BTreeMap<PathBuf, Shared>>,
    /// Assistants as they were last used, with their models and what those
    /// keep of an image; the last used one is the last.
    assistants: Mutex<Vec<(WorkflowUse, Arc<PreparedWorkflow>)>>,
}

/// How many assistants stay ready.
const ASSISTANTS: usize = 2;

fn read(dataset: &Shared) -> RwLockReadGuard<'_, Dataset> {
    dataset.read().unwrap_or_else(PoisonError::into_inner)
}

fn write(dataset: &Shared) -> RwLockWriteGuard<'_, Dataset> {
    dataset.write().unwrap_or_else(PoisonError::into_inner)
}

fn to_json<T: Serialize>(value: &T) -> Result<Value> {
    serde_json::to_value(value).map_err(|e| DataError::new("internal", e.to_string()))
}

fn person(by: &Author, what: &str) -> Result<()> {
    if by.agent {
        return error("person-required", format!("only a person {what}"));
    }
    Ok(())
}

/// An operation others should see: how far it is, and that they can stop it.
fn long<'a>(kind: &'static str, title: String, by: &'a Author, result: Value) -> Long<'a> {
    Long {
        kind,
        title,
        by,
        backend: None,
        own_queue: None,
        result,
    }
}

fn study_run<'a>(study: &Study, by: &'a Author) -> Long<'a> {
    let record = study.record();
    let title = format!("Study {} {}", record.id, record.definition.name);
    long("study.run", title, by, json!({ "study": record.id }))
}

impl Desk {
    pub fn new(registry: Arc<Registry>, host: RunHost) -> Self {
        Self {
            registry,
            host,
            roots: Vec::new(),
            open: Mutex::default(),
            assistants: Mutex::default(),
        }
    }

    /// Keeps linked images of every dataset to these folders.
    pub fn confined(mut self, roots: Vec<PathBuf>) -> Self {
        self.roots = roots;
        self
    }

    pub fn registry(&self) -> &Arc<Registry> {
        &self.registry
    }

    fn key(path: &Path) -> PathBuf {
        let folder = folder_of(path);
        folder.canonicalize().unwrap_or(folder)
    }

    /// Whether this program may read a file that a dataset names.
    pub fn allows(&self, file: &Path) -> bool {
        let place = file.canonicalize().unwrap_or_default();
        self.roots.is_empty() || self.roots.iter().any(|r| place.starts_with(r))
    }

    /// What runs may use.
    pub fn host(&self) -> &RunHost {
        &self.host
    }

    /// The dataset for work that takes long: opened on its own, so that
    /// nobody waits for it. What it changes is on disk, and
    /// [`Self::dataset`] sees it there.
    pub fn separate(&self, path: &Path) -> Result<Dataset> {
        let dataset = Dataset::open(path, self.registry.clone())?;
        dataset.draft().reader().confine(&self.roots);
        Ok(dataset)
    }

    fn keep(&self, dataset: Dataset) -> Shared {
        dataset.draft().reader().confine(&self.roots);
        let key = Self::key(dataset.root());
        let shared = Arc::new(RwLock::new(dataset));
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        open.insert(key, shared.clone());
        shared
    }

    /// The dataset in a folder, as it is on disk now.
    pub fn dataset(&self, path: &Path) -> Result<Arc<RwLock<Dataset>>> {
        let found = {
            let open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
            open.get(&Self::key(path)).cloned()
        };
        let Some(shared) = found else {
            return Ok(self.keep(self.separate(path)?));
        };
        let outdated = read(&shared).outdated()?;
        if outdated {
            write(&shared).refresh()?;
        }
        Ok(shared)
    }

    /// Lets go of a dataset; nothing is lost, every change is on disk.
    pub fn close(&self, path: &Path) {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        open.remove(&Self::key(path));
        if open.is_empty() {
            // Models are large; nothing is open that could need them.
            self.ready().clear();
        }
    }

    fn ready(&self) -> MutexGuard<'_, Vec<(WorkflowUse, Arc<PreparedWorkflow>)>> {
        self.assistants
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// A workflow that is asked again and again: prepared once, and again
    /// when it or a file it names has changed.
    fn assistant(&self, named: &WorkflowUse) -> Result<Arc<PreparedWorkflow>> {
        let known = {
            let mut ready = self.ready();
            let at = ready.iter().position(|(used, _)| used == named);
            at.map(|at| ready.remove(at).1)
        };
        let prepared = match known {
            Some(prepared) if prepared.is_current() => prepared,
            _ => Arc::new(self.workflow(named)?),
        };
        let mut ready = self.ready();
        ready.push((named.clone(), prepared.clone()));
        while ready.len() > ASSISTANTS {
            ready.remove(0);
        }
        Ok(prepared)
    }

    /// A version of a dataset, or its draft.
    pub fn snapshot(&self, path: &Path, version: Option<&str>) -> Result<Snapshot> {
        let shared = self.dataset(path)?;
        let dataset = read(&shared);
        match version {
            None => Ok(dataset.draft()),
            Some(v) => dataset.version(v),
        }
    }

    /// The pixels of a sample's image.
    pub fn pixels(
        &self,
        path: &Path,
        version: Option<&str>,
        sample: &SampleId,
        role: Option<&str>,
    ) -> Result<Image> {
        let snapshot = self.snapshot(path, version)?;
        let sample = snapshot.get(sample)?;
        match sample.image(role) {
            Some(image) => snapshot.reader().pixels(image),
            None => error("invalid-image-reference", "the sample has no such image"),
        }
    }

    /// A PNG of at most `side` pixels on the longer side.
    pub fn thumbnail(
        &self,
        path: &Path,
        version: Option<&str>,
        sample: &SampleId,
        side: u32,
    ) -> Result<Vec<u8>> {
        let snapshot = self.snapshot(path, version)?;
        let sample = snapshot.get(sample)?;
        match sample.image(None) {
            Some(image) => snapshot.reader().thumbnail(image, side),
            None => error("invalid-image-reference", "the sample has no image"),
        }
    }

    /// The image a study showed the workflow: with its condition applied.
    pub fn study_pixels(
        &self,
        path: &Path,
        study: &str,
        sample: &SampleId,
        level: u32,
    ) -> Result<Image> {
        let shared = self.dataset(path)?;
        let dataset = read(&shared);
        Study::open(&dataset, study)?.image(&dataset, sample, level)
    }

    /// A study names its workflow or predictions itself, and may have been
    /// written by somebody else.
    fn may_read(&self, dataset: &Dataset, study: &Study) -> Result<()> {
        use crate::definition::Predictions;
        let (Predictions::Workflow { path, .. } | Predictions::File { path }) =
            &study.record().definition.predictions;
        if self.allows(&dataset.root().join(path)) {
            return Ok(());
        }
        error(
            "path-not-allowed",
            "the study names a file outside the folders this program may read",
        )
    }

    fn inside_only(&self, request: &ImportRequest) -> Result<()> {
        if request.outside && !self.roots.is_empty() {
            return error(
                "path-not-allowed",
                "this program imports only images inside the folder it is given",
            );
        }
        Ok(())
    }

    fn workflow(&self, named: &WorkflowUse) -> Result<PreparedWorkflow> {
        let source = WorkflowSource::load(Path::new(&named.path))?;
        PreparedWorkflow::new(&source, &named.setup, &self.registry, &self.host)
    }

    fn proposed(
        &self,
        shared: &Shared,
        revision: u64,
        mut proposal: Proposal,
        apply: bool,
        by: &Author,
    ) -> Result<Value> {
        let edit = if apply { proposal.edit.take() } else { None };
        let applied = match edit {
            // What was proposed was proposed for that state of the draft.
            Some(edit) => Some(write(shared).apply(&edit, by, Some(revision))?),
            None => None,
        };
        to_json(&Proposed { proposal, applied })
    }

    /// Carries an operation out on the dataset at `path`. Reading ones see
    /// `version`, or the draft; changes are always the draft's.
    pub fn ask(
        &self,
        path: &Path,
        version: Option<&str>,
        request: Request,
        by: &Author,
        watch: &Watch<'_>,
    ) -> Result<Value> {
        if let Request::Create {
            name,
            description,
            license,
            storage,
        } = request
        {
            let new = NewDataset {
                name,
                description,
                license,
                storage,
            };
            let shared = self.keep(Dataset::create(path, new, self.registry.clone())?);
            return to_json::<answers::create>(&overview(&read(&shared), None)?);
        }
        match &request {
            Request::Contributions {} => {
                return to_json::<answers::contributions>(&self.registry.data().describe());
            }
            Request::AnalyzeMeasurements {
                csv,
                quantity,
                unit,
                analysis,
            } => {
                let table = MeasurementTable::from_csv(csv, quantity, unit)?;
                return to_json::<answers::analyze_measurements>(&analyse_measurements(
                    table,
                    analysis,
                    &self.registry,
                )?);
            }
            _ => {}
        }
        let shared = self.dataset(path)?;
        // Long work reads a snapshot, so that the draft can be edited
        // meanwhile.
        let (snapshot, revision) = {
            let dataset = read(&shared);
            let snapshot = match version {
                None => dataset.draft(),
                Some(v) => dataset.version(v)?,
            };
            (snapshot, dataset.revision())
        };
        let shapes = Shapes::new(&self.registry);
        match request {
            Request::Create { .. }
            | Request::Contributions {}
            | Request::AnalyzeMeasurements { .. } => error("internal", "answered before"),
            Request::Overview {} => {
                to_json::<answers::overview>(&overview(&read(&shared), version)?)
            }
            Request::Page(r) => to_json::<answers::page>(&snapshot.page(&r, watch)?),
            Request::Sample { sample } => to_json::<answers::sample>(&*snapshot.get(&sample)?),
            Request::History { sample } => {
                to_json::<answers::history>(&read(&shared).history(&sample)?)
            }
            Request::Edit {
                edit,
                expected_revision,
            } => to_json::<answers::edit>(&write(&shared).apply(&edit, by, expected_revision)?),
            Request::Undo {} => to_json::<answers::undo>(&write(&shared).undo(by)?),
            Request::Redo {} => to_json::<answers::redo>(&write(&shared).redo(by)?),
            Request::Check(r) => to_json::<answers::check>(&snapshot.check(&r, shapes, watch)?),
            Request::PreviewImport(r) => {
                self.inside_only(&r)?;
                to_json::<answers::preview_import>(&read(&shared).preview_import(&r, by, watch)?)
            }
            Request::Import(r) => {
                self.inside_only(&r)?;
                let long = long(
                    "data.import",
                    format!("Import {}", r.source),
                    by,
                    Value::Null,
                );
                tracked(path, long, watch, |watch| {
                    let mut dataset = write(&shared);
                    let report = dataset.import(&r, by, watch)?;
                    to_json::<answers::import>(&Imported {
                        report,
                        revision: dataset.revision(),
                    })
                })
            }
            Request::Export(r) => {
                let long = long(
                    "data.export",
                    format!("Export to {}", r.target),
                    by,
                    Value::Null,
                );
                tracked(path, long, watch, |watch| {
                    to_json::<answers::export>(&read(&shared).export(&r, watch)?)
                })
            }
            Request::Freeze(r) => {
                to_json::<answers::freeze>(&write(&shared).freeze(&r, by, watch)?)
            }
            Request::Verify {} => to_json::<answers::verify>(&snapshot.verify(watch)?),
            Request::CompareVersions { from, to } => {
                let of = |v: &Option<String>| self.snapshot(path, v.as_deref());
                to_json::<answers::compare_versions>(&of(&from)?.compare(&of(&to)?, watch)?)
            }
            Request::Restart { version, discard } => {
                let mut dataset = write(&shared);
                dataset.restart_from(&version, discard, by)?;
                to_json::<answers::restart>(&overview(&dataset, None)?)
            }
            Request::Branch {
                version,
                target,
                name,
            } => {
                let made = read(&shared).branch(&version, Path::new(&target), &name)?;
                to_json::<answers::branch>(&overview(&made, None)?)
            }
            Request::ManageImages {} => {
                to_json::<answers::manage_images>(&write(&shared).manage_images(by, watch)?)
            }
            Request::PreviewSplit(r) => to_json::<answers::preview_split>(&Divided {
                report: read(&shared).preview_split(&r, watch)?,
                applied: None,
            }),
            Request::Split(r) => {
                let (report, applied) = write(&shared).split(&r, by, watch)?;
                to_json::<answers::split>(&Divided {
                    report,
                    applied: Some(applied),
                })
            }
            Request::MayUse { query, purpose } => {
                to_json::<answers::may_use>(&snapshot.may_use(&query, purpose, watch)?)
            }
            Request::Duplicates(r) => {
                to_json::<answers::duplicates>(&snapshot.duplicates(&r, watch)?)
            }
            Request::Leakage(r) => {
                to_json::<answers::leakage>(&snapshot.leakage(&r, shapes, watch)?)
            }
            Request::Quality(r) => {
                to_json::<answers::quality>(&snapshot.quality(&r, shapes, watch)?)
            }
            Request::Associations(r) => {
                to_json::<answers::associations>(&snapshot.associations(&r, shapes, watch)?)
            }
            Request::Agreement(r) => {
                to_json::<answers::agreement>(&snapshot.agreement(&r, shapes, watch)?)
            }
            Request::Explore { request, workflow } => {
                let workflow = workflow.map(|w| self.workflow(&w)).transpose()?;
                to_json::<answers::explore>(&snapshot.explore(
                    &request,
                    workflow.as_ref(),
                    watch,
                )?)
            }
            Request::Analyze {
                analyzer,
                parameters,
                query,
            } => to_json::<answers::analyze>(&snapshot.analyze(
                &analyzer,
                &parameters,
                &query,
                shapes,
                watch,
            )?),
            Request::Propose {
                workflow,
                request,
                apply,
            } => {
                let draft = read(&shared).draft();
                let made = draft.propose(&self.workflow(&workflow)?, &request, watch)?;
                self.proposed(&shared, revision, made, apply, by)
            }
            Request::Assist { workflow, request } => to_json::<answers::assist>(&snapshot.assist(
                self.assistant(&workflow)?.as_ref(),
                &request,
                watch,
            )?),
            Request::Propagate {
                workflow,
                request,
                apply,
            } => {
                let draft = read(&shared).draft();
                let workflow = workflow.map(|w| self.workflow(&w)).transpose()?;
                let made = draft.propagate(shapes, workflow.as_ref(), &request, watch)?;
                self.proposed(&shared, revision, made, apply, by)
            }
            Request::ProposeAlike {
                workflow,
                request,
                apply,
            } => {
                let draft = read(&shared).draft();
                let workflow = workflow.map(|w| self.workflow(&w)).transpose()?;
                let made = draft.alike(&request, workflow.as_ref(), watch)?;
                self.proposed(&shared, revision, made, apply, by)
            }
            Request::Carry(r) => {
                let draft = read(&shared).draft();
                let (carry, edit) = crate::carried::carried(&draft, shapes, &r)?;
                let applied = match edit.filter(|_| r.apply) {
                    Some(edit) => Some(write(&shared).apply(&edit, by, Some(revision))?),
                    None => None,
                };
                to_json::<answers::carry>(&Carried { carry, applied })
            }
            Request::PrepareTraining(r) => {
                let title = format!("Training data in {}", r.target);
                let long = long("data.prepare-training", title, by, Value::Null);
                tracked(path, long, watch, |watch| {
                    let made = write(&shared).prepare_training(&r, by, watch)?;
                    to_json::<answers::prepare_training>(&made)
                })
            }
            Request::Studies {} => to_json::<answers::studies>(&studies(&read(&shared))?),
            Request::Study { study } => {
                to_json::<answers::study>(&view(&Study::open(&read(&shared), &study)?)?)
            }
            Request::CreateStudy { definition, run } => {
                let dataset = self.separate(path)?;
                let here = Path::new(".");
                let mut study = Study::create(&dataset, definition, here, &self.host, by, watch)?;
                if run {
                    tracked(path, study_run(&study, by), watch, |watch| {
                        study.run(&dataset, &self.host, watch)
                    })?;
                }
                to_json::<answers::create_study>(&view(&study)?)
            }
            Request::RunStudy { study } => {
                let dataset = self.separate(path)?;
                let mut study = Study::open(&dataset, &study)?;
                self.may_read(&dataset, &study)?;
                tracked(path, study_run(&study, by), watch, |watch| {
                    study.run(&dataset, &self.host, watch)
                })?;
                to_json::<answers::run_study>(&view(&study)?)
            }
            Request::DeleteStudy { study } => {
                person(by, "deletes a study")?;
                let dataset = read(&shared);
                Study::open(&dataset, &study)?.delete()?;
                to_json::<answers::delete_study>(&studies(&dataset)?)
            }
            Request::Workflow { path } => to_json::<answers::workflow>(
                &WorkflowSource::load(Path::new(&path))?.interface(&self.registry),
            ),
            Request::Resource { path } => {
                let link = resource_link(Path::new(&path), path.clone(), &self.registry)?;
                to_json::<answers::resource>(&link)
            }
            Request::Draw(of) => to_json::<answers::draw>(&self.draw(path, version, &of)?),
            Request::Results { study, request } => {
                to_json::<answers::results>(&Study::open(&read(&shared), &study)?.page(&request)?)
            }
            Request::Result {
                study,
                sample,
                level,
            } => {
                let dataset = read(&shared);
                to_json::<answers::result>(
                    &Study::open(&dataset, &study)?.detail(&dataset, &sample, level)?,
                )
            }
            Request::SampleInputs {
                sample,
                study,
                level,
            } => {
                let inputs = match study {
                    None => crate::again::of_sample(&snapshot, &sample)?,
                    Some(study) => {
                        let dataset = read(&shared);
                        let study = Study::open(&dataset, &study)?;
                        self.may_read(&dataset, &study)?;
                        crate::again::of_study(&dataset, &study, &sample, level)?
                    }
                };
                to_json::<answers::sample_inputs>(&inputs)
            }
            Request::CompareStudies(r) => {
                to_json::<answers::compare_studies>(&compare(&read(&shared), &r, watch)?)
            }
            Request::Thresholds { study, request } => to_json::<answers::thresholds>(&thresholds(
                &Study::open(&read(&shared), &study)?,
                &request,
            )?),
            Request::ChooseThreshold { study, request } => {
                let mut dataset = write(&shared);
                let study = Study::open(&dataset, &study)?;
                to_json::<answers::choose_threshold>(&study.choose(
                    &mut dataset,
                    request,
                    by,
                    watch,
                )?)
            }
            Request::Measurements { study, request } => {
                let dataset = read(&shared);
                let study = Study::open(&dataset, &study)?;
                to_json::<answers::measurements>(
                    &study.measurement_report(&dataset, &request, watch)?,
                )
            }
            Request::Report(r) => {
                to_json::<answers::report>(&self.report(&read(&shared), r, watch)?)
            }
        }
    }

    fn report(
        &self,
        dataset: &Dataset,
        r: WriteReport,
        watch: &Watch<'_>,
    ) -> Result<WrittenReport> {
        let study = Study::open(dataset, &r.study)?;
        let request = ReportRequest {
            limitations: r.limitations,
            conclusion: r.conclusion,
            measurements: (r.measurements.iter())
                .map(|m| study.measurement_report(dataset, m, watch))
                .collect::<Result<_>>()?,
            comparisons: (r.comparisons.iter())
                .map(|c| compare(dataset, c, watch))
                .collect::<Result<_>>()?,
        };
        let document = study.report(dataset, &request)?;
        let text = write_report(&self.registry, &r.format, &document)?;
        let extension = (self.registry.data().find("report", &r.format)?)
            .report_extension()
            .unwrap_or("txt")
            .to_owned();
        if let Some(to) = &r.to {
            let file = Path::new(to);
            if file.exists() && !r.overwrite {
                return error("file-exists", format!("`{to}` exists; say `overwrite`"));
            }
            replace(file, text.as_bytes())?;
        }
        Ok(WrittenReport {
            extension,
            text: r.to.is_none().then_some(text),
            path: r.to,
        })
    }

    /// The datasets in a folder and the folders in it, `depth` deep.
    pub fn find(&self, folder: &Path, depth: u32) -> Vec<DatasetEntry> {
        let mut found = Vec::new();
        let mut waiting = vec![(folder.to_path_buf(), depth)];
        let mut seen = 0;
        while let Some((folder, depth)) = waiting.pop() {
            seen += 1;
            if seen > MAX_FOLDERS {
                break;
            }
            if is_dataset(&folder) {
                found.push(self.entry(&folder));
                continue;
            }
            let Ok(entries) = std::fs::read_dir(&folder) else {
                continue;
            };
            if depth > 0 {
                let folders = entries
                    .flatten()
                    .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                    .filter(|e| !hidden(&e.file_name().to_string_lossy()))
                    .map(|e| (e.path(), depth - 1));
                waiting.extend(folders);
            }
        }
        found.sort_by(|a, b| a.path.cmp(&b.path));
        found
    }

    fn entry(&self, folder: &Path) -> DatasetEntry {
        let path = folder.join(MAIN_FILE).to_string_lossy().into_owned();
        match self.dataset(folder) {
            Ok(shared) => {
                let dataset = read(&shared);
                let draft = dataset.draft();
                DatasetEntry {
                    path,
                    name: Some(draft.header().name.clone()),
                    samples: draft.len(),
                    versions: dataset.versions().len() as u32,
                    problem: None,
                }
            }
            Err(e) => DatasetEntry {
                path,
                name: None,
                samples: 0,
                versions: 0,
                problem: Some(e.message),
            },
        }
    }
}

/// Most folders [`Desk::find`] looks into.
const MAX_FOLDERS: usize = 10_000;

fn hidden(name: &str) -> bool {
    let left_out: BTreeSet<&str> = ["target", "node_modules"].into();
    name.starts_with('.') || left_out.contains(name)
}

fn overview(dataset: &Dataset, version: Option<&str>) -> Result<Overview> {
    let snapshot = match version {
        None => dataset.draft(),
        Some(v) => dataset.version(v)?,
    };
    let (undo, redo) = dataset.undoable();
    Ok(Overview {
        id: dataset.id().to_owned(),
        path: dataset.root().to_string_lossy().into_owned(),
        revision: dataset.revision(),
        changed: dataset.changed(),
        base_version: dataset.base_version().map(str::to_owned),
        undo: undo.map(str::to_owned),
        redo: redo.map(str::to_owned),
        version: version.map(str::to_owned),
        samples: snapshot.len(),
        variables: snapshot.variables(),
        header: snapshot.header().clone(),
        versions: dataset.versions().to_vec(),
        notices: dataset.notices.clone(),
    })
}

fn studies(dataset: &Dataset) -> Result<StudyList> {
    let (mut studies, broken) = Study::list(dataset)?;
    studies.reverse();
    let broken = broken.into_iter().map(|(id, e)| BrokenRecord {
        id,
        problem: e.message,
    });
    Ok(StudyList {
        studies,
        broken: broken.collect(),
    })
}

fn view(study: &Study) -> Result<StudyView> {
    let record = study.record().clone();
    let summary = match record.status {
        crate::StudyStatus::Completed => Some(study.summary()?),
        _ => None,
    };
    Ok(StudyView::new(record, summary, study.choices()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Plate, dataset, finder, folder, me, registry};
    use ov_data::unwatched;

    fn desk() -> Desk {
        Desk::new(registry(), RunHost::default())
    }

    fn ask(desk: &Desk, path: &Path, request: Value) -> Result<Value> {
        let request = serde_json::from_value(request).unwrap();
        unwatched(|w| desk.ask(path, None, request, &me(), w))
    }

    #[test]
    fn every_operation_has_an_example_that_can_be_read() {
        for o in OPERATIONS {
            let request: Request =
                serde_json::from_str(o.example).unwrap_or_else(|e| panic!("{}: {e}", o.name));
            assert_eq!(request.name(), o.name);
            assert_eq!(serde_json::to_value(&request).unwrap()["op"], o.name);
            assert!(o.about.ends_with('.'), "{}", o.name);
        }
    }

    #[test]
    fn an_assistant_stays_ready_until_its_file_changes() {
        let root = folder();
        let file = finder(&root, 128);
        let text = std::fs::read_to_string(&file).unwrap();
        let named = |level: i64| WorkflowUse {
            path: file.clone(),
            setup: serde_json::from_value(
                json!({"inputs": {"level": {"from": "value", "value": level}}}),
            )
            .unwrap(),
        };
        let desk = desk();
        let first = desk.assistant(&named(100)).unwrap();
        assert!(Arc::ptr_eq(&first, &desk.assistant(&named(100)).unwrap()));
        // Set up in another way it is another assistant; two stay ready.
        let other = desk.assistant(&named(120)).unwrap();
        assert!(!Arc::ptr_eq(&first, &other));
        assert!(Arc::ptr_eq(&first, &desk.assistant(&named(100)).unwrap()));
        desk.assistant(&named(140)).unwrap();
        assert!(!Arc::ptr_eq(&other, &desk.assistant(&named(120)).unwrap()));
        let before = desk.assistant(&named(120)).unwrap();
        std::fs::write(&file, text + "\n").unwrap();
        assert!(!Arc::ptr_eq(&before, &desk.assistant(&named(120)).unwrap()));
        // Nothing open needs them.
        desk.close(&root.join("none"));
        assert!(desk.ready().is_empty());
    }

    #[test]
    fn a_word_that_is_no_field_is_refused() {
        for wrong in [
            json!({"op": "page", "limt": 3}),
            json!({"op": "freeze", "message": "a", "allow": true}),
            json!({"op": "fly"}),
        ] {
            assert!(
                serde_json::from_value::<Request>(wrong.clone()).is_err(),
                "{wrong}"
            );
        }
    }

    #[test]
    fn a_dataset_is_made_evaluated_and_reported_by_requests_alone() {
        let root = folder();
        let plates = [
            Plate {
                seen: &[(10, 10, 12)],
                there: &[(10, 10, 12)],
                label: "bad",
                part: "a",
            },
            Plate {
                seen: &[],
                there: &[],
                label: "good",
                part: "b",
            },
        ];
        let path = dataset(&root, &plates).root().to_path_buf();
        let desk = desk();
        let found = desk.find(&root, 2);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].samples, found[0].versions), (2, 1));

        let edit =
            json!({"op": "edit", "edit": {"edit": "tag", "samples": ["s000001"], "add": ["seen"]}});
        let applied = ask(&desk, &path, edit).unwrap();
        // Another program adds to it; the desk sees that.
        let elsewhere = self::desk();
        let state = ask(&elsewhere, &path, json!({"op": "overview"})).unwrap();
        assert_eq!(state["revision"], applied["revision"]);
        let more = json!({"op": "edit", "edit": {"edit": "tag", "samples": ["s000002"], "add": ["seen"]},
            "expected_revision": state["revision"]});
        ask(&elsewhere, &path, more.clone()).unwrap();
        assert_eq!(
            ask(&elsewhere, &path, more).unwrap_err().code,
            "revision-conflict"
        );
        let page = json!({"op": "page", "query": {"condition": {"is": "tag", "tag": "seen"}}});
        assert_eq!(ask(&desk, &path, page).unwrap()["total"], 2);

        let definition = json!({"name": "Finder", "version": "v0001", "predictions": {
            "from": "workflow", "path": finder(&root, 100),
            "outputs": [{"output": "blobs", "becomes": {"as": "annotations", "class": "scratch"}}]}});
        let made = ask(
            &desk,
            &path,
            json!({"op": "create_study", "definition": definition}),
        )
        .unwrap();
        assert!(made["summary"].is_null());
        let study = made["record"]["id"].clone();
        let ran = ask(&desk, &path, json!({"op": "run_study", "study": study})).unwrap();
        assert_eq!(ran["record"]["status"], "completed");

        // The sample as the workflow got it, to look into it there.
        let named = finder(&root, 100);
        let workflow = root.join(&named);
        let text = std::fs::read_to_string(&workflow).unwrap();
        let mut by_name: Value = serde_json::from_str(&text).unwrap();
        by_name["inputs"]["file"] = json!({"type": "core.string"});
        std::fs::write(&workflow, by_name.to_string()).unwrap();
        let mut definition = definition;
        let image = json!({"from": "image"});
        definition["predictions"]["setup"] = json!({"inputs": {"image": image, "file": image}});
        let made = json!({"op": "create_study", "definition": definition, "run": true});
        let study = ask(&desk, &path, made).unwrap()["record"]["id"].clone();
        let asked = json!({"op": "sample_inputs", "study": study, "sample": "s000001"});
        let again = ask(&desk, &path, asked.clone()).unwrap();
        let file = again["file"].as_str().unwrap();
        assert!(Path::new(file).is_file());
        assert_eq!(again["inputs"], json!({ "file": file }));
        assert!(Path::new(again["workflow"].as_str().unwrap()).is_file());
        let differs = again["differs"].as_array().unwrap();
        assert_eq!(differs.len(), 1, "{differs:?}");
        assert!(differs[0].as_str().unwrap().contains("`image`"));
        std::fs::write(&workflow, text).unwrap();
        let differs = ask(&desk, &path, asked).unwrap()["differs"].clone();
        let changed = differs
            .as_array()
            .unwrap()
            .last()
            .unwrap()
            .as_str()
            .unwrap();
        assert!(
            changed.ends_with("was changed since the study"),
            "{differs}"
        );
        let alone = json!({"op": "sample_inputs", "sample": "s000001"});
        let alone = ask(&desk, &path, alone).unwrap();
        assert!(alone["workflow"].is_null());
        assert!(Path::new(alone["file"].as_str().unwrap()).is_file());
        let to = root.join("report.md").to_string_lossy().into_owned();
        let report = json!({"op": "report", "study": study, "format": "openvision.report.markdown", "to": to});
        assert!(ask(&desk, &path, report.clone()).unwrap()["text"].is_null());
        assert!(std::fs::read_to_string(&to).unwrap().contains("Finder"));
        assert_eq!(ask(&desk, &path, report).unwrap_err().code, "file-exists");

        let delete = serde_json::from_value(json!({"op": "delete_study", "study": study})).unwrap();
        let agent = Author {
            name: "a".into(),
            agent: true,
        };
        let refused = unwatched(|w| desk.ask(&path, None, delete, &agent, w));
        assert_eq!(refused.unwrap_err().code, "person-required");
    }

    #[test]
    fn linked_images_outside_the_folders_allowed_are_not_read() {
        let root = folder();
        let elsewhere = folder();
        std::fs::write(elsewhere.join("secret.png"), crate::testing::picture(&[])).unwrap();
        let path = root.join("set");
        let import = json!({"op": "import", "source": elsewhere.to_string_lossy(), "link": true});
        let open = desk();
        ask(&open, &path, json!({"op": "create", "name": "Linked"})).unwrap();
        ask(&open, &path, import).unwrap();
        let first = SampleId::numbered(1);
        assert!(open.thumbnail(&path, None, &first, 64).is_ok());
        let kept = desk().confined(vec![root.canonicalize().unwrap()]);
        let refused = kept.thumbnail(&path, None, &first, 64).unwrap_err();
        assert_eq!(refused.code, "path-not-allowed");
        assert!(kept.pixels(&path, None, &first, None).is_err());
    }
}
