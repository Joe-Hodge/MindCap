use serde::Serialize;

#[derive(Serialize)]
pub struct TierInfo {
    pub id: String,
    pub name: String,
    pub model_name: String,
    pub gguf_filename: String,
    pub description: String,
    pub selected: bool,
}

#[derive(Serialize)]
pub struct UsageStatus {
    pub name: String,
    pub model_name: String,
    pub used: u32,
    pub chat_used: u32,
    pub limit: u32,
    pub byok: bool,
    pub tier: String,
}

pub fn get_all_tiers(config: &serde_json::Value) -> Vec<TierInfo> {
    let selected = config
        .get("ai_model")
        .and_then(|a| a.get("tier"))
        .and_then(|t| t.as_str())
        .unwrap_or("advanced");
    let default_model = crate::model_registry::approved_model_by_role("default")
        .expect("approved model registry must include default role");
    let low_resource_model = crate::model_registry::approved_model_by_role("low_resource")
        .expect("approved model registry must include low_resource role");

    vec![
        TierInfo {
            id: "standard".into(),
            name: "Standard".into(),
            model_name: low_resource_model.display_name,
            gguf_filename: low_resource_model.filename,
            description: "Fastest, great for quick syncs".into(),
            selected: selected == "standard",
        },
        TierInfo {
            id: "advanced".into(),
            name: "Advanced".into(),
            model_name: default_model.display_name.clone(),
            gguf_filename: default_model.filename.clone(),
            description: "Best balance of speed and quality".into(),
            selected: selected == "advanced",
        },
        TierInfo {
            id: "performance".into(),
            name: "Performance".into(),
            model_name: default_model.display_name,
            gguf_filename: default_model.filename,
            description: "Highest quality, slower on CPU".into(),
            selected: selected == "performance",
        },
    ]
}

pub fn get_usage_status(config: &serde_json::Value) -> UsageStatus {
    let tier = config
        .get("ai_model")
        .and_then(|a| a.get("tier"))
        .and_then(|t| t.as_str())
        .unwrap_or("advanced");
    let tiers = get_all_tiers(config);
    let current = tiers.iter().find(|t| t.id == tier).unwrap_or(&tiers[1]);
    let used = config
        .get("ai_model")
        .and_then(|a| a.get("usage"))
        .and_then(|u| u.get("count"))
        .and_then(|c| c.as_u64())
        .unwrap_or(0) as u32;
    let chat_used = config
        .get("ai_model")
        .and_then(|a| a.get("usage"))
        .and_then(|u| u.get("chat_count"))
        .and_then(|c| c.as_u64())
        .unwrap_or(0) as u32;

    UsageStatus {
        name: current.name.clone(),
        model_name: current.model_name.clone(),
        used,
        chat_used,
        limit: 999,
        byok: false,
        tier: tier.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advanced_tier_reports_gemma_target() {
        let config = serde_json::json!({
            "ai_model": { "tier": "advanced" }
        });

        let status = get_usage_status(&config);

        assert_eq!(status.model_name, "Gemma 4 E4B IT");
        assert_eq!(status.tier, "advanced");
    }

    #[test]
    fn usage_advanced_tier_matches_registry_default() {
        let registry_default = crate::model_registry::approved_model_by_role("default")
            .expect("default model must be registered");
        let tiers = get_all_tiers(&serde_json::json!({}));
        let advanced = tiers
            .iter()
            .find(|tier| tier.id == "advanced")
            .expect("advanced tier should exist");

        assert_eq!(advanced.gguf_filename, registry_default.filename);
        assert_eq!(advanced.model_name, registry_default.display_name);
    }

    #[test]
    fn tiers_do_not_default_to_retired_qwen_labels() {
        let tiers = get_all_tiers(&serde_json::json!({}));

        assert!(tiers
            .iter()
            .any(|tier| tier.gguf_filename == "gemma-4-E4B-it-Q4_K_M.gguf"));
        assert!(!tiers
            .iter()
            .any(|tier| tier.model_name.contains("Qwen 3.5")));
    }
}
