//! RDF terms for resolution: Turtle to N-Triples, the storage requirement and SHACL checks.

use super::ResolveError;
use purrdf_rdf::SerializeGraph;
use purrdf_rdf::native_codecs::serialize_dataset;
use purrdf_shapes::engine::validate_graphs;
use purrdf_shapes::text_ingest::parse_turtle_to_dataset;
use serde::Serialize;

pub(super) const DOCK: &str = "https://the-dock.example/ns#";
pub(super) const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const XSD_INTEGER: &str = "http://www.w3.org/2001/XMLSchema#integer";
const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";
pub(super) const CELSIUS: &str = "https://the-dock.example/ns#Celsius";

pub(super) fn dock(term: &str) -> String {
    format!("{DOCK}{term}")
}

/// One N-Triples statement. Each term keeps its N-Triples text, such as `<iri>`.
pub(super) struct Triple {
    pub subject: String,
    pub predicate: String,
    pub object: String,
}

/// The statements of a Turtle document, as N-Triples text and as triples.
pub(super) struct Graph {
    pub ntriples: String,
    pub triples: Vec<Triple>,
}

impl Graph {
    pub fn from_turtle(turtle: &str) -> Result<Self, String> {
        let dataset = parse_turtle_to_dataset(turtle, None).map_err(|errors| errors.to_string())?;
        let bytes = serialize_dataset(&*dataset, "application/n-triples", SerializeGraph::Dataset)
            .map_err(|error| error.to_string())?;
        let ntriples = String::from_utf8(bytes).map_err(|error| error.to_string())?;
        let triples = ntriples
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| {
                let statement = line.trim().strip_suffix(" .").unwrap_or(line);
                let (subject, rest) = statement.split_once(' ')?;
                let (predicate, object) = rest.split_once(' ')?;
                Some(Triple {
                    subject: subject.to_owned(),
                    predicate: predicate.trim_matches(['<', '>']).to_owned(),
                    object: object.to_owned(),
                })
            })
            .collect::<Option<Vec<_>>>()
            .ok_or("the serializer produced a line that is not an N-Triples statement")?;
        Ok(Self { ntriples, triples })
    }

    /// The objects of `predicate` on `subject` (an N-Triples term), in document order.
    pub fn objects<'a>(
        &'a self,
        subject: &'a str,
        predicate: &'a str,
    ) -> impl Iterator<Item = &'a str> {
        self.triples
            .iter()
            .filter(move |t| t.subject == subject && t.predicate == predicate)
            .map(|t| t.object.as_str())
    }

    /// The single object of `predicate` on `subject`.
    pub fn one(&self, subject: &str, predicate: &str) -> Result<&str, String> {
        let mut found = self
            .triples
            .iter()
            .filter(|t| t.subject == subject && t.predicate == predicate)
            .map(|t| t.object.as_str());
        match (found.next(), found.next()) {
            (Some(value), None) => Ok(value),
            (None, _) => Err(format!("{subject} has no {predicate}")),
            _ => Err(format!("{subject} has more than one {predicate}")),
        }
    }

    /// Subjects with `rdf:type` equal to the IRI `class`, without repeats.
    pub fn instances(&self, class: &str) -> Vec<&str> {
        let class = format!("<{class}>");
        let mut found: Vec<&str> = Vec::new();
        for t in &self.triples {
            if t.predicate == RDF_TYPE && t.object == class && !found.contains(&t.subject.as_str())
            {
                found.push(&t.subject);
            }
        }
        found
    }
}

/// Strip the angle brackets from an N-Triples IRI term.
pub(super) fn iri(term: &str) -> Result<&str, String> {
    term.strip_prefix('<')
        .and_then(|rest| rest.strip_suffix('>'))
        .ok_or_else(|| format!("{term} is not an IRI"))
}

fn integer(term: &str) -> Result<i64, String> {
    let (lexical, datatype) = term
        .strip_prefix('"')
        .and_then(|rest| rest.split_once("\"^^"))
        .ok_or_else(|| format!("{term} is not an integer literal"))?;
    if iri(datatype)? != XSD_INTEGER {
        return Err(format!("{term} is not an xsd:integer"));
    }
    lexical
        .parse()
        .map_err(|_| format!("{term} is out of range"))
}

fn string(term: &str) -> Result<String, String> {
    let inner = term
        .strip_prefix('"')
        .and_then(|rest| {
            rest.strip_suffix('"')
                .or_else(|| rest.strip_suffix(&format!("\"^^<{XSD_STRING}>")))
        })
        .ok_or_else(|| format!("{term} is not a string literal"))?;
    Ok(inner.replace("\\\"", "\"").replace("\\\\", "\\"))
}

/// The Dock's view of a storage requirement: crate, cargo, quantity, a temperature range
/// in whole degrees of one unit and an interval in whole hours.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Requirement {
    /// IRI of the requirement node in the declaration.
    pub node: String,
    #[serde(rename = "crate")]
    pub crate_iri: String,
    pub cargo: String,
    pub quantity: i64,
    pub quantity_unit: String,
    pub temperature_unit: String,
    pub lower_bound: i64,
    pub upper_bound: i64,
    pub from_hour: i64,
    pub to_hour: i64,
}

impl Requirement {
    /// Read the one `dock:StorageRequirement` node of `graph`.
    pub(super) fn from_graph(graph: &Graph) -> Result<Self, ResolveError> {
        let invalid = |reason: String| ResolveError::Declaration { reason };
        let nodes = graph.instances(&dock("StorageRequirement"));
        let [node] = nodes[..] else {
            return Err(invalid(format!(
                "expected one dock:StorageRequirement node, found {}",
                nodes.len()
            )));
        };
        let node_iri = iri(node).map_err(invalid)?.to_owned();
        let property = |name: &str| graph.one(node, &dock(name)).map_err(invalid);
        if graph
            .objects(node, &dock("temperatureUnit"))
            .next()
            .is_none()
        {
            return Err(ResolveError::MissingUnit { node: node_iri });
        }
        let interval = property("interval")?;
        let hour = |name: &str| -> Result<i64, ResolveError> {
            integer(graph.one(interval, &dock(name)).map_err(invalid)?).map_err(invalid)
        };
        Ok(Self {
            crate_iri: iri(property("crate")?).map_err(invalid)?.to_owned(),
            cargo: string(property("cargo")?).map_err(invalid)?,
            quantity: integer(property("quantity")?).map_err(invalid)?,
            quantity_unit: iri(property("quantityUnit")?).map_err(invalid)?.to_owned(),
            temperature_unit: iri(property("temperatureUnit")?)
                .map_err(invalid)?
                .to_owned(),
            lower_bound: integer(property("lowerBound")?).map_err(invalid)?,
            upper_bound: integer(property("upperBound")?).map_err(invalid)?,
            from_hour: hour("fromHour")?,
            to_hour: hour("toHour")?,
            node: node_iri,
        })
    }

    /// The quantity in whole kilograms, when it is stated in `dock:Kilogram` and positive.
    #[must_use]
    pub fn kilograms(&self) -> Option<i64> {
        (self.quantity_unit == dock("Kilogram") && self.quantity > 0).then_some(self.quantity)
    }

    /// The requirement as N-Triples, for validation against a shape.
    pub(super) fn ntriples(&self) -> String {
        let node = format!("<{}>", self.node);
        let int = |n: i64| format!("\"{n}\"^^<{XSD_INTEGER}>");
        let cargo = self.cargo.replace('\\', "\\\\").replace('"', "\\\"");
        let rows = [
            (
                RDF_TYPE.to_owned(),
                format!("<{}>", dock("StorageRequirement")),
            ),
            (dock("crate"), format!("<{}>", self.crate_iri)),
            (dock("cargo"), format!("\"{cargo}\"")),
            (dock("quantity"), int(self.quantity)),
            (dock("quantityUnit"), format!("<{}>", self.quantity_unit)),
            (
                dock("temperatureUnit"),
                format!("<{}>", self.temperature_unit),
            ),
            (dock("lowerBound"), int(self.lower_bound)),
            (dock("upperBound"), int(self.upper_bound)),
            (dock("interval"), "_:interval".to_owned()),
        ];
        let mut out: String = rows
            .iter()
            .map(|(predicate, object)| format!("{node} <{predicate}> {object} .\n"))
            .collect();
        out.push_str(&format!(
            "_:interval <{}> {} .\n_:interval <{}> {} .\n",
            dock("fromHour"),
            int(self.from_hour),
            dock("toHour"),
            int(self.to_hour)
        ));
        out
    }
}

/// Validate `data_nt` against `shapes_ttl`. Returns the result paths of every violation
/// (empty when the data conforms).
pub(super) fn violations(data_nt: &str, shapes_ttl: &str) -> Result<Vec<String>, ResolveError> {
    let report =
        validate_graphs(data_nt, shapes_ttl, None).map_err(|error| ResolveError::Shapes {
            reason: error.to_string(),
        })?;
    if report.conforms {
        return Ok(Vec::new());
    }
    let mut paths: Vec<String> = report
        .results
        .iter()
        .map(|result| {
            result.result_path.as_ref().map_or_else(
                || "the node".to_owned(),
                |path| {
                    let text = path.to_string();
                    let text = text.trim_matches(['<', '>']);
                    text.rsplit('#').next().unwrap_or(text).to_owned()
                },
            )
        })
        .collect();
    paths.sort();
    paths.dedup();
    Ok(paths)
}
