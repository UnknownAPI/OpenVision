//! The space of a search: which settings there are, what a point in it
//! means for the workflow, and which combinations make no sense.
//!
//! Rules, conditions and computed parameters are expressions of the workflow
//! language: typed, without effects, and checked before anything runs.

use std::collections::BTreeMap;

use ov_core::data::DataError;
use ov_core::search::{AxisKind, Coordinate, SearchAxis, SearchPoint};
use ov_core::{Literal, Registry, Type, Value, core_types};
use ov_data::{ConstantSetting, InputSource, Result, WorkflowSetup, WorkflowSource, error};
use ov_engine::{Binding, NodeKind, VariableScope, Workflow};
use ov_expr::{Checked, Compiled, ErrorKind, Missing, Scope};
use ov_session::{EditCommand, Patch, ValidationPolicy};

use crate::definition::{Definition, Place, SearchParameter, Values};

/// More values of one parameter are a continuous range.
const MOST_STEPS: i64 = 1_000_000;
/// Values of a logarithmic range of whole numbers.
const LOGARITHMIC_STEPS: u32 = 64;

/// The value of every parameter; `None` where it does not matter and the
/// workflow keeps its own.
pub type Setting = BTreeMap<String, Option<Literal>>;

/// Why a combination is not tried.
#[derive(Clone, Debug, PartialEq)]
pub struct Broken(pub String);

struct Entry {
    parameter: SearchParameter,
    axis: Option<usize>,
    /// The values in their order, of one with steps.
    steps: Vec<Literal>,
    when: Option<Compiled<usize>>,
    computed: Option<Compiled<usize>>,
    /// As expressions read it; `None` when they cannot.
    ty: Option<Type>,
    /// What the workflow has.
    base: Option<Literal>,
}

/// A space ready to be searched.
pub struct Space {
    entries: Vec<Entry>,
    axes: Vec<SearchAxis>,
    rules: Vec<(String, Compiled<usize>)>,
    /// The structures fields are varied of.
    whole: BTreeMap<Place, Literal>,
}

fn wrong<T>(id: &str, why: impl std::fmt::Display) -> Result<T> {
    error("invalid-search", format!("parameter `{id}`: {why}"))
}

/// The type a parameter has in an expression.
fn kind_of(values: &Values) -> Option<Type> {
    let ty = match values {
        Values::Number { .. } => &core_types::FLOAT,
        Values::Integer { .. } => &core_types::INT,
        Values::Flag => &core_types::BOOL,
        Values::Choice { values } => {
            let all = |f: fn(&Literal) -> bool| !values.is_empty() && values.iter().all(f);
            if all(|l| matches!(l, Literal::String(_))) {
                &core_types::STRING
            } else if all(|l| matches!(l, Literal::Bool(_))) {
                &core_types::BOOL
            } else if all(|l| matches!(l, Literal::Int(_))) {
                &core_types::INT
            } else if all(|l| matches!(l, Literal::Int(_) | Literal::Float(_))) {
                &core_types::FLOAT
            } else {
                return None;
            }
        }
        Values::Computed { .. } => return None,
    };
    Some(Type::from(ty.clone()))
}

/// The parameters an expression may read: those before it.
struct Names<'a>(&'a [(String, Option<Type>)]);

impl Scope<usize> for Names<'_> {
    fn variable(&self, name: &str) -> std::result::Result<(usize, Type), Missing> {
        let unknown = |message: String| Missing::Unknown {
            kind: ErrorKind::UnknownVariable,
            message,
        };
        match self.0.iter().position(|(id, _)| id == name) {
            Some(i) => match &self.0[i].1 {
                Some(ty) => Ok((i, ty.clone())),
                None => Err(unknown(format!(
                    "the values of `{name}` have no common simple type"
                ))),
            },
            None => Err(unknown(format!(
                "there is no parameter `{name}` before this"
            ))),
        }
    }

    fn input(&self, name: &str) -> std::result::Result<(usize, Type), Missing> {
        self.variable(name)
    }

    fn output(&self, node: &str, _: &str) -> std::result::Result<(usize, Type), Missing> {
        Err(Missing::Unknown {
            kind: ErrorKind::UnknownVariable,
            message: format!("a rule is about parameters, not about the node `{node}`"),
        })
    }
}

fn compile(
    text: &str,
    names: &[(String, Option<Type>)],
    registry: &Registry,
    expected: Option<&Type>,
) -> Result<Compiled<usize>> {
    let refuse = |why: String| DataError::new("invalid-search", format!("`{text}`: {why}"));
    let parsed = ov_expr::parse(text).map_err(|e| refuse(e.message))?;
    match ov_expr::check(&parsed, &Names(names), registry, expected) {
        Checked::Ok(compiled) => match expected {
            Some(ty) if compiled.ty() != ty => {
                Err(refuse(format!("it gives `{}`, not `{ty}`", compiled.ty())))
            }
            _ => Ok(compiled),
        },
        Checked::Errors(all) => Err(refuse(
            all.first().map_or_else(String::new, |e| e.message.clone()),
        )),
        Checked::Unavailable => Err(refuse("it cannot be checked".into())),
    }
}

/// The position of a number in a range, from 0 to 1.
fn unit(value: f64, minimum: f64, maximum: f64, logarithmic: bool) -> f64 {
    let (v, a, b) = if logarithmic {
        (value.ln(), minimum.ln(), maximum.ln())
    } else {
        (value, minimum, maximum)
    };
    if b > a {
        ((v - a) / (b - a)).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn from_unit(at: f64, minimum: f64, maximum: f64, logarithmic: bool) -> f64 {
    let value = if logarithmic {
        (minimum.ln() + at * (maximum.ln() - minimum.ln())).exp()
    } else {
        minimum + at * (maximum - minimum)
    };
    // Rounding must not leave the range.
    value.clamp(minimum, maximum)
}

fn with_unit(value: f64, unit: Option<&String>) -> Literal {
    match unit {
        None => Literal::Float(value),
        Some(unit) => Literal::Map(BTreeMap::from([
            ("value".to_owned(), Literal::Float(value)),
            ("unit".to_owned(), Literal::String(unit.clone())),
        ])),
    }
}

fn number(literal: &Literal) -> Option<f64> {
    match literal {
        Literal::Int(v) => Some(*v as f64),
        Literal::Float(v) => Some(*v),
        Literal::Map(fields) => fields.get("value").and_then(number),
        _ => None,
    }
}

/// Values in steps, or none for a continuous range.
fn steps(id: &str, values: &Values) -> Result<Option<Vec<Literal>>> {
    match values {
        Values::Number {
            minimum,
            maximum,
            step,
            logarithmic,
            unit,
        } => {
            if !(minimum.is_finite() && maximum.is_finite() && minimum < maximum) {
                return wrong(id, "its minimum is below its maximum, and both are finite");
            }
            if *logarithmic && *minimum <= 0.0 {
                return wrong(id, "a logarithmic range begins above 0");
            }
            let Some(step) = step else { return Ok(None) };
            if *logarithmic {
                return wrong(id, "a logarithmic range has no equal steps");
            }
            if !(step.is_finite() && *step > 0.0) {
                return wrong(id, "a step is above 0");
            }
            let count = ((maximum - minimum) / step + 1e-9).floor() as i64 + 1;
            if count > MOST_STEPS {
                return wrong(
                    id,
                    format!("{count} steps are too many: leave the step out"),
                );
            }
            let at = |i: i64| with_unit((minimum + i as f64 * step).min(*maximum), unit.as_ref());
            Ok(Some((0..count).map(at).collect()))
        }
        Values::Integer {
            minimum,
            maximum,
            step,
            logarithmic,
        } => {
            if minimum >= maximum {
                return wrong(id, "its minimum is below its maximum");
            }
            if *logarithmic {
                if *minimum <= 0 || step.is_some() {
                    return wrong(id, "a logarithmic range begins above 0 and has no steps");
                }
                let (a, b) = (*minimum as f64, *maximum as f64);
                let last = f64::from(LOGARITHMIC_STEPS - 1);
                let mut all: Vec<i64> = (0..LOGARITHMIC_STEPS)
                    .map(|i| from_unit(f64::from(i) / last, a, b, true).round() as i64)
                    .collect();
                all.dedup();
                return Ok(Some(all.into_iter().map(Literal::Int).collect()));
            }
            let step = step.unwrap_or(1);
            if step < 1 {
                return wrong(id, "a step is at least 1");
            }
            let count = maximum
                .checked_sub(*minimum)
                .map_or(i64::MAX, |span| span / step)
                .saturating_add(1);
            if count > MOST_STEPS {
                return wrong(id, format!("{count} values are too many: say a step"));
            }
            let at = |i: i64| Literal::Int(minimum + i * step);
            Ok(Some((0..count).map(at).collect()))
        }
        Values::Flag => Ok(Some(vec![Literal::Bool(false), Literal::Bool(true)])),
        Values::Choice { values } => {
            if values.len() < 2 {
                return wrong(id, "a choice has at least two values");
            }
            for (i, v) in values.iter().enumerate() {
                if values[..i].contains(v) {
                    return wrong(id, "a value is there twice");
                }
            }
            Ok(Some(values.clone()))
        }
        Values::Computed { .. } => Ok(Some(Vec::new())),
    }
}

impl Space {
    /// Checks the parameters against each other and against the workflow.
    pub fn new(
        definition: &Definition,
        source: &WorkflowSource,
        setup: &WorkflowSetup,
        registry: &Registry,
    ) -> Result<Self> {
        let mut entries: Vec<Entry> = Vec::new();
        let mut axes = Vec::new();
        let mut whole = BTreeMap::new();
        let mut names: Vec<(String, Option<Type>)> = Vec::new();
        for p in &definition.parameters {
            let id = &p.id;
            let named = id.starts_with(|c: char| c.is_ascii_alphabetic())
                && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
            if !named || ov_expr::parse(id).is_err() {
                return wrong(
                    id,
                    "a name has letters, digits and `_` and is no word of the language",
                );
            }
            if names.iter().any(|(n, _)| n == id) {
                return wrong(id, "another one has the same name");
            }
            let same = entries.iter().find(|e| {
                let (a, b) = (&e.parameter.field, &p.field);
                let inside = |a: &str, b: &str| a == b || b.starts_with(&format!("{a}."));
                let meet = match (a, b) {
                    (Some(a), Some(b)) => inside(a, b) || inside(b, a),
                    _ => true,
                };
                e.parameter.at == p.at && meet
            });
            if let Some(e) = same {
                return wrong(id, format!("`{}` varies the same setting", e.parameter.id));
            }
            let base = current(&p.at, &source.workflow, setup, registry)?;
            let base = match (&p.field, base) {
                (None, base) => base,
                (Some(field), Some(base)) => Some(match inside(&base, field) {
                    Some(value) => {
                        let value = value.clone();
                        whole.insert(p.at.clone(), base);
                        value
                    }
                    None => return wrong(id, format!("the setting has no field `{field}`")),
                }),
                (Some(_), None) => {
                    return wrong(
                        id,
                        "the setting has no value yet, and one field alone is not enough",
                    );
                }
            };
            let bool_type = Type::from(core_types::BOOL.clone());
            let when = (p.when.as_ref())
                .map(|w| compile(w, &names, registry, Some(&bool_type)))
                .transpose()?;
            let steps = steps(id, &p.values)?;
            fits(
                p,
                base.as_ref(),
                whole.get(&p.at),
                steps.as_deref(),
                &source.workflow,
                registry,
            )?;
            let computed = match &p.values {
                Values::Computed { expression } => {
                    Some(compile(expression, &names, registry, None)?)
                }
                _ => None,
            };
            let axis = match (&p.values, &steps) {
                (Values::Computed { .. }, _) => None,
                (_, None) => Some(AxisKind::Continuous),
                (Values::Flag | Values::Choice { .. }, Some(s)) => Some(AxisKind::Unordered {
                    values: s.len() as u32,
                }),
                (_, Some(s)) => Some(AxisKind::Ordered {
                    values: s.len() as u32,
                }),
            };
            let ty = match &computed {
                Some(c) => Some(c.ty().clone()),
                None => kind_of(&p.values),
            };
            names.push((id.clone(), ty.clone()));
            entries.push(Entry {
                parameter: p.clone(),
                axis: axis.is_some().then_some(axes.len()),
                steps: steps.unwrap_or_default(),
                when,
                computed,
                ty,
                base,
            });
            axes.extend(axis.map(|kind| SearchAxis {
                id: id.clone(),
                kind,
            }));
        }
        if axes.is_empty() {
            return error(
                "invalid-search",
                "every parameter is computed: nothing varies",
            );
        }
        let bool_type = Type::from(core_types::BOOL.clone());
        let rules = (definition.rules.iter())
            .map(|r| Ok((r.clone(), compile(r, &names, registry, Some(&bool_type))?)))
            .collect::<Result<_>>()?;
        Ok(Self {
            entries,
            axes,
            rules,
            whole,
        })
    }

    pub fn axes(&self) -> &[SearchAxis] {
        &self.axes
    }

    /// What every parameter is at a point, or which rule forbids it.
    pub fn setting(&self, point: &SearchPoint) -> std::result::Result<Setting, Broken> {
        // What expressions read; a parameter that does not matter has the
        // workflow's own value there.
        let mut known: Vec<Option<Value>> = Vec::new();
        let mut out = Setting::new();
        for entry in &self.entries {
            let id = &entry.parameter.id;
            let matters = match &entry.when {
                None => true,
                Some(when) => truth(when, &known).map_err(|e| Broken(format!("`{id}`: {e}")))?,
            };
            let literal = if !matters {
                None
            } else if let Some(computed) = &entry.computed {
                let value =
                    evaluate(computed, &known).map_err(|e| Broken(format!("`{id}`: {e}")))?;
                let literal = plain(&value)
                    .ok_or_else(|| Broken(format!("`{id}`: it gives no simple value")))?;
                Some(literal)
            } else {
                Some(self.at(entry, point))
            };
            let read = literal.as_ref().or(entry.base.as_ref());
            known.push(
                read.zip(entry.ty.as_ref())
                    .and_then(|(l, ty)| simple(l, ty)),
            );
            out.insert(id.clone(), literal);
        }
        for (text, rule) in &self.rules {
            match truth(rule, &known) {
                Ok(true) => {}
                Ok(false) => return Err(Broken(format!("the rule `{text}` is broken"))),
                Err(e) => return Err(Broken(format!("the rule `{text}`: {e}"))),
            }
        }
        Ok(out)
    }

    fn at(&self, entry: &Entry, point: &SearchPoint) -> Literal {
        let at = entry.axis.and_then(|i| point.get(i));
        match (&entry.parameter.values, at) {
            (
                Values::Number {
                    minimum,
                    maximum,
                    logarithmic,
                    unit,
                    ..
                },
                Some(Coordinate::At(x)),
            ) => with_unit(
                from_unit(*x, *minimum, *maximum, *logarithmic),
                unit.as_ref(),
            ),
            (_, Some(Coordinate::Step(n))) => {
                let at = entry.steps.get(*n as usize);
                at.cloned().unwrap_or(Literal::Null)
            }
            _ => Literal::Null,
        }
    }

    /// Two settings are the same trial when this is the same: what does not
    /// matter is as the workflow has it.
    pub fn key(&self, setting: &Setting) -> String {
        let all: Vec<_> = (self.entries.iter())
            .map(|e| {
                let value = setting.get(&e.parameter.id).and_then(Option::as_ref);
                value.or(e.base.as_ref())
            })
            .collect();
        serde_json::to_string(&all).unwrap_or_default()
    }

    /// Which axes have no meaning in a setting.
    pub fn idle(&self, setting: &Setting) -> Vec<bool> {
        let axes = self.entries.iter().filter(|e| e.axis.is_some());
        axes.map(|e| setting.get(&e.parameter.id).is_none_or(Option::is_none))
            .collect()
    }

    /// What the workflow has today, and the point nearest to it. `None` when
    /// a setting has no value yet.
    pub fn start(&self) -> Option<(Setting, SearchPoint)> {
        let mut setting = Setting::new();
        let mut point = SearchPoint::new();
        let mut known = Vec::new();
        for entry in &self.entries {
            let base = entry.base.clone()?;
            if let Some(axis) = entry.axis {
                point.push(match (&entry.parameter.values, self.axes[axis].kind) {
                    (
                        Values::Number {
                            minimum,
                            maximum,
                            logarithmic,
                            ..
                        },
                        AxisKind::Continuous,
                    ) => {
                        let value = number(&base).unwrap_or(*minimum).max(f64::MIN_POSITIVE);
                        let value = if *logarithmic {
                            value
                        } else {
                            number(&base).unwrap_or(*minimum)
                        };
                        Coordinate::At(unit(value, *minimum, *maximum, *logarithmic))
                    }
                    _ => {
                        let same = entry.steps.iter().position(|s| *s == base);
                        let near = || {
                            let value = number(&base)?;
                            let far = |s: &Literal| number(s).map(|v| (v - value).abs());
                            let all = entry.steps.iter().enumerate();
                            let all = all.filter_map(|(i, s)| Some((i, far(s)?)));
                            all.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
                        };
                        Coordinate::Step(same.or_else(near).unwrap_or(0) as u32)
                    }
                });
            }
            let when = entry.when.as_ref();
            let matters = when.is_none_or(|w| truth(w, &known).unwrap_or(true));
            known.push(entry.ty.as_ref().and_then(|ty| simple(&base, ty)));
            setting.insert(entry.parameter.id.clone(), matters.then_some(base));
        }
        Some((setting, point))
    }

    /// The setup of a run with a setting; `base` for everything else.
    pub fn setup(&self, setting: &Setting, base: &WorkflowSetup) -> Result<WorkflowSetup> {
        let mut setup = base.clone();
        for (at, value) in self.changed(setting)? {
            match at {
                Place::Input { input } => {
                    setup.inputs.insert(input, InputSource::Value { value });
                }
                Place::Variable { variable } => {
                    setup.variables.insert(variable, value);
                }
                Place::Constant {
                    function,
                    node,
                    input,
                } => {
                    let same = |c: &ConstantSetting| {
                        c.function == function && c.node == node && c.input == input
                    };
                    setup.constants.retain(|c| !same(c));
                    setup.constants.push(ConstantSetting {
                        function,
                        node,
                        input,
                        value,
                    });
                }
            }
        }
        Ok(setup)
    }

    /// Every place with its whole value, fields put into what is there.
    fn changed(&self, setting: &Setting) -> Result<Vec<(Place, Literal)>> {
        let mut out: Vec<(Place, Literal)> = Vec::new();
        for entry in &self.entries {
            let p = &entry.parameter;
            let Some(Some(value)) = setting.get(&p.id) else {
                continue;
            };
            let Some(field) = &p.field else {
                out.push((p.at.clone(), value.clone()));
                continue;
            };
            let at = match out.iter().position(|(at, _)| *at == p.at) {
                Some(at) => at,
                None => {
                    let Some(whole) = self.whole.get(&p.at) else {
                        return wrong(&p.id, "the setting has no value");
                    };
                    out.push((p.at.clone(), whole.clone()));
                    out.len() - 1
                }
            };
            if !put(&mut out[at].1, field, value) {
                return wrong(&p.id, format!("the setting has no field `{field}`"));
            }
        }
        Ok(out)
    }

    /// The change of the workflow that a setting is, for whoever decides to
    /// make it.
    pub fn patch(
        &self,
        setting: &Setting,
        workflow: &Workflow,
        description: String,
    ) -> Result<Patch> {
        let mut commands = Vec::new();
        for (at, value) in self.changed(setting)? {
            commands.push(match at {
                Place::Input { input: id } => {
                    let Some(mut input) = workflow.inputs.get(&id).cloned() else {
                        return error("unknown-input", format!("there is no input `{id}`"));
                    };
                    input.default = Some(value);
                    EditCommand::SetWorkflowInput { id, input }
                }
                Place::Variable { variable: id } => {
                    let Some(mut variable) = workflow.variables.get(&id).cloned() else {
                        return error("unknown-variable", format!("there is no variable `{id}`"));
                    };
                    variable.value = Some(value);
                    EditCommand::SetVariable { id, variable }
                }
                Place::Constant {
                    function,
                    node,
                    input,
                } => {
                    let command = EditCommand::SetBinding {
                        node,
                        port: input,
                        binding: Some(Binding::Const(value)),
                    };
                    match function {
                        None => command,
                        Some(subgraph) => EditCommand::Within {
                            subgraph,
                            command: Box::new(command),
                        },
                    }
                }
            });
        }
        let mut patch = Patch::of(ValidationPolicy::Executable, &commands);
        patch.expected_content_hash = Some(
            ov_engine::content_hash(workflow)
                .map_err(|e| DataError::new("invalid-workflow", e.to_string()))?,
        );
        patch.description = description;
        Ok(patch)
    }
}

/// What the workflow has at a place today.
fn current(
    at: &Place,
    workflow: &Workflow,
    setup: &WorkflowSetup,
    registry: &Registry,
) -> Result<Option<Literal>> {
    match at {
        Place::Input { input } => {
            let Some(declared) = workflow.inputs.get(input) else {
                return error(
                    "unknown-input",
                    format!("the workflow has no input `{input}`"),
                );
            };
            match setup.inputs.get(input) {
                None => Ok(declared.default.clone()),
                Some(InputSource::Value { value }) => Ok(Some(value.clone())),
                Some(_) => error(
                    "invalid-search",
                    format!(
                        "the input `{input}` gets something of every sample and cannot be varied"
                    ),
                ),
            }
        }
        Place::Variable { variable } => {
            let fixed = |s| matches!(s, VariableScope::Constant | VariableScope::Configuration);
            let Some(declared) = workflow.variables.get(variable).filter(|v| fixed(v.scope)) else {
                return error(
                    "unknown-variable",
                    format!("the workflow has no constant or configuration variable `{variable}`"),
                );
            };
            let given = setup.variables.get(variable);
            Ok(given.or(declared.value.as_ref()).cloned())
        }
        Place::Constant {
            function,
            node,
            input,
        } => {
            let given = (setup.constants.iter())
                .find(|c| &c.function == function && &c.node == node && &c.input == input);
            if let Some(c) = given {
                return Ok(Some(c.value.clone()));
            }
            let nodes = match function {
                None => &workflow.nodes,
                Some(f) => match workflow.subgraphs.get(f) {
                    Some(s) => &s.nodes,
                    None => {
                        return error(
                            "unknown-constant",
                            format!("the workflow has no function `{f}`"),
                        );
                    }
                },
            };
            let Some(instance) = nodes.get(node) else {
                return error("unknown-constant", format!("there is no node `{node}`"));
            };
            let definition = match &instance.kind {
                NodeKind::Node { ty, .. } => registry.node(ty).map(|n| &n.definition),
                _ => None,
            };
            let port = definition.map(|d| d.inputs.iter().find(|p| &p.id == input));
            if matches!(port, Some(None)) {
                return error(
                    "unknown-constant",
                    format!("the node `{node}` has no input `{input}`"),
                );
            }
            match instance.inputs.get(input) {
                Some(Binding::Const(value)) => Ok(Some(value.clone())),
                None => Ok(port.flatten().and_then(|p| p.default.clone())),
                Some(_) => error(
                    "invalid-search",
                    format!(
                        "`{node}.{input}` is computed, not a constant; vary what it is computed from"
                    ),
                ),
            }
        }
    }
}

/// Refuses values the setting cannot have: of another type, or beyond what
/// the input of a node takes.
fn fits(
    p: &SearchParameter,
    base: Option<&Literal>,
    whole: Option<&Literal>,
    steps: Option<&[Literal]>,
    workflow: &Workflow,
    registry: &Registry,
) -> Result<()> {
    let (ty, range) = match &p.at {
        Place::Input { input } => (workflow.inputs.get(input).map(|i| i.ty.clone()), None),
        Place::Variable { variable } => {
            (workflow.variables.get(variable).map(|v| v.ty.clone()), None)
        }
        Place::Constant {
            function,
            node,
            input,
        } => {
            let nodes = match function {
                None => Some(&workflow.nodes),
                Some(f) => workflow.subgraphs.get(f).map(|s| &s.nodes),
            };
            let ty = nodes.and_then(|n| n.get(node)).and_then(|n| match &n.kind {
                NodeKind::Node { ty, .. } => Some(ty),
                _ => None,
            });
            let registered = ty.and_then(|ty| registry.node(ty));
            let port =
                registered.and_then(|n| n.definition.inputs.iter().find(|port| &port.id == input));
            (port.map(|p| p.ty.clone()), port.and_then(|p| p.range))
        }
    };
    let known = |ty: &Type| ty.id().is_some_and(|id| registry.type_def(id).is_some());
    let Some(ty) = ty.filter(known) else {
        return Ok(());
    };
    let ends = match (&p.values, steps) {
        (
            Values::Number {
                minimum,
                maximum,
                unit,
                ..
            },
            None,
        ) => vec![
            with_unit(*minimum, unit.as_ref()),
            with_unit(*maximum, unit.as_ref()),
        ],
        (Values::Choice { .. } | Values::Flag, Some(s)) => s.to_vec(),
        (_, Some([first, .., last])) => vec![first.clone(), last.clone()],
        (_, Some(s)) => s.to_vec(),
        _ => Vec::new(),
    };
    for value in ends {
        let literal = match (&p.field, whole) {
            (Some(field), Some(whole)) => {
                let mut all = whole.clone();
                put(&mut all, field, &value);
                all
            }
            _ => value.clone(),
        };
        let shown = serde_json::to_string(&value).unwrap_or_default();
        if let Err(e) = registry.value_from_literal(&literal, &ty) {
            return wrong(&p.id, format!("the setting cannot be {shown}: {e}"));
        }
        let beyond = range.and_then(|r| {
            let v = number(&value).filter(|_| p.field.is_none())?;
            (r.min.is_some_and(|m| v < m) || r.max.is_some_and(|m| v > m)).then_some(r)
        });
        if let Some(r) = beyond {
            let end = |v: Option<f64>| v.map_or_else(|| "any".to_owned(), |v| v.to_string());
            return wrong(
                &p.id,
                format!(
                    "{shown} is outside what the node takes ({} to {})",
                    end(r.min),
                    end(r.max)
                ),
            );
        }
    }
    // Numbers of a quantity are in the unit the setting has.
    if let (Values::Number { unit, .. }, Some(base @ Literal::Map(_))) = (&p.values, base) {
        let has = inside(base, "unit");
        if let (Some(Literal::String(has)), Some(unit)) = (has, unit) {
            if has != unit {
                return wrong(
                    &p.id,
                    format!("the workflow has it in `{has}`; say the range in that unit"),
                );
            }
        }
    }
    Ok(())
}

/// A field of a structure: `centre.x`.
fn inside<'a>(literal: &'a Literal, path: &str) -> Option<&'a Literal> {
    path.split('.').try_fold(literal, |at, name| match at {
        Literal::Map(fields) => fields.get(name),
        _ => None,
    })
}

fn put(literal: &mut Literal, path: &str, value: &Literal) -> bool {
    let (name, rest) = path
        .split_once('.')
        .map_or((path, None), |(a, b)| (a, Some(b)));
    let Literal::Map(fields) = literal else {
        return false;
    };
    let Some(field) = fields.get_mut(name) else {
        return false;
    };
    match rest {
        Some(rest) => put(field, rest, value),
        None => {
            *field = value.clone();
            true
        }
    }
}

fn evaluate(
    expression: &Compiled<usize>,
    known: &[Option<Value>],
) -> std::result::Result<Value, String> {
    let mut read = |i: &usize| match known.get(*i) {
        Some(Some(value)) => Ok(value.clone()),
        _ => Err("a parameter it reads has no value here".to_owned()),
    };
    expression.evaluate(&mut read).map_err(|e| e.message)
}

fn truth(
    expression: &Compiled<usize>,
    known: &[Option<Value>],
) -> std::result::Result<bool, String> {
    match evaluate(expression, known)? {
        Value::Bool(b) => Ok(b),
        _ => Err("it is not true or false".into()),
    }
}

/// A value as it is written in a workflow.
fn plain(value: &Value) -> Option<Literal> {
    Some(match value {
        Value::Bool(v) => Literal::Bool(*v),
        Value::Int(v) => Literal::Int(*v),
        Value::Float(v) => Literal::Float(*v),
        Value::String(v) => Literal::String(v.to_string()),
        _ => return None,
    })
}

/// A setting as an expression of type `ty` reads it: of a quantity its
/// number.
fn simple(literal: &Literal, ty: &Type) -> Option<Value> {
    if ty.is(&core_types::FLOAT) {
        return number(literal).map(Value::Float);
    }
    let value = match literal {
        Literal::Bool(v) => Value::Bool(*v),
        Literal::Int(v) => Value::Int(*v),
        Literal::String(v) => Value::from(v.as_str()),
        _ => return None,
    };
    value.has_type(ty).then_some(value)
}
