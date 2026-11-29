//! # Warehouse SQLite-Backed Zenoh Storage
//!
//! Exposes Zenoh queryable and subscriber endpoints under `{WAREHOUSE_EVT_ID}/db/**`
//! backed by a local SQLite database (`db.sqlite`).

use std::sync::Arc;
use sqlx::{
  sqlite::SqlitePoolOptions,
  Row,
  SqlitePool,
};
use tokio_util::sync::CancellationToken;
use tracing::{
  debug,
  error,
  info,
  warn,
};

use crate::server::warehouse::MODULE_EVT_ID;

pub struct ZenohStorageService {
  pool: SqlitePool,
  session: Arc<zenoh::Session>,
}

impl ZenohStorageService {
  pub async fn init(
    db_path: &str,
    session: Arc<zenoh::Session>,
  ) -> Result<Self, anyhow::Error> {
    info!("Initializing SQLite Zenoh storage at: {db_path}...");

    let pool = SqlitePoolOptions::new()
      .max_connections(5)
      .connect(&format!("sqlite://{db_path}?mode=rwc"))
      .await?;

    sqlx::query(
      "CREATE TABLE IF NOT EXISTS zenoh_kv (
        key TEXT PRIMARY KEY,
        value BLOB NOT NULL
      );"
    )
    .execute(&pool)
    .await?;

    info!("SQLite Zenoh storage schema verified!");
    Ok(Self { pool, session })
  }

  pub async fn run(self, cancellation_token: CancellationToken) {
    let db_key_prefix = format!("{MODULE_EVT_ID}/db/**");
    let queryable = match self.session.declare_queryable(&db_key_prefix).await {
      Ok(q) => q,
      Err(e) => {
        error!("Failed to declare queryable on {db_key_prefix}: {e}");
        return;
      }
    };

    let subscriber = match self.session.declare_subscriber(&db_key_prefix).await {
      Ok(s) => s,
      Err(e) => {
        error!("Failed to declare subscriber on {db_key_prefix}: {e}");
        return;
      }
    };

    info!("Warehouse Zenoh storage active on {db_key_prefix}");

    while !cancellation_token.is_cancelled() {
      tokio::select! {
        _ = cancellation_token.cancelled() => {
          debug!("Shutting down Warehouse Zenoh storage service...");
          break;
        }

        // Handle incoming writes/puts
        sample = subscriber.recv_async() => {
          match sample {
            Ok(sample) => {
              let key_str = sample.key_expr().as_str().to_string();
              let payload_bytes = sample.payload().to_bytes().to_vec();

              if payload_bytes.is_empty() {
                let _ = sqlx::query("DELETE FROM zenoh_kv WHERE key = ?1")
                  .bind(&key_str)
                  .execute(&self.pool)
                  .await;
                debug!("Deleted key from Zenoh storage: {key_str}");
              } else {
                let _ = sqlx::query(
                  "INSERT INTO zenoh_kv (key, value) VALUES (?1, ?2)
                   ON CONFLICT(key) DO UPDATE SET value = excluded.value"
                )
                .bind(&key_str)
                .bind(&payload_bytes)
                .execute(&self.pool)
                .await;
                debug!("Stored key in Zenoh storage: {key_str} ({} bytes)", payload_bytes.len());
              }
            }
            Err(e) => {
              warn!("Subscriber error in Zenoh storage: {e}");
            }
          }
        }

        // Handle incoming queries/gets
        query = queryable.recv_async() => {
          match query {
            Ok(query) => {
              let selector = query.key_expr().as_str().to_string();
              if selector.contains('*') {
                let sql_pattern = selector.replace("**", "%").replace('*', "%");
                if let Ok(rows) = sqlx::query("SELECT key, value FROM zenoh_kv WHERE key LIKE ?1")
                  .bind(&sql_pattern)
                  .fetch_all(&self.pool)
                  .await
                {
                  for row in rows {
                    let key: String = row.get(0);
                    let val: Vec<u8> = row.get(1);
                    let _ = query.reply(&key, val).await;
                  }
                }
              } else {
                if let Ok(Some(row)) = sqlx::query("SELECT value FROM zenoh_kv WHERE key = ?1")
                  .bind(&selector)
                  .fetch_optional(&self.pool)
                  .await
                {
                  let val: Vec<u8> = row.get(0);
                  let _ = query.reply(&selector, val).await;
                }
              }
            }
            Err(e) => {
              warn!("Queryable error in Zenoh storage: {e}");
            }
          }
        }
      }
    }
  }
}
