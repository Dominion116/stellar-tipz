//! Supporter tracking: per-creator tip-count, cumulative amount, tier, and top-supporters list.
//!
//! Every time a tip lands on a creator, `record_supporter_tip` should be called.
//! It updates the persistent `SupporterStats` for that (creator, supporter) pair,
//! rebuilds the creator's top-supporters list (capped at `MAX_TOP_SUPPORTERS`), and
//! returns `true` when the #1 spot changed so that the caller can emit the
//! `TopSupporterChanged` event.

use soroban_sdk::{Address, Env, Vec};

use crate::storage;
use crate::types::{SupporterEntry, SupporterStats, SupporterTier};

/// Maximum entries kept in the top-supporters list per creator.
pub const MAX_TOP_SUPPORTERS: u32 = 10;

/// Derive the loyalty tier from a tip count.
pub fn tier_from_count(count: u32) -> SupporterTier {
    if count < 5 {
        SupporterTier::New
    } else if count < 20 {
        SupporterTier::Regular
    } else if count < 50 {
        SupporterTier::Super
    } else {
        SupporterTier::Patron
    }
}

/// Return supporter stats for a (creator, supporter) pair.
///
/// Returns a zeroed-out record (not persisted) when none exists yet.
pub fn get_supporter_stats(env: &Env, creator: &Address, supporter: &Address) -> SupporterStats {
    storage::get_supporter_stats(env, creator, supporter).unwrap_or(SupporterStats {
        supporter: supporter.clone(),
        creator: creator.clone(),
        tip_count: 0,
        total_amount: 0,
        first_tip: 0,
        last_tip: 0,
        tier: SupporterTier::New,
    })
}

/// Return the top-supporters list for `creator`, trimmed to `limit`.
///
/// Passing `limit = 0` returns all stored entries.
pub fn get_top_supporters(env: &Env, creator: &Address, limit: u32) -> Vec<SupporterEntry> {
    let all = storage::get_top_supporters(env, creator);
    if limit == 0 || limit >= all.len() {
        return all;
    }
    let mut result = Vec::new(env);
    let mut i = 0u32;
    for entry in all.iter() {
        if i >= limit {
            break;
        }
        result.push_back(entry);
        i += 1;
    }
    result
}

/// Record a tip from `supporter` to `creator` worth `amount` stroops.
///
/// Updates `SupporterStats` and the creator's top-supporters list.
/// Returns `true` when the #1 supporter address changed.
pub fn record_supporter_tip(env: &Env, creator: &Address, supporter: &Address, amount: i128) -> bool {
    let now = env.ledger().timestamp();

    let mut stats = storage::get_supporter_stats(env, creator, supporter).unwrap_or(SupporterStats {
        supporter: supporter.clone(),
        creator: creator.clone(),
        tip_count: 0,
        total_amount: 0,
        first_tip: now,
        last_tip: now,
        tier: SupporterTier::New,
    });

    if stats.tip_count == 0 {
        stats.first_tip = now;
    }
    stats.last_tip = now;
    stats.tip_count = stats.tip_count.saturating_add(1);
    stats.total_amount = stats.total_amount.saturating_add(amount);
    stats.tier = tier_from_count(stats.tip_count);

    storage::set_supporter_stats(env, &stats);

    update_top_supporters(env, creator, supporter, &stats)
}

/// Rebuild the sorted top-supporters list after a supporter's stats change.
///
/// The existing entry for `supporter` is removed, then the updated entry is
/// merged back in at the correct sorted position (descending `total_amount`),
/// with the list capped at `MAX_TOP_SUPPORTERS` entries.
///
/// Returns `true` when the address at position 0 changes.
fn update_top_supporters(
    env: &Env,
    creator: &Address,
    supporter: &Address,
    stats: &SupporterStats,
) -> bool {
    let old_list = storage::get_top_supporters(env, creator);
    let old_top: Option<Address> = old_list.get(0).map(|e| e.supporter.clone());

    let new_entry = SupporterEntry {
        supporter: supporter.clone(),
        tip_count: stats.tip_count,
        total_amount: stats.total_amount,
        tier: stats.tier.clone(),
    };

    // Build a new sorted list (descending total_amount), capped at MAX_TOP_SUPPORTERS.
    // We skip supporter's old slot and re-insert with updated figures.
    let mut new_list: Vec<SupporterEntry> = Vec::new(env);
    let mut inserted = false;

    for entry in old_list.iter() {
        // Carry over old entry for this supporter as the updated new_entry instead.
        if entry.supporter == *supporter {
            continue;
        }
        // Insert new_entry before the first entry it outranks.
        if !inserted && stats.total_amount >= entry.total_amount {
            inserted = true;
            if new_list.len() < MAX_TOP_SUPPORTERS {
                new_list.push_back(new_entry.clone());
            }
        }
        if new_list.len() < MAX_TOP_SUPPORTERS {
            new_list.push_back(entry);
        }
    }
    // Append at the end when new_entry is weaker than all existing entries.
    if !inserted && new_list.len() < MAX_TOP_SUPPORTERS {
        new_list.push_back(new_entry);
    }

    storage::set_top_supporters(env, creator, &new_list);

    let new_top: Option<Address> = new_list.get(0).map(|e| e.supporter.clone());
    match (old_top, new_top) {
        (Some(old), Some(new)) => old != new,
        (None, Some(_)) => true,
        _ => false,
    }
}
