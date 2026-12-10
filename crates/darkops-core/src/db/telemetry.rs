use chrono::Utc;
use sqlx::SqlitePool;

use crate::error::Result;
use crate::models::{NewUsageEntry, StageCostSummary, UsageLedgerRow};

/// Records a usage entry into `usage_ledger` and updates `jobs.total_cost_usd` in a single transaction.
pub async fn record_usage(pool: &SqlitePool, entry: &NewUsageEntry) -> Result<i64> {
    let now = Utc::now().to_rfc3339();
    let mut tx = pool.begin().await?;

    let inserted = sqlx::query(
        r#"
        INSERT INTO usage_ledger (
            job_id, channel_slug, stage, provider, model_or_endpoint,
            input_tokens, cached_tokens, output_tokens, units, cost_usd, created_at
        )
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(&entry.job_id)
    .bind(&entry.channel_slug)
    .bind(&entry.stage)
    .bind(&entry.provider)
    .bind(&entry.model_or_endpoint)
    .bind(entry.input_tokens)
    .bind(entry.cached_tokens)
    .bind(entry.output_tokens)
    .bind(entry.units)
    .bind(entry.cost_usd)
    .bind(&now)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        r#"
        UPDATE jobs
        SET total_cost_usd = total_cost_usd + ?, updated_at = ?
        WHERE id = ?
        "#,
    )
    .bind(entry.cost_usd)
    .bind(&now)
    .bind(&entry.job_id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(inserted.last_insert_rowid())
}

/// Returns total USD cost spent so far on a given job.
pub async fn get_job_total_cost(pool: &SqlitePool, job_id: &str) -> Result<f64> {
    let total: f64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(cost_usd), 0.0) FROM usage_ledger WHERE job_id = ?",
    )
    .bind(job_id)
    .fetch_one(pool)
    .await?;
    Ok(total)
}

/// Returns total USD cost spent today (UTC) by a given channel.
pub async fn get_channel_daily_cost(pool: &SqlitePool, channel_slug: &str) -> Result<f64> {
    let today_prefix = format!("{}T00:00:00", Utc::now().format("%Y-%m-%d"));
    let total: f64 = sqlx::query_scalar(
        r#"
        SELECT COALESCE(SUM(cost_usd), 0.0)
        FROM usage_ledger
        WHERE channel_slug = ? AND created_at >= ?
        "#,
    )
    .bind(channel_slug)
    .bind(&today_prefix)
    .fetch_one(pool)
    .await?;
    Ok(total)
}

/// Aggregated cost & token breakdown per stage/provider for a job.
pub async fn get_job_cost_breakdown(
    pool: &SqlitePool,
    job_id: &str,
) -> Result<Vec<StageCostSummary>> {
    let rows = sqlx::query_as::<_, StageCostSummary>(
        r#"
        SELECT
            stage,
            provider,
            COALESCE(SUM(input_tokens), 0) AS input_tokens,
            COALESCE(SUM(cached_tokens), 0) AS cached_tokens,
            COALESCE(SUM(output_tokens), 0) AS output_tokens,
            COALESCE(SUM(units), 0.0) AS units,
            COALESCE(SUM(cost_usd), 0.0) AS cost_usd
        FROM usage_ledger
        WHERE job_id = ?
        GROUP BY stage, provider
        ORDER BY MIN(id) ASC
        "#,
    )
    .bind(job_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn list_job_usage(pool: &SqlitePool, job_id: &str) -> Result<Vec<UsageLedgerRow>> {
    let rows = sqlx::query_as::<_, UsageLedgerRow>(
        "SELECT * FROM usage_ledger WHERE job_id = ? ORDER BY id ASC",
    )
    .bind(job_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}
