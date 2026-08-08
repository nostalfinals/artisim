use serde::{Deserialize, Serialize};

const BUNDLED_CATALOG_JSON: &str = include_str!("../data/catalog.json");
const CATALOG_VERSION: u32 = 1;
const HIGHEST_DOMAIN_LEVEL: u8 = 90;

#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub struct DomainId(String);

impl DomainId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for DomainId {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

impl From<String> for DomainId {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub struct ArtifactSetId(String);

impl ArtifactSetId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for ArtifactSetId {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

impl From<String> for ArtifactSetId {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ArtifactSet {
    id: ArtifactSetId,
    name_zh: String,
}

impl ArtifactSet {
    pub fn new(id: impl Into<ArtifactSetId>, name_zh: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name_zh: name_zh.into(),
        }
    }

    pub fn id(&self) -> &ArtifactSetId {
        &self.id
    }

    pub fn name_zh(&self) -> &str {
        &self.name_zh
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ArtifactDomain {
    id: DomainId,
    name_zh: String,
    recommended_level: u8,
    sets: [ArtifactSet; 2],
}

impl ArtifactDomain {
    pub fn new(
        id: impl Into<DomainId>,
        name_zh: impl Into<String>,
        sets: [ArtifactSet; 2],
    ) -> Self {
        Self {
            id: id.into(),
            name_zh: name_zh.into(),
            recommended_level: HIGHEST_DOMAIN_LEVEL,
            sets,
        }
    }

    pub fn id(&self) -> &DomainId {
        &self.id
    }

    pub fn name_zh(&self) -> &str {
        &self.name_zh
    }

    pub fn recommended_level(&self) -> u8 {
        self.recommended_level
    }

    pub fn sets(&self) -> &[ArtifactSet; 2] {
        &self.sets
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Catalog {
    version: u32,
    domains: Vec<ArtifactDomain>,
}

impl Catalog {
    pub fn new(domains: Vec<ArtifactDomain>) -> Result<Self, CatalogError> {
        let catalog = Self {
            version: CATALOG_VERSION,
            domains,
        };
        catalog.validate()?;
        Ok(catalog)
    }

    pub fn from_json(json: &str) -> Result<Self, CatalogError> {
        let catalog: Self = serde_json::from_str(json).map_err(|_| CatalogError::InvalidJson)?;
        catalog.validate()?;
        Ok(catalog)
    }

    pub fn domains(&self) -> &[ArtifactDomain] {
        &self.domains
    }

    pub fn domain(&self, id: &DomainId) -> Option<&ArtifactDomain> {
        self.domains.iter().find(|domain| domain.id() == id)
    }

    pub(crate) fn validate(&self) -> Result<(), CatalogError> {
        if self.version != CATALOG_VERSION {
            return Err(CatalogError::UnsupportedVersion);
        }
        if self.domains.is_empty() {
            return Err(CatalogError::Empty);
        }

        for domain in &self.domains {
            if domain.id().as_str().is_empty() || domain.name_zh().is_empty() {
                return Err(CatalogError::InvalidDomain);
            }
            if domain.recommended_level() != HIGHEST_DOMAIN_LEVEL {
                return Err(CatalogError::NotHighestLevel);
            }
            if domain.sets()[0].id() == domain.sets()[1].id()
                || domain
                    .sets()
                    .iter()
                    .any(|set| set.id().as_str().is_empty() || set.name_zh().is_empty())
            {
                return Err(CatalogError::InvalidSetRelationship);
            }
        }

        for (index, domain) in self.domains.iter().enumerate() {
            if self
                .domains
                .iter()
                .skip(index + 1)
                .any(|other| other.id() == domain.id())
            {
                return Err(CatalogError::DuplicateDomain);
            }
        }

        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CatalogError {
    InvalidJson,
    UnsupportedVersion,
    Empty,
    InvalidDomain,
    NotHighestLevel,
    InvalidSetRelationship,
    DuplicateDomain,
}

pub fn bundled_catalog() -> Result<Catalog, CatalogError> {
    Catalog::from_json(BUNDLED_CATALOG_JSON)
}
