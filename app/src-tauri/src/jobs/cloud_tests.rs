use serde_json::json;

use super::*;

/// What a scan could ask about.
pub(in crate::jobs) fn question(job: JobId) -> CloudConfirmationDto {
    CloudConfirmationDto::new(job, &preview(ANTHROPIC_PROVIDER), "", true)
}

fn preview(provider: &str) -> RequestPreview {
    RequestPreview {
        provider: provider.to_owned(),
        model: "m".to_owned(),
        is_local: false,
        item_count: 143,
        peek_count: 2,
        sample: vec![json!({ "id": "0123456789abcdef" })],
        total_bytes_to_send: 217_000,
        est_cost_usd: Some(0.04),
    }
}

#[test]
fn the_question_names_the_computer_that_gets_the_data() {
    let job = JobId::nil();
    let host = |provider, endpoint| {
        CloudConfirmationDto::new(job, &preview(provider), endpoint, true).host
    };
    assert_eq!(host("anthropic", "http://10.0.0.5:1"), "api.anthropic.com");
    assert_eq!(host("ollama", " http://10.0.0.5:11434/ "), "10.0.0.5");
    assert_eq!(host("openai_compat", "https://ai.example/v1"), "ai.example");
}

#[test]
fn the_question_has_the_numbers_and_the_sample_of_the_preview() {
    assert_eq!(
        serde_json::to_value(question(JobId::nil())).unwrap(),
        json!({
            "job": JobId::nil(),
            "provider": "anthropic",
            "model": "m",
            "host": "api.anthropic.com",
            "item_count": 143,
            "peek_count": 2,
            "total_bytes": 217_000,
            "est_cost_usd": 0.04,
            "sample": [{ "id": "0123456789abcdef" }],
            "can_remember": true,
        })
    );
}
