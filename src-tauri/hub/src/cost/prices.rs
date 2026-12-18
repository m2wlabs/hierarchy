//! Model price table (micro-USD per million tokens).

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::json;

use crate::Hub;
use crate::audit::{self, AuditEntry};
use crate::error::{HubError, HubResult};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PriceRow {
    pub provider: String,
    pub model: String,
    pub input_micro_usd_per_mtok: i64,
    pub output_micro_usd_per_mtok: i64,
    pub cached_input_micro_usd_per_mtok: Option<i64>,
    pub effective_from: i64,
}

/// Latest price effective at `now` for a provider/model pair.
pub fn price_for(
    conn: &Connection,
    provider: &str,
    model: &str,
    now: i64,
) -> HubResult<Option<PriceRow>> {
    Ok(conn
        .query_row(
            "SELECT provider, model, input_micro_usd_per_mtok, output_micro_usd_per_mtok,
                    cached_input_micro_usd_per_mtok, effective_from
             FROM price_table
             WHERE provider = ?1 AND model = ?2 AND effective_from <= ?3
             ORDER BY effective_from DESC LIMIT 1",
            params![provider, model, now],
            |row| {
                Ok(PriceRow {
                    provider: row.get(0)?,
                    model: row.get(1)?,
                    input_micro_usd_per_mtok: row.get(2)?,
                    output_micro_usd_per_mtok: row.get(3)?,
                    cached_input_micro_usd_per_mtok: row.get(4)?,
                    effective_from: row.get(5)?,
                })
            },
        )
        .optional()?)
}

pub fn price_table_list(conn: &Connection) -> HubResult<Vec<PriceRow>> {
    let mut stmt = conn.prepare(
        "SELECT provider, model, input_micro_usd_per_mtok, output_micro_usd_per_mtok,
                cached_input_micro_usd_per_mtok, effective_from
         FROM price_table ORDER BY provider, model, effective_from DESC",
    )?;
    let rows = stmt
        .query_map([], |row| {
            Ok(PriceRow {
                provider: row.get(0)?,
                model: row.get(1)?,
                input_micro_usd_per_mtok: row.get(2)?,
                output_micro_usd_per_mtok: row.get(3)?,
                cached_input_micro_usd_per_mtok: row.get(4)?,
                effective_from: row.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Add a price row effective now (human action).
/// All price rows (hub-level wrapper around [`price_table_list`]).
pub fn price_table_rows(hub: &Hub) -> HubResult<Vec<PriceRow>> {
    hub.db().read(price_table_list)
}

pub fn price_table_set(hub: &Hub, price: PriceRow) -> HubResult<()> {
    if price.input_micro_usd_per_mtok < 0 || price.output_micro_usd_per_mtok < 0 {
        return Err(HubError::InvalidInput {
            field: Some("price".into()),
            message: "prices must not be negative".into(),
        });
    }
    let now = hub.clock().now_ms();
    hub.db().write(|tx| {
        tx.execute(
            "INSERT INTO price_table
                (provider, model, input_micro_usd_per_mtok, output_micro_usd_per_mtok,
                 cached_input_micro_usd_per_mtok, effective_from)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(provider, model, effective_from) DO UPDATE SET
                input_micro_usd_per_mtok = excluded.input_micro_usd_per_mtok,
                output_micro_usd_per_mtok = excluded.output_micro_usd_per_mtok,
                cached_input_micro_usd_per_mtok = excluded.cached_input_micro_usd_per_mtok",
            params![
                price.provider,
                price.model,
                price.input_micro_usd_per_mtok,
                price.output_micro_usd_per_mtok,
                price.cached_input_micro_usd_per_mtok,
                now
            ],
        )?;
        audit::append(
            tx,
            AuditEntry::new(
                now,
                crate::audit::ActorType::Human,
                "price_table.updated",
                "price",
            )
            .payload(json!({ "provider": price.provider, "model": price.model })),
        )?;
        Ok(())
    })
}

/// Compute cost in micro-USD: tokens x price / 1e6, floored per component.
pub fn compute_cost(
    price: &PriceRow,
    input_tokens: i64,
    output_tokens: i64,
    cached_tokens: i64,
) -> i64 {
    let input = i128::from(input_tokens) * i128::from(price.input_micro_usd_per_mtok);
    let output = i128::from(output_tokens) * i128::from(price.output_micro_usd_per_mtok);
    let cached =
        i128::from(cached_tokens) * i128::from(price.cached_input_micro_usd_per_mtok.unwrap_or(0));
    let total = (input + output + cached) / 1_000_000;
    total as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn price() -> PriceRow {
        PriceRow {
            provider: "p".into(),
            model: "m".into(),
            input_micro_usd_per_mtok: 3_000_000,   // $3 / Mtok
            output_micro_usd_per_mtok: 15_000_000, // $15 / Mtok
            cached_input_micro_usd_per_mtok: Some(300_000),
            effective_from: 0,
        }
    }

    #[test]
    fn cost_math_is_integer() {
        // 1M input tokens at $3/M = $3 = 3_000_000 micro-USD.
        assert_eq!(compute_cost(&price(), 1_000_000, 0, 0), 3_000_000);
        // 1000 output tokens = 1000 * 15 = 15_000 micro-USD.
        assert_eq!(compute_cost(&price(), 0, 1_000, 0), 15_000);
        assert_eq!(compute_cost(&price(), 0, 0, 1_000_000), 300_000);
        // Flooring, not rounding.
        assert_eq!(compute_cost(&price(), 1, 0, 0), 3);
        assert_eq!(compute_cost(&price(), 0, 0, 0), 0);
    }
}
