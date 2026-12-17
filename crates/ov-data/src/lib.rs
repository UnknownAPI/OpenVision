//! The headless dataset service (ADR 0066, ADR 0067).
//!
//! A [`Dataset`] is a folder with images, samples, annotations and frozen
//! versions. Its draft is changed by [`DataEdit`]s; what is shown, checked,
//! exported or evaluated is a [`Snapshot`] of the draft or of a version.
//! The command line, agents and the desktop use the same functions.

mod agreement;
mod check;
mod convert;
mod duplicates;
mod edit;
mod explore;
mod export;
mod features;
mod files;
mod formats;
mod import;
mod interface;
mod manifest;
mod numbered;
mod partition;
mod propose;
mod quality;
mod query;
mod run;
mod runs;
mod snapshot;
mod store;
mod training;
mod transform;
mod version;

pub use agreement::{
    AgreementReport, AgreementRequest, Annotator, Disagreement, LabelAgreement, ObjectAgreement,
    landmarks_of, overlap,
};
pub use check::{CheckReport, CheckRequest, FindingCount, MAX_FINDINGS};
pub use convert::{
    ConversionProblem, Converted, OutputRule, PixelMeaning, Target, ValueRule, unit_factor,
};
pub use duplicates::{
    DuplicateGroup, DuplicateReport, DuplicateRequest, LeakageReport, LeakageRequest, Looks,
    Nearness, Tie,
};
pub use edit::{
    AnnotationChange, ClassMigration, DataEdit, IMAGE_FRAME, LANDMARKS, MaskOperation,
    NewAnnotation, Selection,
};
pub use explore::{
    Distant, Doubtful, ExploreReport, ExploreRequest, MAX_EXPLORED, MapPoint, VectorDistance,
    VectorSource, Vectors,
};
pub use export::{EXPORT_FILE, ExportRequest, Exported};
pub use features::{IMAGE_VALUES, ImageFeatures, parallel};
pub use files::{FolderStore, Result, digest, error, now, pretty, read, read_json, replace};
pub use formats::coco::{ResultFile, coco_results};
pub use import::{
    Duplicate, Duplicates, FolderFiles, GroupRule, IMAGE_EXTENSIONS, ImportReport, ImportRequest,
    decode_image, suggest_format,
};
pub use interface::{InterfaceInput, InterfaceOutput, InterfaceVariable, WorkflowInterface};
pub use manifest::{
    Author, EntryKind, Header, ImportRecord, LockChange, MAIN_FILE, MainFile, Partition,
    PartitionRole, PartitionUse, Purpose, SavedView, SplitRecord, StorageChoice, VersionRecord,
};
pub use numbered::Numbered;
pub use partition::{Share, SplitMethod, SplitReport, SplitRequest, UseReport};
pub use propose::{
    AssistRequest, Carrier, Existing, PropagateRequest, Proposal, ProposeRequest, SampleProblem,
    Suggestion,
};
pub use quality::{
    Association, AssociationReport, AssociationRequest, ClassCount, Distribution,
    DistributionRequest, Predicted, QualityReport, Variable, VariableReport,
};
pub use query::{
    AnnotationFilter, AnnotationRow, Condition, GroupCount, MAX_PAGE, Page, PageRequest, Query,
    Row, Sort, Status, ValueTest, is_below,
};
pub use run::{
    ConstantSetting, InputSource, PreparedWorkflow, Prompts, RunHost, SampleRun, WorkflowSetup,
    WorkflowSource, resource_link, usual_input,
};
pub use runs::{MAX_SAMPLE_RUNS, OutputTally, SampleRunResult, SampleRuns, SampleRunsRequest};
pub use snapshot::{Reader, Snapshot, Watch, unwatched};
pub use store::{Applied, Dataset, NewDataset, SampleChange, UNDO_LIMIT, folder_of, is_dataset};
pub use training::{
    Augmentation, DataChoice, LearnedClass, Prepared, SelectedData, TRAINING_FILE, TestReference,
    TrainingContract, TrainingPart, TrainingRequest, Trust, Unmarked, WeakLabels, encode_png,
};
pub use transform::{AppliedStep, Recipe, Step, Variation, Varied, VariedAnnotations};
pub use version::{Comparison, FreezeRequest, IntegrityReport, SampleDifference};

pub use ov_core::training::TrainingTask;
use ov_core::{
    Extension, ExtensionId, ExtensionManifest, Registrar, RegistryError, SDK_VERSION, Version,
};

/// Registers what the dataset service itself contributes, the way any
/// extension does.
pub struct DataExtension;

impl Extension for DataExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("openvision.data"),
            name: "OpenVision Datasets".into(),
            version: Version::new(0, 1, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: "Checks, formats and analyses of datasets.".into(),
        }
    }

    fn register(&self, registrar: &mut Registrar) -> std::result::Result<(), RegistryError> {
        for contribution in check::contributions()
            .into_iter()
            .chain(formats::contributions())
            .chain(transform::contributions())
        {
            registrar.register_data(contribution);
        }
        Ok(())
    }
}

#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod workflow_tests;
