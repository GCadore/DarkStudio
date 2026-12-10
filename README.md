# DarkOps — Orquestrador Multi-Canal Determinístico (DAG) em Rust

Motor local em Rust para produção em escala de canais dark no YouTube, com execução determinística em DAG, contexto fatiado por etapa, prompt caching explícito (Anthropic `cache_control: ephemeral`), telemetria de custos em SQLite WAL, paralelismo nas etapas de mídia (`5A + 5B + 5C`), checkpoints humanos e painel web em tempo real via SSE.

## Arquitetura

- **Core CLI + Servidor Web (`src/main.rs`, `src/api/`)**: `tokio`, `axum`, `sqlx` (SQLite WAL), `clap`, `tracing`.
- **Motor DAG (`src/engine/`)**: grafo determinístico com disparo paralelo (`tokio::task::JoinSet`), circuit breaker de orçamento (`max_job_cost_usd` e `daily_budget_usd`) e retry limitado a 2 tentativas com exponential backoff.
- **Clientes HTTP diretos (`src/clients/`)**: Anthropic/OpenAI (`tools: []`), Firecrawl, Monid.ai, ElevenLabs (`/with-timestamps` + modo prévia) e Oráculo.
- **Workers locais (`src/workers/` + `workers/`)**: `ffmpeg` (loudnorm 2-pass `-14 LUFS`), pré-processamento Vision `512px` nativo em Rust (`image`), e subprocessos Python padronizados (`--job-dir <path>` -> JSON no `stdout`).
- **Painel Web (`web/`)**: React + Vite + Tailwind com Kanban multi-canal, aprovação de checkpoints, telemetria de custos/cache e feed SSE.

## Uso Rápido

```bash
cp .env.example .env

# Rodar teste completo local em modo dry-run (sem gastar créditos)
cargo run -- --dry-run discover --channel scp-pov
cargo run -- --dry-run approve --job <JOB_ID> --stage ideation --topic "SCP-173"

# Subir API Axum + Painel Web
cd web && npm install && npm run build && cd ..
cargo run -- serve
```

## Endpoints Principais

- `GET /api/channels`
- `GET /api/jobs` / `POST /api/jobs`
- `GET /api/jobs/:id`
- `POST /api/jobs/:id/stages/:stage/approve`
- `POST /api/jobs/:id/stages/:stage/retry`
- `POST /api/channels/:slug/pitfalls`
- `GET /api/events` (SSE)
