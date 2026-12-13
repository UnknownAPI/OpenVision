//! A node with an effect, and the thing it acts on.
//!
//! [`Journal`] is an in-memory list of entries: harmless, and enough to
//! show what a node that writes somewhere has to do. The host provides the
//! journal as a resource of the run; the node asks for it by type, opens a
//! session on it when it first executes in a run, and closes that session
//! when the run ends, however it ends.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ov_core::{
    Capabilities, ExecContext, InputDefinition, Node, NodeDefinition, NodeError, NodeFactory,
    NodeTypeId, OutputDefinition, PortId, Registrar, core_types,
};

#[derive(Default)]
struct State {
    entries: Vec<String>,
    open: usize,
    opened: usize,
}

/// Where `example.journal.append` writes. A host that wants workflows to
/// be able to use the node puts one into the resources of a run.
#[derive(Default)]
pub struct Journal {
    state: Mutex<State>,
}

impl Journal {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // A panic while the lock was held cannot leave the list in a state
        // that is unsafe to read.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Everything written so far, in order.
    pub fn entries(&self) -> Vec<String> {
        self.state().entries.clone()
    }

    /// Sessions that have been opened and not closed. Zero between runs.
    pub fn open_sessions(&self) -> usize {
        self.state().open
    }

    /// How many sessions have been opened in total.
    pub fn sessions_opened(&self) -> usize {
        self.state().opened
    }

    fn open(&self) {
        let mut state = self.state();
        state.open += 1;
        state.opened += 1;
    }

    fn close(&self) {
        let mut state = self.state();
        state.open = state.open.saturating_sub(1);
    }

    fn append(&self, entry: &str) -> usize {
        let mut state = self.state();
        state.entries.push(entry.to_owned());
        state.entries.len()
    }
}

/// Holds a session on the journal from its first execution in a run until
/// the run ends.
#[derive(Default)]
struct Append {
    session: Option<Arc<Journal>>,
}

impl Node for Append {
    fn execute(&mut self, ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
        let journal = match &self.session {
            Some(journal) => Arc::clone(journal),
            None => {
                // No journal in this run: an input/output failure, which a
                // workflow may handle with a `try`.
                let journal = ctx.resource::<Journal>()?;
                journal.open();
                self.session = Some(Arc::clone(&journal));
                journal
            }
        };
        let entry: Arc<str> = ctx.input("entry")?;
        let count = journal.append(&entry);
        ctx.set_output("count", i64::try_from(count).unwrap_or(i64::MAX))
    }

    fn end_run(&mut self) -> Result<(), NodeError> {
        if let Some(journal) = self.session.take() {
            journal.close();
        }
        Ok(())
    }
}

struct AppendFactory;

impl NodeFactory for AppendFactory {
    fn create(&self) -> Result<Box<dyn Node>, NodeError> {
        Ok(Box::new(Append::default()))
    }
}

pub fn register(registrar: &mut Registrar) {
    registrar.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("example.journal.append"),
            "Append to Journal",
        )
        .with_description(
            "Writes one entry to the journal of the run and gives the number of entries it \
             then has. An effect: order it against other nodes with effects. Fails with an \
             input/output error when the host provides no journal.",
        )
        .with_category("Example")
        .with_input(
            InputDefinition::new(PortId::from_static("entry"), "Entry", core_types::STRING)
                .with_description("The text to write."),
        )
        .with_output(
            OutputDefinition::new(PortId::from_static("count"), "Count", core_types::INT)
                .with_description("How many entries the journal has after this one."),
        )
        .with_capabilities(Capabilities {
            stateful: false,
            deterministic: false,
            side_effects: true,
            reads_files: false,
        }),
        Arc::new(AppendFactory),
    );
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use ov_core::{CancellationToken, NodeErrorKind, Resources, Value};

    use super::*;

    fn append(
        node: &mut dyn Node,
        resources: &Resources,
        entry: &str,
    ) -> Result<Vec<(PortId, Value)>, NodeError> {
        let inputs = vec![(PortId::from_static("entry"), Value::from(entry.to_owned()))];
        let mut outputs = Vec::new();
        let cancel = CancellationToken::new();
        let mut ctx = ExecContext::new(&inputs, &mut outputs, &cancel, Path::new("."))
            .with_resources(resources);
        node.execute(&mut ctx)?;
        Ok(outputs)
    }

    #[test]
    fn entries_are_written_through_one_session_per_run() {
        let journal = Journal::new();
        let resources = Resources::new().with(Arc::clone(&journal));
        let mut node = AppendFactory.create().unwrap();

        let outputs = append(node.as_mut(), &resources, "first").unwrap();
        assert!(matches!(outputs[0].1, Value::Int(1)));
        append(node.as_mut(), &resources, "second").unwrap();
        assert_eq!(journal.entries(), ["first", "second"]);
        assert_eq!(journal.open_sessions(), 1, "one session for the run");

        node.end_run().unwrap();
        assert_eq!(journal.open_sessions(), 0);
        node.end_run().unwrap();
        assert_eq!(journal.open_sessions(), 0, "ending twice closes once");

        // The next run opens a new session.
        append(node.as_mut(), &resources, "third").unwrap();
        assert_eq!(journal.sessions_opened(), 2);
        node.end_run().unwrap();
    }

    #[test]
    fn a_run_without_a_journal_fails_recoverably() {
        let mut node = AppendFactory.create().unwrap();
        let error = append(node.as_mut(), &Resources::new(), "lost").unwrap_err();
        assert_eq!(error.kind, NodeErrorKind::Io);
        assert!(error.kind.is_recoverable());
        assert!(error.message.contains("Journal"), "{}", error.message);
    }
}
