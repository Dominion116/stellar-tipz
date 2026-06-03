//! Tests for per-creator supporter tracking, tier calculation, and top-supporters ranking.

#![cfg(test)]

use soroban_sdk::{
    testutils::{Address as _, Ledger as _},
    token, Address, Env, Map, String, Symbol,
};

use crate::types::{Profile, SupporterTier, VerificationStatus, VerificationType};
use crate::TipzContract;
use crate::TipzContractClient;

// ── Test harness ──────────────────────────────────────────────────────────────

fn setup() -> (
    Env,
    TipzContractClient<'static>,
    Address, // creator
    Address, // tipper_a
    Address, // tipper_b
    Address, // tipper_c
) {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register_contract(None, TipzContract);
    let client = TipzContractClient::new(&env, &contract_id);

    let token_admin = Address::generate(&env);
    let token_contract = env.register_stellar_asset_contract_v2(token_admin.clone());
    let token_address = token_contract.address();
    let sac = token::StellarAssetClient::new(&env, &token_address);

    let admin = Address::generate(&env);
    let fee_collector = Address::generate(&env);
    client.initialize(&admin, &fee_collector, &0, &token_address);

    let creator = Address::generate(&env);
    let now = env.ledger().timestamp();

    use crate::storage::DataKey;
    env.as_contract(&contract_id, || {
        let profile = Profile {
            owner: creator.clone(),
            username: String::from_str(&env, "creator1"),
            display_name: String::from_str(&env, "Creator One"),
            bio: String::from_str(&env, ""),
            website: String::from_str(&env, ""),
            image_url: String::from_str(&env, ""),
            social_links: Map::<Symbol, String>::new(&env),
            x_handle: String::from_str(&env, ""),
            x_followers: 0,
            x_engagement_avg: 0,
            credit_score: 40,
            total_tips_received: 0,
            total_tips_count: 0,
            balance: 0,
            registered_at: now,
            updated_at: now,
            verification: VerificationStatus {
                is_verified: false,
                verification_type: VerificationType::Unverified,
                verified_at: None,
                revoked_at: None,
            },
            domain: String::from_str(&env, ""),
            domain_verified: false,
            domain_verified_at: None,
            custom_min_tip: None,
        };
        env.storage()
            .persistent()
            .set(&DataKey::Profile(creator.clone()), &profile);
        env.storage().persistent().set(
            &DataKey::UsernameToAddress(String::from_str(&env, "creator1")),
            &creator,
        );
    });

    let tipper_a = Address::generate(&env);
    let tipper_b = Address::generate(&env);
    let tipper_c = Address::generate(&env);

    for tipper in [&tipper_a, &tipper_b, &tipper_c] {
        sac.mint(tipper, &1_000_000_000);
    }

    (env, client, creator, tipper_a, tipper_b, tipper_c)
}

fn tip(env: &Env, client: &TipzContractClient<'static>, tipper: &Address, creator: &Address, amount: i128) {
    let msg = String::from_str(env, "");
    client.send_tip(tipper, creator, &amount, &msg, &false, &false);
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[test]
fn test_supporter_tracking() {
    let (env, client, creator, tipper_a, _, _) = setup();

    for _ in 0..5 {
        tip(&env, &client, &tipper_a, &creator, 100);
    }

    let stats = client.get_supporter_stats(&creator, &tipper_a);
    assert_eq!(stats.tip_count, 5);
    assert_eq!(stats.total_amount, 500);
    assert_eq!(stats.tier, SupporterTier::Regular);
}

#[test]
fn test_tier_new() {
    let (env, client, creator, tipper_a, _, _) = setup();

    tip(&env, &client, &tipper_a, &creator, 50);
    let stats = client.get_supporter_stats(&creator, &tipper_a);
    assert_eq!(stats.tip_count, 1);
    assert_eq!(stats.tier, SupporterTier::New);
}

#[test]
fn test_tier_super() {
    let (env, client, creator, tipper_a, _, _) = setup();

    for _ in 0..20 {
        tip(&env, &client, &tipper_a, &creator, 10);
    }
    let stats = client.get_supporter_stats(&creator, &tipper_a);
    assert_eq!(stats.tip_count, 20);
    assert_eq!(stats.tier, SupporterTier::Super);
}

#[test]
fn test_tier_patron() {
    let (env, client, creator, tipper_a, _, _) = setup();

    for _ in 0..50 {
        tip(&env, &client, &tipper_a, &creator, 5);
    }
    let stats = client.get_supporter_stats(&creator, &tipper_a);
    assert_eq!(stats.tip_count, 50);
    assert_eq!(stats.tier, SupporterTier::Patron);
}

#[test]
fn test_first_and_last_tip_timestamps() {
    let (env, client, creator, tipper_a, _, _) = setup();

    env.ledger().set_timestamp(1000);
    tip(&env, &client, &tipper_a, &creator, 100);

    env.ledger().set_timestamp(2000);
    tip(&env, &client, &tipper_a, &creator, 100);

    let stats = client.get_supporter_stats(&creator, &tipper_a);
    assert_eq!(stats.first_tip, 1000);
    assert_eq!(stats.last_tip, 2000);
}

#[test]
fn test_top_supporters_ranked() {
    let (env, client, creator, tipper_a, tipper_b, tipper_c) = setup();

    tip(&env, &client, &tipper_a, &creator, 100);
    tip(&env, &client, &tipper_b, &creator, 300);
    tip(&env, &client, &tipper_c, &creator, 200);

    let top = client.get_top_supporters(&creator, &3);
    assert_eq!(top.len(), 3);
    assert!(top.get(0).unwrap().total_amount >= top.get(1).unwrap().total_amount);
    assert!(top.get(1).unwrap().total_amount >= top.get(2).unwrap().total_amount);
    assert_eq!(top.get(0).unwrap().supporter, tipper_b);
    assert_eq!(top.get(1).unwrap().supporter, tipper_c);
    assert_eq!(top.get(2).unwrap().supporter, tipper_a);
}

#[test]
fn test_top_supporters_limit() {
    let (env, client, creator, tipper_a, tipper_b, tipper_c) = setup();

    tip(&env, &client, &tipper_a, &creator, 100);
    tip(&env, &client, &tipper_b, &creator, 200);
    tip(&env, &client, &tipper_c, &creator, 300);

    let top = client.get_top_supporters(&creator, &2);
    assert_eq!(top.len(), 2);
}

#[test]
fn test_top_supporters_updates_on_retip() {
    let (env, client, creator, tipper_a, tipper_b, _) = setup();

    tip(&env, &client, &tipper_b, &creator, 100);
    tip(&env, &client, &tipper_a, &creator, 50);

    let top = client.get_top_supporters(&creator, &2);
    assert_eq!(top.get(0).unwrap().supporter, tipper_b);

    // tipper_a overtakes with a large tip.
    tip(&env, &client, &tipper_a, &creator, 200);

    let top = client.get_top_supporters(&creator, &2);
    assert_eq!(top.get(0).unwrap().supporter, tipper_a);
    assert_eq!(top.get(0).unwrap().total_amount, 250);
}

#[test]
fn test_supporter_stats_default_when_no_tips() {
    let (_, client, creator, tipper_a, _, _) = setup();

    let stats = client.get_supporter_stats(&creator, &tipper_a);
    assert_eq!(stats.tip_count, 0);
    assert_eq!(stats.total_amount, 0);
    assert_eq!(stats.tier, SupporterTier::New);
}

#[test]
fn test_top_supporters_empty_before_any_tip() {
    let (_, client, creator, _, _, _) = setup();

    let top = client.get_top_supporters(&creator, &10);
    assert_eq!(top.len(), 0);
}
