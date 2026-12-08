//! Normalizes a foreign storage requirement into the Dock's whole-degree Celsius terms.
//!
//! [`resolve`] reads a DataBook declaration. A requirement already in Celsius passes
//! through. Any other unit needs the catalog: the storage requirement profile validates
//! the declared node, the approved transformer profiles are matched on RDF type, unit and
//! input shape, exactly one must match, and its Lua block runs in a sandbox. The result
//! names the profile version and block digest that produced it, so the caller can record
//! them in a signed receipt. The conversion never rounds.

mod assess;
mod catalog;
mod databook;
mod lua;
mod rdf;

pub use assess::{against_container, crate_guest};
pub use catalog::CatalogConfig;
pub use databook::sha256;
pub use rdf::Requirement;

use catalog::Profile;
use databook::Block;
use rdf::{CELSIUS, Graph, dock, iri, violations};
use serde::Serialize;
use thiserror::Error;

const NAMED_TRANSFORM: &str = "https://w3id.org/databook/ns#NamedTransform";
const NODE_SHAPE: &str = "http://www.w3.org/ns/shacl#NodeShape";

/// Why a declaration could not be normalized. Each message says what to fix or whom to ask.
#[derive(Debug, Error)]
pub enum ResolveError {
    #[error("catalog configuration: {reason}")]
    Configuration { reason: String },
    #[error("the declaration cannot be read: {reason}")]
    Declaration { reason: String },
    #[error(
        "{node} states no dock:temperatureUnit; a bound without a unit cannot be converted, so ask the shipper to restate it"
    )]
    MissingUnit { node: String },
    #[error("{iri} is unavailable at {url}: {reason}")]
    Unavailable {
        iri: String,
        url: String,
        reason: String,
    },
    #[error("{iri} has digest {actual} but the catalog lists {expected}; refusing to read it")]
    DigestMismatch {
        iri: String,
        expected: String,
        actual: String,
    },
    #[error("catalog document {iri} is unusable: {reason}")]
    CatalogMalformed { iri: String, reason: String },
    #[error("the SHACL engine failed: {reason}")]
    Shapes { reason: String },
    #[error("the declared requirement violates the storage profile at: {}", paths.join(", "))]
    InvalidRequirement { paths: Vec<String> },
    #[error(
        "no approved transformer takes a {unit} storage requirement to {CELSIUS} ({approved} approved transformer profiles considered)"
    )]
    NoApprovedMatch { unit: String, approved: usize },
    #[error("{} approved transformers match; the Dock needs exactly one: {}", profiles.len(), profiles.join(", "))]
    AmbiguousMatch { profiles: Vec<String> },
    #[error("{profile} block {block} is not an executable Lua block")]
    BlockNotExecutable { profile: String, block: String },
    #[error(transparent)]
    Lua(#[from] lua::LuaError),
    #[error(
        "the conversion gives the {bound} bound as {numerator}/{denominator} degrees Celsius, which is not a whole degree; the Dock does not round, so ask the shipper to restate the range"
    )]
    NotWholeDegree {
        bound: &'static str,
        numerator: i64,
        denominator: i64,
    },
    #[error("the converted requirement is invalid: {reason}")]
    InvalidOutput { reason: String },
}

/// What a caller records about a conversion.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Conversion {
    /// The configured catalog IRI.
    pub catalog: String,
    /// IRI of the selected transformer profile, which includes its version.
    pub profile: String,
    pub version: String,
    /// The catalog's digest for the profile bytes, which the fetched bytes matched.
    pub profile_digest: String,
    /// IRI of the named transform.
    pub transform: String,
    /// Block name inside the profile.
    pub block: String,
    /// Digest of the Lua text that ran.
    pub block_digest: String,
}

/// A declaration normalized for the Dock's assessment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Resolution {
    /// The `id` in the declaration DataBook's header.
    pub declaration: String,
    /// The requirement as the shipper declared it.
    pub declared: Requirement,
    /// The requirement in whole degrees Celsius.
    pub requirement: Requirement,
    /// `None` when the declaration was already in Celsius and needed no catalog.
    pub conversion: Option<Conversion>,
}

/// A named transform read from a transformer profile's contract.
struct Transform {
    iri: String,
    input_type: String,
    input_shape: String,
    output_shape: String,
    from_unit: String,
    to_unit: String,
    implementation: String,
}

/// A declaration DataBook read far enough to name its crate, before any catalog is consulted.
pub struct Declared {
    id: String,
    graph: Graph,
    requirement: Requirement,
}

impl Declared {
    /// Read the declaration DataBook `text` and its one storage requirement.
    ///
    /// # Errors
    /// [`ResolveError::Declaration`] when the DataBook, its `requirement` Turtle block or the
    /// requirement node cannot be read, and [`ResolveError::MissingUnit`] when the requirement
    /// states no temperature unit.
    pub fn parse(text: &str) -> Result<Self, ResolveError> {
        let invalid = |reason: String| ResolveError::Declaration { reason };
        let book = databook::DataBook::parse(text).map_err(invalid)?;
        let id = book.field("id").map_err(invalid)?.to_owned();
        let turtle = book.block("requirement", "turtle").map_err(invalid)?;
        let graph = Graph::from_turtle(&turtle.code).map_err(invalid)?;
        let requirement = Requirement::from_graph(&graph)?;
        Ok(Self {
            id,
            graph,
            requirement,
        })
    }

    /// The requirement as the shipper declared it.
    #[must_use]
    pub fn requirement(&self) -> &Requirement {
        &self.requirement
    }
}

/// Normalize the DataBook `declaration` into Celsius, using `catalog` when it must convert.
///
/// # Errors
/// [`ResolveError`] names the failure: a declaration that cannot be read or has no unit, a
/// catalog or profile that is unavailable or fails its digest, no approved match or more
/// than one, a block that is not executable Lua or exceeds its limits, and a converted
/// bound that is not a whole degree.
pub fn resolve(declaration: &str, catalog: &CatalogConfig) -> Result<Resolution, ResolveError> {
    resolve_declared(Declared::parse(declaration)?, catalog)
}

/// [`resolve`] for a declaration that [`Declared::parse`] has already read.
///
/// # Errors
/// The same failures as [`resolve`], other than those of reading the declaration.
pub fn resolve_declared(
    declared: Declared,
    catalog: &CatalogConfig,
) -> Result<Resolution, ResolveError> {
    let Declared {
        id: declaration,
        graph,
        requirement: declared,
    } = declared;
    if declared.temperature_unit == CELSIUS {
        return Ok(Resolution {
            declaration,
            requirement: declared.clone(),
            declared,
            conversion: None,
        });
    }

    let entries = catalog.entries()?;
    let storage = entries
        .iter()
        .filter(|entry| entry.is("StorageRequirementProfile"))
        .collect::<Vec<_>>();
    let [storage] = storage[..] else {
        return Err(ResolveError::CatalogMalformed {
            iri: catalog.iri().to_owned(),
            reason: format!(
                "expected one storage requirement profile, found {}",
                storage.len()
            ),
        });
    };
    let storage = catalog.profile(storage)?;
    let storage_shapes = shapes(&storage);
    let paths = violations(&graph.ntriples, &storage_shapes)?;
    if !paths.is_empty() {
        return Err(ResolveError::InvalidRequirement { paths });
    }

    let approved = entries
        .iter()
        .filter(|entry| entry.is("TransformerProfile") && entry.approved)
        .collect::<Vec<_>>();
    let mut profiles = Vec::new();
    let mut matches = Vec::new();
    for entry in &approved {
        let profile = catalog.profile(entry)?;
        for transform in transforms(&profile)? {
            if transform.input_type == dock("StorageRequirement")
                && transform.from_unit == declared.temperature_unit
                && transform.to_unit == CELSIUS
                && violations(&graph.ntriples, &shape(&profile, &transform.input_shape)?)?
                    .is_empty()
            {
                matches.push((profiles.len(), transform));
            }
        }
        profiles.push(profile);
    }
    let (index, transform) = match matches.len() {
        0 => {
            return Err(ResolveError::NoApprovedMatch {
                unit: declared.temperature_unit,
                approved: approved.len(),
            });
        }
        1 => matches.remove(0),
        _ => {
            return Err(ResolveError::AmbiguousMatch {
                profiles: matches
                    .iter()
                    .map(|(i, t)| format!("{} ({})", profiles[*i].entry.iri, t.iri))
                    .collect(),
            });
        }
    };

    let profile = &profiles[index];
    let conversion_error = |profile: &Profile, reason: String| ResolveError::CatalogMalformed {
        iri: profile.entry.iri.clone(),
        reason,
    };
    let (document, block_id) = transform
        .implementation
        .split_once('#')
        .ok_or_else(|| conversion_error(profile, "the implementation names no block".into()))?;
    if document != profile.entry.iri {
        return Err(conversion_error(
            profile,
            format!("the implementation {document} is outside the profile"),
        ));
    }
    let block = profile
        .book
        .block(block_id, "lua")
        .map_err(|reason| conversion_error(profile, reason))?;
    if block.meta.get("executable").map(String::as_str) != Some("true")
        || !block
            .meta
            .get("runtime")
            .is_some_and(|runtime| lua::satisfies(runtime))
    {
        return Err(ResolveError::BlockNotExecutable {
            profile: profile.entry.iri.clone(),
            block: block_id.to_owned(),
        });
    }
    let (low_n, low_d, high_n, high_d) =
        lua::run(&block.code, (declared.lower_bound, declared.upper_bound))?;
    let whole = |bound, numerator, denominator| match denominator {
        1 => Ok(numerator),
        d if d > 1 => Err(ResolveError::NotWholeDegree {
            bound,
            numerator,
            denominator,
        }),
        _ => Err(ResolveError::InvalidOutput {
            reason: format!("the {bound} bound has denominator {denominator}"),
        }),
    };
    let requirement = Requirement {
        temperature_unit: transform.to_unit.clone(),
        lower_bound: whole("lower", low_n, low_d)?,
        upper_bound: whole("upper", high_n, high_d)?,
        ..declared.clone()
    };
    let output = requirement.ntriples();
    for shapes in [shape(profile, &transform.output_shape)?, storage_shapes] {
        let paths = violations(&output, &shapes)?;
        if !paths.is_empty() {
            return Err(ResolveError::InvalidOutput {
                reason: format!("it violates a shape at: {}", paths.join(", ")),
            });
        }
    }
    let conversion = Conversion {
        catalog: catalog.iri().to_owned(),
        profile: profile.entry.iri.clone(),
        version: profile.entry.version.clone(),
        profile_digest: profile.entry.digest.clone(),
        transform: transform.iri,
        block: block_id.to_owned(),
        block_digest: block.digest(),
    };
    Ok(Resolution {
        declaration,
        declared,
        requirement,
        conversion: Some(conversion),
    })
}

fn shapes(profile: &Profile) -> String {
    profile
        .book
        .blocks_of("shacl")
        .map(|block: &Block| block.code.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The SHACL block of `profile` that defines the node shape `shape_iri`.
fn shape(profile: &Profile, shape_iri: &str) -> Result<String, ResolveError> {
    let malformed = |reason: String| ResolveError::CatalogMalformed {
        iri: profile.entry.iri.clone(),
        reason,
    };
    let subject = format!("<{shape_iri}>");
    let mut found = Vec::new();
    for block in profile.book.blocks_of("shacl") {
        let graph = Graph::from_turtle(&block.code).map_err(malformed)?;
        if graph.instances(NODE_SHAPE).contains(&subject.as_str()) {
            found.push(block.code.clone());
        }
    }
    match found.len() {
        1 => Ok(found.remove(0)),
        n => Err(malformed(format!("{n} SHACL blocks define {shape_iri}"))),
    }
}

/// The named transforms in the turtle blocks of `profile`.
fn transforms(profile: &Profile) -> Result<Vec<Transform>, ResolveError> {
    let malformed = |reason: String| ResolveError::CatalogMalformed {
        iri: profile.entry.iri.clone(),
        reason,
    };
    let mut found = Vec::new();
    for block in profile.book.blocks_of("turtle") {
        let graph = Graph::from_turtle(&block.code).map_err(malformed)?;
        for subject in graph.instances(NAMED_TRANSFORM) {
            let value = |name: &str| -> Result<String, ResolveError> {
                let term = graph.one(subject, &dock(name)).map_err(malformed)?;
                Ok(iri(term).map_err(malformed)?.to_owned())
            };
            found.push(Transform {
                iri: iri(subject).map_err(malformed)?.to_owned(),
                input_type: value("inputType")?,
                input_shape: value("inputShape")?,
                output_shape: value("outputShape")?,
                from_unit: value("fromUnit")?,
                to_unit: value("toUnit")?,
                implementation: value("implementation")?,
            });
        }
    }
    Ok(found)
}
