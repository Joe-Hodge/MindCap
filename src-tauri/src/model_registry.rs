use serde::{Deserialize, Serialize};

const APPROVED_MODELS_JSON: &str = include_str!("../../benchmarks/models/approved-models.json");

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ApprovedModelRegistry {
    pub schema_version: u32,
    pub updated_at: String,
    pub default_role: String,
    pub models: Vec<ApprovedModel>,
    pub release_gates: ReleaseGates,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ApprovedModel {
    pub role: String,
    pub id: String,
    pub status: String,
    pub display_name: String,
    pub filename: String,
    pub family: String,
    pub template: String,
    pub license: String,
    pub repo: String,
    pub source_url: String,
    pub size_gb_estimate: f32,
    pub context_tokens: u32,
    pub evidence: ModelEvidence,
    pub notes: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ModelEvidence {
    pub decision_record: String,
    pub llm_benchmark_manifest: String,
    pub llm_benchmark_result: String,
    pub app_regression_fixture: String,
    pub app_regression_result: String,
    pub manual_acceptance: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ReleaseGates {
    pub default_requires_zero_critical_failures: bool,
    pub default_requires_llm_benchmark_result: bool,
    pub default_requires_app_regression_result: bool,
    pub default_requires_manual_acceptance: bool,
    pub default_requires_commercial_license: bool,
}

pub fn approved_model_registry() -> ApprovedModelRegistry {
    serde_json::from_str(APPROVED_MODELS_JSON)
        .expect("embedded approved model registry must be valid JSON")
}

pub fn approved_model_by_role(role: &str) -> Option<ApprovedModel> {
    approved_model_registry()
        .models
        .into_iter()
        .find(|model| model.role == role)
}

pub fn default_model() -> ApprovedModel {
    let registry = approved_model_registry();
    let default_role = registry.default_role;
    registry
        .models
        .into_iter()
        .find(|model| model.role == default_role)
        .expect("approved model registry must include default role")
}

pub fn default_model_filename() -> String {
    default_model().filename
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn registry_has_required_roles() {
        let registry = approved_model_registry();
        let roles = registry
            .models
            .iter()
            .map(|model| model.role.as_str())
            .collect::<HashSet<_>>();

        for required_role in ["default", "low_resource", "experimental", "rejected"] {
            assert!(
                roles.contains(required_role),
                "missing role {required_role}"
            );
        }
    }

    #[test]
    fn default_model_has_release_evidence_paths() {
        let model = default_model();

        assert_eq!(model.role, "default");
        assert_eq!(model.status, "default_candidate");
        assert_eq!(model.license, "apache-2.0");
        assert!(!model.evidence.decision_record.is_empty());
        assert!(!model.evidence.llm_benchmark_manifest.is_empty());
        assert!(!model.evidence.llm_benchmark_result.is_empty());
        assert!(!model.evidence.app_regression_fixture.is_empty());
    }

    #[test]
    fn registry_contains_gemma_12b_experimental() {
        let registry = approved_model_registry();
        let gemma_12b = registry
            .models
            .iter()
            .find(|model| model.id == "gemma-4-12b-it-q4km");

        assert!(
            gemma_12b.is_some(),
            "Gemma 4 12B IT model 'gemma-4-12b-it-q4km' must be present in the approved models registry"
        );
        let model = gemma_12b.unwrap();
        assert_eq!(model.role, "experimental");
        assert_eq!(model.filename, "gemma-4-12b-it-Q4_K_M.gguf");
        assert_eq!(model.family, "gemma");
        assert_eq!(model.template, "gemma4");
    }
}
