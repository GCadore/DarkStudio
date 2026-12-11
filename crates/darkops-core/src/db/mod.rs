pub mod telemetry;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::SqlitePool;
use std::str::FromStr;
use std::time::Duration;

use crate::config::ChannelConfig;
use crate::error::{AppError, Result};
use crate::models::{
    ChannelRow, JobRow, JobStageRow, JobStatus, NewUsageEntry, StageCostSummary, StageStatus,
    UsageLedgerRow,
};

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct TopicHistoryEntry {
    pub id: String,
    pub topic: String,
    pub status: String,
    pub discard_reason: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Database {
    pool: SqlitePool,
}

impl Database {
    /// Connects to SQLite with WAL mode, foreign keys ON, and runs embedded migrations.
    pub async fn connect(database_url: &str) -> Result<Self> {
        let options = SqliteConnectOptions::from_str(database_url)
            .map_err(|e| AppError::Config(format!("SQLite URL inválida '{database_url}': {e}")))?
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(5));

        let pool = SqlitePoolOptions::new()
            .max_connections(8)
            .connect_with(options)
            .await?;

        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .map_err(|e| AppError::Internal(format!("Falha ao executar migrations: {e}")))?;

        Ok(Self { pool })
    }

    /// Creates an isolated in-memory SQLite database for tests.
    pub async fn connect_in_memory() -> Result<Self> {
        let options = SqliteConnectOptions::from_str("sqlite::memory:")
            .map_err(|e| AppError::Internal(e.to_string()))?
            .foreign_keys(true);

        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await?;

        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .map_err(|e| AppError::Internal(format!("Falha ao executar migrations: {e}")))?;

        Ok(Self { pool })
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    pub async fn sync_channel(&self, cfg: &ChannelConfig, config_path: &str) -> Result<()> {
        sqlx::query(
            r#"
            INSERT INTO channels (slug, name, config_path, daily_budget_usd, active)
            VALUES (?, ?, ?, ?, 1)
            ON CONFLICT(slug) DO UPDATE SET
                name = excluded.name,
                config_path = excluded.config_path,
                daily_budget_usd = excluded.daily_budget_usd,
                active = 1
            "#,
        )
        .bind(&cfg.slug)
        .bind(&cfg.name)
        .bind(config_path)
        .bind(cfg.daily_budget_usd)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn list_channels(&self) -> Result<Vec<ChannelRow>> {
        let rows = sqlx::query_as::<_, ChannelRow>(
            "SELECT slug, name, config_path, daily_budget_usd, active FROM channels ORDER BY slug ASC",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    pub async fn get_channel(&self, slug: &str) -> Result<ChannelRow> {
        sqlx::query_as::<_, ChannelRow>(
            "SELECT slug, name, config_path, daily_budget_usd, active FROM channels WHERE slug = ?",
        )
        .bind(slug)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("Canal '{slug}' não encontrado")))
    }

    pub async fn delete_channel(&self, slug: &str) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM jobs WHERE channel_slug = ?")
            .bind(slug)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM channels WHERE slug = ?")
            .bind(slug)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn create_job(
        &self,
        id: &str,
        channel_slug: &str,
        topic: &str,
        brief: Option<&str>,
        source_url: Option<&str>,
        work_dir: &str,
        stage_ids: &[String],
    ) -> Result<JobRow> {
        let now = Utc::now().to_rfc3339();
        let mut tx = self.pool.begin().await?;

        sqlx::query(
            r#"
            INSERT INTO jobs (
                id, channel_slug, topic, brief, source_url, status, discard_reason,
                work_dir, total_cost_usd, context_cleared, context_cleared_at, created_at, updated_at
            )
            VALUES (?, ?, ?, ?, ?, ?, NULL, ?, 0.0, 0, NULL, ?, ?)
            "#,
        )
        .bind(id)
        .bind(channel_slug)
        .bind(topic)
        .bind(brief)
        .bind(source_url)
        .bind(JobStatus::Queued.as_str())
        .bind(work_dir)
        .bind(&now)
        .bind(&now)
        .execute(&mut *tx)
        .await?;

        for stage_id in stage_ids {
            sqlx::query(
                r#"
                INSERT INTO job_stages (job_id, stage, status, attempts)
                VALUES (?, ?, ?, 0)
                "#,
            )
            .bind(id)
            .bind(stage_id)
            .bind(StageStatus::Pending.as_str())
            .execute(&mut *tx)
            .await?;
        }

        tx.commit().await?;
        self.get_job(id).await
    }

    pub async fn mark_job_context_cleared(&self, job_id: &str, cleared_at: &str) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "UPDATE jobs SET context_cleared = 1, context_cleared_at = ?, updated_at = ? WHERE id = ?",
        )
        .bind(cleared_at)
        .bind(&now)
        .bind(job_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn get_job(&self, job_id: &str) -> Result<JobRow> {
        sqlx::query_as::<_, JobRow>("SELECT * FROM jobs WHERE id = ?")
            .bind(job_id)
            .fetch_optional(&self.pool)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("Job '{job_id}' não encontrado")))
    }

    pub async fn list_jobs(&self, channel_slug: Option<&str>) -> Result<Vec<JobRow>> {
        let rows = match channel_slug {
            Some(slug) => {
                sqlx::query_as::<_, JobRow>(
                    "SELECT * FROM jobs WHERE channel_slug = ? ORDER BY created_at DESC",
                )
                .bind(slug)
                .fetch_all(&self.pool)
                .await?
            }
            None => {
                sqlx::query_as::<_, JobRow>("SELECT * FROM jobs ORDER BY created_at DESC")
                    .fetch_all(&self.pool)
                    .await?
            }
        };
        Ok(rows)
    }

    pub async fn update_job_status(&self, job_id: &str, status: JobStatus) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        sqlx::query("UPDATE jobs SET status = ?, updated_at = ? WHERE id = ?")
            .bind(status.as_str())
            .bind(&now)
            .bind(job_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn update_job_topic_and_source(
        &self,
        job_id: &str,
        topic: &str,
        source_url: Option<&str>,
    ) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "UPDATE jobs SET topic = ?, source_url = COALESCE(?, source_url), updated_at = ? WHERE id = ?",
        )
        .bind(topic)
        .bind(source_url)
        .bind(&now)
        .bind(job_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn discard_job(&self, job_id: &str, reason: &str) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "UPDATE jobs SET status = ?, discard_reason = ?, updated_at = ? WHERE id = ?",
        )
        .bind(JobStatus::Discarded.as_str())
        .bind(reason)
        .bind(&now)
        .bind(job_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn list_topic_history(
        &self,
        channel_slug: &str,
        limit: i64,
    ) -> Result<Vec<TopicHistoryEntry>> {
        let rows = sqlx::query_as::<_, TopicHistoryEntry>(
            r#"
            SELECT id, topic, status, discard_reason
            FROM jobs
            WHERE channel_slug = ? AND topic != ''
            ORDER BY created_at DESC
            LIMIT ?
            "#,
        )
        .bind(channel_slug)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    pub async fn list_job_stages(&self, job_id: &str) -> Result<Vec<JobStageRow>> {
        let rows = sqlx::query_as::<_, JobStageRow>(
            "SELECT * FROM job_stages WHERE job_id = ? ORDER BY id ASC",
        )
        .bind(job_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    pub async fn get_job_stage(&self, job_id: &str, stage: &str) -> Result<JobStageRow> {
        sqlx::query_as::<_, JobStageRow>(
            "SELECT * FROM job_stages WHERE job_id = ? AND stage = ?",
        )
        .bind(job_id)
        .bind(stage)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| {
            AppError::NotFound(format!(
                "Etapa/Agente '{}' não encontrado para job '{}'",
                stage, job_id
            ))
        })
    }

    pub async fn mark_stage_running(&self, job_id: &str, stage: &str) -> Result<i64> {
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            r#"
            UPDATE job_stages
            SET status = ?, attempts = attempts + 1, started_at = ?, error_message = NULL
            WHERE job_id = ? AND stage = ?
            "#,
        )
        .bind(StageStatus::Running.as_str())
        .bind(&now)
        .bind(job_id)
        .bind(stage)
        .execute(&self.pool)
        .await?;

        let row = self.get_job_stage(job_id, stage).await?;
        Ok(row.attempts)
    }

    pub async fn mark_stage_waiting_approval(
        &self,
        job_id: &str,
        stage: &str,
        artifact_path: Option<&str>,
        message: Option<&str>,
    ) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            r#"
            UPDATE job_stages
            SET status = ?, artifact_path = COALESCE(?, artifact_path), error_message = ?, finished_at = ?
            WHERE job_id = ? AND stage = ?
            "#,
        )
        .bind(StageStatus::WaitingApproval.as_str())
        .bind(artifact_path)
        .bind(message)
        .bind(&now)
        .bind(job_id)
        .bind(stage)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn mark_stage_approved(
        &self,
        job_id: &str,
        stage: &str,
        artifact_path: Option<&str>,
    ) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            r#"
            UPDATE job_stages
            SET status = ?, artifact_path = COALESCE(?, artifact_path), error_message = NULL, finished_at = ?
            WHERE job_id = ? AND stage = ?
            "#,
        )
        .bind(StageStatus::Approved.as_str())
        .bind(artifact_path)
        .bind(&now)
        .bind(job_id)
        .bind(stage)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn mark_stage_skipped(&self, job_id: &str, stage: &str) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            r#"
            UPDATE job_stages
            SET status = ?, error_message = NULL, finished_at = ?
            WHERE job_id = ? AND stage = ?
            "#,
        )
        .bind(StageStatus::Skipped.as_str())
        .bind(&now)
        .bind(job_id)
        .bind(stage)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn mark_stage_failed(&self, job_id: &str, stage: &str, error: &str) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            r#"
            UPDATE job_stages
            SET status = ?, error_message = ?, finished_at = ?
            WHERE job_id = ? AND stage = ?
            "#,
        )
        .bind(StageStatus::Failed.as_str())
        .bind(error)
        .bind(&now)
        .bind(job_id)
        .bind(stage)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn reset_stage_for_retry(&self, job_id: &str, stage: &str) -> Result<()> {
        sqlx::query(
            r#"
            UPDATE job_stages
            SET status = ?, error_message = NULL, attempts = 0, finished_at = NULL
            WHERE job_id = ? AND stage = ?
            "#,
        )
        .bind(StageStatus::Pending.as_str())
        .bind(job_id)
        .bind(stage)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    // Telemetry wrappers
    pub async fn record_usage(&self, entry: &NewUsageEntry) -> Result<i64> {
        telemetry::record_usage(&self.pool, entry).await
    }

    pub async fn get_job_total_cost(&self, job_id: &str) -> Result<f64> {
        telemetry::get_job_total_cost(&self.pool, job_id).await
    }

    pub async fn get_channel_daily_cost(&self, channel_slug: &str) -> Result<f64> {
        telemetry::get_channel_daily_cost(&self.pool, channel_slug).await
    }

    pub async fn get_job_cost_breakdown(&self, job_id: &str) -> Result<Vec<StageCostSummary>> {
        telemetry::get_job_cost_breakdown(&self.pool, job_id).await
    }

    pub async fn list_job_usage(&self, job_id: &str) -> Result<Vec<UsageLedgerRow>> {
        telemetry::list_job_usage(&self.pool, job_id).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn db_creates_job_with_all_stages_and_tracks_usage() {
        let db = Database::connect_in_memory().await.unwrap();
        sqlx::query(
            "INSERT INTO channels (slug, name, config_path, daily_budget_usd, active) VALUES ('canal-a', 'Canal A', 'channels/canal-a/channel.yaml', 15.0, 1)",
        )
        .execute(db.pool())
        .await
        .unwrap();

        let stage_ids = vec!["pesquisador".to_string(), "roteirista".to_string()];
        let job = db
            .create_job(
                "canal-a_20261210_01",
                "canal-a",
                "Tema genérico",
                Some("Brief inicial do ciclo"),
                None,
                "jobs/canal-a/canal-a_20261210_01",
                &stage_ids,
            )
            .await
            .unwrap();
        assert_eq!(job.status, "queued");
        assert_eq!(job.context_cleared, 0);

        let stages = db.list_job_stages(&job.id).await.unwrap();
        assert_eq!(stages.len(), 2);

        db.record_usage(&NewUsageEntry {
            job_id: job.id.clone(),
            channel_slug: "canal-a".into(),
            stage: "pesquisador".into(),
            provider: "anthropic".into(),
            model_or_endpoint: "claude-sonnet-4-6".into(),
            input_tokens: 1000,
            cached_tokens: 800,
            output_tokens: 500,
            units: 0.0,
            cost_usd: 0.125,
        })
        .await
        .unwrap();

        let updated = db.get_job(&job.id).await.unwrap();
        assert!((updated.total_cost_usd - 0.125).abs() < 1e-6);
        assert!((db.get_channel_daily_cost("canal-a").await.unwrap() - 0.125).abs() < 1e-6);
    }
}
