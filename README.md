# DarkStudio — Orquestrador Genérico de Agentes, Skills & FileBus em Rust

Motor local em Rust para produção de vídeos em múltiplos canais (agnóstico de nicho), com pipeline em DAG configurável de **Agentes**, **Biblioteca de Skills** com controle estrito de acesso por agente, comunicação exclusiva via **Arquivos (`bus/`)** e **Limpeza Garantida de Contexto** ao final de cada ciclo completo.

## Arquitetura 100% Nativa em Rust

- **Core Engine (`crates/darkops-core`)**:
  - **Canais Genéricos (`channels/<slug>/channel.yaml`)**: crie, edite e gerencie canais para qualquer nicho, com orçamento diário, limite por vídeo, modelo padrão e regras permanentes (`skills/pitfalls.md`).
  - **Agentes Configuráveis (`channels/<slug>/agents.yaml`)**: crie, edite, reordene e conecte agentes em grafo DAG sequencial ou paralelo (`depends_on`), definindo modelo, instruções, checkpoint humano, arquivos lidos/escritos e **skills permitidas (`allowed_skills`)**.
  - **Biblioteca de Skills (`skills/*.md`, `skills/hermes/*.md`, `channels/<slug>/skills/*.md`)**: cada agente recebe exclusivamente as skills explicitamente autorizadas na sua allowlist.
  - **Comunicação Exclusiva por Arquivos (`jobs/<canal>/<ciclo>/bus/`)**: briefing inicial em `bus/00_brief.md`, handoffs explícitos com frontmatter YAML (`from_agent`, `to_agents`, `skills_used`), ponteiros em `inbox/<agente>/`, e auditoria em `bus/handoff_log.jsonl`.
  - **Limpeza Garantida de Contexto (`AgentContextManager`)**: cada execução de agente usa um `session_id` isolado por ciclo; ao concluir ou descartar o ciclo, toda a memória RAM, buffers e arquivos temporários `sessions/*.context.json` são limpos e auditados em `context_cleanup.json` + SQLite (`context_cleared = 1`).
- **Desktop Nativo GPU (`crates/darkops-ui`)**: interface simplificada em **GPUI 0.2.2** com 5 telas diretas: `Produções`, `Agentes`, `Skills`, `Integrações` e `Sistema`.
- **CLI & REST API (`crates/darkops-cli`)**: gerenciamento completo via terminal e servidor Axum + SSE opcional.

## Uso Rápido

```bash
cp .env.example .env

# Abrir o app desktop em GPUI (modo dry-run sem gastar créditos)
cargo run -p darkops-ui -- --dry-run

# Criar um novo canal genérico via CLI
cargo run -p darkops-cli -- channel create --name "Meu Canal" --slug meu-canal

# Listar agentes e skills
cargo run -p darkops-cli -- agents --channel meu-canal
cargo run -p darkops-cli -- skills

# Executar um ciclo completo em dry-run
cargo run -p darkops-cli -- --dry-run run --channel meu-canal --topic "Tema do Vídeo" --brief "Briefing detalhado"

# Verificar ambiente (FFmpeg / Blender / .env)
cargo run -p darkops-cli -- doctor

# Rodar toda a suíte de testes
cargo test --workspace
```
