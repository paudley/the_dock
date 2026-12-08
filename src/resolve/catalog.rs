//! Fetches the catalog and its profiles over HTTP, mapping namespace IRIs to locations.

use super::ResolveError;
use super::databook::{DataBook, sha256};
use super::rdf::{Graph, dock, iri};
use std::time::Duration;

/// Where the catalog is and how its namespace IRIs map to locations.
///
/// The catalog IRI names the catalog. Every IRI that starts with the catalog IRI's origin
/// (scheme and authority) is fetched from `base` followed by the rest of the IRI. The
/// documents keep their namespace IRIs.
#[derive(Clone, Debug)]
pub struct CatalogConfig {
    iri: String,
    origin: String,
    base: String,
}

impl CatalogConfig {
    /// `iri` is an `https://` IRI and `base` an `http://` URL such as `http://127.0.0.1:8080`.
    pub fn new(iri: &str, base: &str) -> Result<Self, ResolveError> {
        let invalid = |reason: &str| ResolveError::Configuration {
            reason: reason.into(),
        };
        let rest = iri
            .strip_prefix("https://")
            .ok_or_else(|| invalid("the catalog IRI must start with https://"))?;
        let authority = rest.split('/').next().unwrap_or_default();
        if authority.is_empty() {
            return Err(invalid("the catalog IRI has no host"));
        }
        let base = base.trim_end_matches('/');
        let host = base
            .strip_prefix("http://")
            .ok_or_else(|| invalid("the catalog base must be an http:// URL"))?;
        if host.is_empty() || host.contains('/') {
            return Err(invalid(
                "the catalog base must be http://HOST[:PORT] with no path",
            ));
        }
        Ok(Self {
            iri: iri.to_owned(),
            origin: format!("https://{authority}"),
            base: base.to_owned(),
        })
    }

    pub(super) fn iri(&self) -> &str {
        &self.iri
    }

    fn locate(&self, iri: &str) -> Result<String, ResolveError> {
        match iri.strip_prefix(&self.origin) {
            Some(path) if path.starts_with('/') => Ok(format!("{}{path}", self.base)),
            _ => Err(ResolveError::CatalogMalformed {
                iri: self.iri.clone(),
                reason: format!("{iri} is outside {}", self.origin),
            }),
        }
    }

    /// The bytes served for `iri`.
    pub(super) fn fetch(&self, iri: &str) -> Result<Vec<u8>, ResolveError> {
        let url = self.locate(iri)?;
        let unavailable = |reason: String| ResolveError::Unavailable {
            iri: iri.to_owned(),
            url: url.clone(),
            reason,
        };
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(10)))
            .http_status_as_error(false)
            .build()
            .into();
        let mut response = agent
            .get(&url)
            .call()
            .map_err(|error| unavailable(error.to_string()))?;
        let status = response.status();
        if status != 200 {
            return Err(unavailable(format!("HTTP status {status}")));
        }
        response
            .body_mut()
            .read_to_vec()
            .map_err(|error| unavailable(error.to_string()))
    }

    /// Fetch a profile, check its bytes against the catalog's digest and read it.
    pub(super) fn profile(&self, entry: &Entry) -> Result<Profile, ResolveError> {
        let bytes = self.fetch(&entry.iri)?;
        let actual = sha256(&bytes);
        if actual != entry.digest {
            return Err(ResolveError::DigestMismatch {
                iri: entry.iri.clone(),
                expected: entry.digest.clone(),
                actual,
            });
        }
        let malformed = |reason: String| ResolveError::CatalogMalformed {
            iri: entry.iri.clone(),
            reason,
        };
        let text = String::from_utf8(bytes).map_err(|error| malformed(error.to_string()))?;
        let book = DataBook::parse(&text).map_err(malformed)?;
        let id = book.field("id").map_err(malformed)?;
        if id != entry.iri {
            return Err(malformed(format!("the document id is {id}")));
        }
        let version = book.field("version").map_err(malformed)?;
        if version != entry.version {
            return Err(malformed(format!(
                "the document version is {version}, the catalog lists {}",
                entry.version
            )));
        }
        Ok(Profile {
            book,
            entry: entry.clone(),
        })
    }

    /// Fetch the catalog and read its entries.
    pub(super) fn entries(&self) -> Result<Vec<Entry>, ResolveError> {
        let malformed = |reason: String| ResolveError::CatalogMalformed {
            iri: self.iri.clone(),
            reason,
        };
        let text = String::from_utf8(self.fetch(&self.iri)?)
            .map_err(|error| malformed(error.to_string()))?;
        let book = DataBook::parse(&text).map_err(malformed)?;
        let id = book.field("id").map_err(malformed)?;
        if id != self.iri {
            return Err(malformed(format!("the document id is {id}")));
        }
        let graph = Graph::from_turtle(&book.block("entries", "turtle").map_err(malformed)?.code)
            .map_err(malformed)?;
        let catalog = format!("<{}>", self.iri);
        graph
            .objects(&catalog, &dock("entry"))
            .map(|term| {
                let subject = iri(term).map_err(malformed)?;
                let one = |name: &str| -> Result<String, ResolveError> {
                    let value = graph.one(term, &dock(name)).map_err(malformed)?;
                    Ok(value
                        .split("\"^^")
                        .next()
                        .unwrap_or(value)
                        .trim_matches('"')
                        .to_owned())
                };
                let kinds = graph
                    .objects(term, super::rdf::RDF_TYPE)
                    .map(|kind| iri(kind).map(str::to_owned))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(malformed)?;
                Ok(Entry {
                    iri: subject.to_owned(),
                    kinds,
                    version: one("version")?,
                    digest: one("digest")?,
                    approved: graph
                        .objects(term, &dock("approval"))
                        .any(|value| value == format!("<{}>", dock("Approved"))),
                })
            })
            .collect()
    }
}

/// A catalog entry for one profile version.
#[derive(Clone, Debug)]
pub(super) struct Entry {
    pub iri: String,
    pub kinds: Vec<String>,
    pub version: String,
    pub digest: String,
    pub approved: bool,
}

impl Entry {
    pub fn is(&self, kind: &str) -> bool {
        self.kinds.contains(&dock(kind))
    }
}

/// A profile whose bytes matched the catalog's digest.
pub(super) struct Profile {
    pub book: DataBook,
    pub entry: Entry,
}
