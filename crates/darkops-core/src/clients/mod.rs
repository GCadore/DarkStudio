pub mod elevenlabs;
pub mod firecrawl;
pub mod llm;
pub mod monid;
pub mod oraculo;

pub use elevenlabs::{ElevenLabsClient, TtsResult};
pub use firecrawl::{FirecrawlClient, ScrapeResult};
pub use llm::{LlmClient, LlmRequest, LlmResponse, VisionImage};
pub use monid::{MonidClient, MonidRunResult, MonidWallet};
pub use oraculo::{OraculoClient, YoutubeUploadPayload};

#[derive(Debug, Clone)]
pub struct Clients {
    pub llm: LlmClient,
    pub firecrawl: FirecrawlClient,
    pub monid: MonidClient,
    pub elevenlabs: ElevenLabsClient,
    pub oraculo: OraculoClient,
}

impl Clients {
    pub fn from_runtime(cfg: &crate::models::RuntimeConfig) -> Self {
        Self {
            llm: LlmClient::new(
                cfg.anthropic_api_key.clone(),
                cfg.anthropic_base_url.clone(),
                cfg.openai_api_key.clone(),
                cfg.openai_base_url.clone(),
            )
            .with_provider_routing(
                cfg.llm_provider.clone(),
                cfg.default_model_override.clone(),
            ),
            firecrawl: FirecrawlClient::new(
                cfg.firecrawl_url.clone(),
                cfg.firecrawl_api_key.clone(),
            ),
            monid: MonidClient::new(
                cfg.monid_base_url.clone(),
                cfg.monid_api_key.clone(),
            ),
            elevenlabs: ElevenLabsClient::new(
                cfg.elevenlabs_base_url.clone(),
                cfg.elevenlabs_api_key.clone(),
            ),
            oraculo: OraculoClient::new(
                cfg.oraculo_base_url.clone(),
                cfg.oraculo_api_key.clone(),
            ),
        }
    }
}
