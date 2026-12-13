use crate::jar::{Confidence, JarInspection};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::path::Path;

const BUILT_IN_DATABASE: &str = include_str!("../resources/java-compatibility.json");
pub const OVERRIDE_FILE: &str = "java-compatibility.json";

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Rule {
    software: Option<Vec<String>>,
    from: String,
    to: Option<String>,
    minimum: u32,
    recommended: u32,
    maximum: Option<u32>,
    compatible: Vec<u32>,
    note: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SnapshotRule {
    from: String,
    equivalent: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompatibilityDatabase {
    schema_version: u32,
    pub revision: String,
    preferred_runtimes: Vec<u32>,
    rules: Vec<Rule>,
    snapshots: Vec<SnapshotRule>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JavaRequirement {
    pub minimum: u32,
    pub recommended: u32,
    pub maximum: Option<u32>,
    pub compatible: Vec<u32>,
    pub confidence: Confidence,
    pub reasons: Vec<String>,
    pub database_revision: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Suitability {
    Recommended,
    Compatible,
    Unverified,
    TooOld,
    TooNew,
}

impl CompatibilityDatabase {
    pub fn built_in() -> Self {
        serde_json::from_str(BUILT_IN_DATABASE).expect("built-in compatibility database is valid")
    }

    pub fn load(config_dir: &Path) -> (Self, Option<String>) {
        let built_in = Self::built_in();
        let path = config_dir.join(OVERRIDE_FILE);
        let Ok(bytes) = std::fs::read(&path) else {
            return (built_in, None);
        };
        match serde_json::from_slice::<CompatibilityDatabase>(&bytes) {
            Ok(custom) if custom.schema_version == built_in.schema_version && !custom.rules.is_empty() => (custom, None),
            Ok(_) => (
                built_in,
                Some("The custom Java compatibility file uses an unsupported format and was ignored.".into()),
            ),
            Err(error) => (
                built_in,
                Some(format!("The custom Java compatibility file could not be read and was ignored: {error}")),
            ),
        }
    }

    fn snapshot_equivalent(&self, snapshot: &str) -> Option<String> {
        let key = snapshot_key(snapshot)?;
        self.snapshots
            .iter()
            .filter_map(|rule| snapshot_key(&rule.from).map(|from| (from, rule)))
            .filter(|(from, _)| *from <= key)
            .max_by_key(|(from, _)| *from)
            .map(|(_, rule)| rule.equivalent.clone())
    }

    pub fn resolve(&self, inspection: &JarInspection) -> JavaRequirement {
        let mut reasons = Vec::new();
        let mut minimum = 8;
        let mut recommended: Option<u32> = None;
        let mut maximum: Option<u32> = None;
        let mut compatible: Vec<u32> = Vec::new();
        let mut confidence = Confidence::Unknown;

        let normalized = inspection.minecraft_version.as_deref().and_then(|version| {
            if let Some(equivalent) = self.snapshot_equivalent(version) {
                Some((equivalent, true))
            } else {
                normalize_release(version).map(|base| (base, false))
            }
        });

        if let Some((base, from_snapshot)) = &normalized {
            let shown = inspection.minecraft_version.clone().unwrap_or_default();
            let base_rule = self
                .rules
                .iter()
                .filter(|rule| rule.software.is_none() && rule_matches(rule, base))
                .last();
            if let Some(rule) = base_rule {
                minimum = rule.minimum;
                recommended = Some(rule.recommended);
                maximum = rule.maximum;
                compatible = rule.compatible.clone();
                if let Some(note) = &rule.note {
                    reasons.push(note.replace("{version}", &shown));
                }
                confidence = if *from_snapshot {
                    Confidence::Medium.min(inspection.version_confidence)
                } else {
                    inspection.version_confidence
                };
            }
            let software_rule = self
                .rules
                .iter()
                .filter(|rule| {
                    rule.software
                        .as_ref()
                        .is_some_and(|list| list.iter().any(|id| id == &inspection.software_id))
                        && rule_matches(rule, base)
                })
                .last();
            if let Some(rule) = software_rule {
                minimum = minimum.max(rule.minimum);
                recommended = Some(rule.recommended);
                maximum = match (maximum, rule.maximum) {
                    (Some(left), Some(right)) => Some(left.min(right)),
                    (left, right) => left.or(right),
                };
                compatible = rule.compatible.clone();
                if let Some(note) = &rule.note {
                    reasons.push(note.replace("{version}", &shown));
                }
            }
        }

        if let Some(declared) = inspection.declared_java {
            if declared > minimum {
                minimum = declared;
            }
            if recommended.is_none_or(|current| current < declared) {
                recommended = Some(declared);
            }
            reasons.push(format!("The server's own metadata asks for Java {declared}."));
            if confidence < Confidence::High {
                confidence = Confidence::High.min(inspection.version_confidence.max(Confidence::Medium));
            }
        }

        if let Some(class_java) = inspection.class_file_java {
            if class_java > minimum {
                minimum = class_java;
                reasons.push(format!("The server's code is compiled for Java {class_java}, so older Java versions cannot run it."));
            }
            if confidence == Confidence::Unknown {
                confidence = Confidence::Low;
            }
        }

        let preferred_at_least = |floor: u32| {
            self.preferred_runtimes
                .iter()
                .copied()
                .filter(|candidate| *candidate >= floor)
                .min()
                .unwrap_or(floor)
        };

        let mut recommended = recommended.unwrap_or_else(|| preferred_at_least(minimum));
        if recommended < minimum {
            recommended = preferred_at_least(minimum);
        }
        if let Some(limit) = maximum {
            if recommended > limit {
                reasons.push(format!(
                    "The detected requirements conflict: Java {minimum}+ is needed but this software only supports up to Java {limit}."
                ));
                recommended = limit.max(minimum);
            }
        }
        compatible.retain(|major| *major >= minimum && maximum.is_none_or(|limit| *major <= limit));
        if !compatible.contains(&recommended) {
            compatible.push(recommended);
        }
        compatible.sort_unstable();
        compatible.dedup();

        if normalized.is_none() {
            reasons.push(if inspection.minecraft_version.is_some() {
                "The Minecraft version is not in SpleefServer's compatibility database.".into()
            } else {
                "The Minecraft version is unknown, so the Java choice is based only on the server's compiled code. You can change it on the Startup tab.".into()
            });
        }

        JavaRequirement {
            minimum,
            recommended,
            maximum,
            compatible,
            confidence,
            reasons,
            database_revision: self.revision.clone(),
        }
    }
}

pub fn assess(requirement: &JavaRequirement, major: u32) -> Suitability {
    if major < requirement.minimum {
        Suitability::TooOld
    } else if requirement.maximum.is_some_and(|limit| major > limit) {
        Suitability::TooNew
    } else if major == requirement.recommended {
        Suitability::Recommended
    } else if requirement.compatible.contains(&major) {
        Suitability::Compatible
    } else {
        Suitability::Unverified
    }
}

pub fn choose_installed(requirement: &JavaRequirement, installed: &[u32]) -> Option<u32> {
    if installed.contains(&requirement.recommended) {
        return Some(requirement.recommended);
    }
    installed
        .iter()
        .copied()
        .filter(|major| assess(requirement, *major) == Suitability::Compatible)
        .min_by_key(|major| (*major as i64 - requirement.recommended as i64).abs())
}

fn rule_matches(rule: &Rule, version: &str) -> bool {
    compare_versions(version, &rule.from) != Ordering::Less
        && rule
            .to
            .as_deref()
            .is_none_or(|to| compare_versions(version, to) != Ordering::Greater)
}

fn normalize_release(version: &str) -> Option<String> {
    let base = version.split('-').next()?.trim();
    let valid = !base.is_empty() && base.split('.').all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()));
    valid.then(|| base.to_owned())
}

fn version_parts(version: &str) -> Vec<u32> {
    version.split('.').map(|part| part.parse().unwrap_or(0)).collect()
}

pub fn compare_versions(left: &str, right: &str) -> Ordering {
    let left = version_parts(left);
    let right = version_parts(right);
    let length = left.len().max(right.len());
    for index in 0..length {
        let a = left.get(index).copied().unwrap_or(0);
        let b = right.get(index).copied().unwrap_or(0);
        match a.cmp(&b) {
            Ordering::Equal => continue,
            other => return other,
        }
    }
    Ordering::Equal
}

fn snapshot_key(snapshot: &str) -> Option<(u32, u32, char)> {
    let bytes = snapshot.as_bytes();
    if bytes.len() != 6 || bytes[2] != b'w' {
        return None;
    }
    let year = snapshot.get(0..2)?.parse().ok()?;
    let week = snapshot.get(3..5)?.parse().ok()?;
    let letter = snapshot.chars().nth(5)?;
    letter.is_ascii_lowercase().then_some((year, week, letter))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inspection(software: &str, version: Option<&str>, class_java: Option<u32>) -> JarInspection {
        JarInspection {
            software_id: software.into(),
            software_name: software.into(),
            minecraft_version: version.map(str::to_owned),
            version_confidence: if version.is_some() { Confidence::High } else { Confidence::Unknown },
            version_source: None,
            loader_version: None,
            main_class: None,
            class_file_major: class_java.map(|java| (java + 44) as u16),
            class_file_java: class_java,
            declared_java: None,
            notes: vec![],
        }
    }

    #[test]
    fn resolves_known_versions() {
        let database = CompatibilityDatabase::built_in();
        let cases = [
            ("vanilla", "1.8.9", 8, 8),
            ("paper", "1.16.5", 8, 8),
            ("paper", "1.17.1", 16, 17),
            ("paper", "1.20.4", 17, 17),
            ("paper", "1.20.5", 21, 21),
            ("purpur", "1.21.10", 21, 21),
            ("vanilla", "26.1", 25, 25),
            ("vanilla", "26.3", 25, 25),
            ("vanilla", "24w14a", 21, 21),
            ("vanilla", "21w20a", 16, 17),
            ("vanilla", "26.1-snapshot-2", 25, 25),
            ("forge", "1.12.2", 8, 8),
        ];
        for (software, version, minimum, recommended) in cases {
            let requirement = database.resolve(&inspection(software, Some(version), None));
            assert_eq!(requirement.minimum, minimum, "{software} {version} minimum");
            assert_eq!(requirement.recommended, recommended, "{software} {version} recommended");
        }
        let forge = database.resolve(&inspection("forge", Some("1.12.2"), None));
        assert_eq!(forge.maximum, Some(8));
        assert_eq!(assess(&forge, 17), Suitability::TooNew);
    }

    #[test]
    fn class_files_raise_minimum() {
        let database = CompatibilityDatabase::built_in();
        let requirement = database.resolve(&inspection("custom", None, Some(17)));
        assert_eq!(requirement.minimum, 17);
        assert_eq!(requirement.recommended, 17);
        assert_eq!(requirement.confidence, Confidence::Low);
        let unusual = database.resolve(&inspection("custom", None, Some(22)));
        assert_eq!(unusual.recommended, 25);
    }

    #[test]
    fn chooses_installed_runtime() {
        let database = CompatibilityDatabase::built_in();
        let requirement = database.resolve(&inspection("paper", Some("1.20.4"), None));
        assert_eq!(choose_installed(&requirement, &[8, 21]), Some(21));
        assert_eq!(choose_installed(&requirement, &[8, 17, 21]), Some(17));
        assert_eq!(choose_installed(&requirement, &[8]), None);
        assert_eq!(assess(&requirement, 8), Suitability::TooOld);
        assert_eq!(assess(&requirement, 25), Suitability::Unverified);
    }
}
