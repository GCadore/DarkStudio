-- DarkOps initial SQLite schema (WAL mode configured on connection pool)

CREATE TABLE IF NOT EXISTS channels (
    slug TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    config_path TEXT NOT NULL,
    daily_budget_usd REAL NOT NULL DEFAULT 15.0,
    active INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS jobs (
    id TEXT PRIMARY KEY,              -- ex: "scp-pov_20261210_01"
    channel_slug TEXT NOT NULL REFERENCES channels(slug),
    topic TEXT NOT NULL,
    source_url TEXT,
    status TEXT NOT NULL,             -- queued | running | waiting_approval | completed | failed | discarded
    discard_reason TEXT,              -- injetado no ideation/research p/ não repetir erros
    work_dir TEXT NOT NULL,
    total_cost_usd REAL NOT NULL DEFAULT 0.0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS job_stages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    stage TEXT NOT NULL,              -- enum StageId
    status TEXT NOT NULL,             -- pending | running | waiting_approval | approved | failed | skipped
    artifact_path TEXT,
    error_message TEXT,
    attempts INTEGER NOT NULL DEFAULT 0,
    started_at TEXT,
    finished_at TEXT,
    UNIQUE(job_id, stage)
);

CREATE TABLE IF NOT EXISTS usage_ledger (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    channel_slug TEXT NOT NULL,
    stage TEXT NOT NULL,
    provider TEXT NOT NULL,           -- anthropic | openai | monid | elevenlabs | firecrawl
    model_or_endpoint TEXT NOT NULL,
    input_tokens INTEGER DEFAULT 0,
    cached_tokens INTEGER DEFAULT 0,
    output_tokens INTEGER DEFAULT 0,
    units REAL DEFAULT 0.0,           -- caracteres ElevenLabs ou chamadas Monid
    cost_usd REAL NOT NULL,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_jobs_channel_status ON jobs(channel_slug, status);
CREATE INDEX IF NOT EXISTS idx_job_stages_job ON job_stages(job_id);
CREATE INDEX IF NOT EXISTS idx_usage_ledger_job ON usage_ledger(job_id);
CREATE INDEX IF NOT EXISTS idx_usage_ledger_channel_date ON usage_ledger(channel_slug, created_at);
