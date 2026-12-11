#[path = "support/mod.rs"]
mod support;

use storylet_engine::{Authority, RunAction};

fn unchanged(run: &storylet_engine::RunKernel, before: &[u8]) {
    assert_eq!(serde_json::to_vec(run).unwrap(), before);
}

#[test]
fn unknown_actor_rejects_without_mutation() {
    let (content, mut run) = support::actions::start();
    let before = serde_json::to_vec(&run).unwrap();
    let p = support::actions::proposal(&run, 999, RunAction::Wait, "unknown");
    assert!(
        run.propose(&content, Authority::Human { seat: 0 }, p)
            .is_err()
    );
    unchanged(&run, &before);
}

#[test]
fn wrong_authority_rejects_without_mutation() {
    let (content, mut run) = support::actions::start();
    let before = serde_json::to_vec(&run).unwrap();
    let p = support::actions::proposal(&run, 0, RunAction::Wait, "wrong-seat");
    assert!(
        run.propose(&content, Authority::Human { seat: 8 }, p)
            .is_err()
    );
    unchanged(&run, &before);
}

#[test]
fn policy_cannot_drive_human_seat() {
    let (content, mut run) = support::actions::start();
    let before = serde_json::to_vec(&run).unwrap();
    let p = support::actions::proposal(&run, 0, RunAction::Wait, "policy-human");
    assert!(run.propose(&content, Authority::Policy, p).is_err());
    unchanged(&run, &before);
}

#[test]
fn stale_revision_rejects_without_mutation() {
    let (content, mut run) = support::actions::start();
    let before = serde_json::to_vec(&run).unwrap();
    let mut p = support::actions::proposal(&run, 0, RunAction::Wait, "stale");
    p.expected_revision += 1;
    assert!(
        run.propose(&content, Authority::Human { seat: 0 }, p)
            .is_err()
    );
    unchanged(&run, &before);
}

#[test]
fn unavailable_action_rejects_without_mutation() {
    let (content, mut run) = support::actions::start();
    let before = serde_json::to_vec(&run).unwrap();
    let p = support::actions::proposal(
        &run,
        0,
        RunAction::Choose {
            node_guid: u32::MAX,
            output_pin: u16::MAX,
        },
        "unavailable",
    );
    assert!(
        run.propose(&content, Authority::Human { seat: 0 }, p)
            .is_err()
    );
    unchanged(&run, &before);
}

#[test]
fn disconnected_move_rejects_without_mutation() {
    let (content, mut run) = support::actions::start();
    let before = serde_json::to_vec(&run).unwrap();
    let p = support::actions::proposal(&run, 0, RunAction::Move { to: u16::MAX }, "disconnected");
    assert!(
        run.propose(&content, Authority::Human { seat: 0 }, p)
            .is_err()
    );
    unchanged(&run, &before);
}

#[test]
fn overlarge_transfer_rejects_without_mutation() {
    let (content, mut run) = support::actions::start();
    let before = serde_json::to_vec(&run).unwrap();
    let p = support::actions::proposal(
        &run,
        0,
        RunAction::Transfer {
            to: 1,
            resource: 20,
            amount: 2,
        },
        "overlarge",
    );
    assert!(
        run.propose(&content, Authority::Human { seat: 0 }, p)
            .is_err()
    );
    unchanged(&run, &before);
}

#[test]
fn teller_cannot_share_unknown_fact() {
    let (content, mut run) = support::actions::start();
    let fact = content.registry.id("fact.logbook").unwrap();
    let before = serde_json::to_vec(&run).unwrap();
    let p = support::actions::proposal(&run, 0, RunAction::Tell { to: 1, fact }, "unknown-fact");
    assert!(
        run.propose(&content, Authority::Human { seat: 0 }, p)
            .is_err()
    );
    unchanged(&run, &before);
}

#[test]
fn idempotency_key_cannot_be_reused_for_another_body() {
    let (content, mut run) = support::actions::start();
    support::actions::submit(&mut run, &content, 0, RunAction::Wait, "same").unwrap();
    let before = serde_json::to_vec(&run).unwrap();
    let p = support::actions::proposal(&run, 0, RunAction::Move { to: u16::MAX }, "same");
    assert!(
        run.propose(&content, Authority::Human { seat: 0 }, p)
            .is_err()
    );
    unchanged(&run, &before);
}

#[test]
fn late_commit_failure_rolls_back_internal_mutation() {
    let (content, run) = support::actions::start();
    let mut serialized = serde_json::to_value(run).unwrap();
    serialized["revision"] = serde_json::Value::from(u64::MAX);
    let mut run: storylet_engine::RunKernel = serde_json::from_value(serialized).unwrap();
    let before = serde_json::to_vec(&run).unwrap();
    let proposal = support::actions::proposal(&run, 0, RunAction::Wait, "overflow");
    assert!(
        run.propose(&content, Authority::Human { seat: 0 }, proposal)
            .is_err()
    );
    unchanged(&run, &before);
}

#[test]
fn branch_failure_after_rewind_preserves_kernel() {
    let (content, mut run) = support::actions::start();
    support::actions::submit(&mut run, &content, 0, RunAction::Wait, "first").unwrap();
    run.rewind(
        Authority::Architect,
        storylet_engine::RewindRequest {
            to_step: 0,
            expected_revision: run.revision(),
            idempotency_key: format!("rewind-{}", run.revision()),
        },
    )
    .unwrap();
    let mut serialized = serde_json::to_value(run).unwrap();
    serialized["revision"] = serde_json::Value::from(u64::MAX);
    let mut run: storylet_engine::RunKernel = serde_json::from_value(serialized).unwrap();
    let before = serde_json::to_vec(&run).unwrap();
    let proposal = support::actions::proposal(&run, 0, RunAction::Wait, "overflow-branch");
    let rejection = run
        .propose(&content, Authority::Human { seat: 0 }, proposal)
        .unwrap_err();
    assert!(
        rejection.reason.contains("revision overflow"),
        "{}",
        rejection.reason
    );
    unchanged(&run, &before);
}

#[test]
fn repeated_branch_rewind_restores_log_prefix() {
    let (mut content, mut run) = support::actions::start();
    content.clock = None;
    support::actions::submit(&mut run, &content, 0, RunAction::Wait, "first").unwrap();
    run.rewind(
        Authority::Architect,
        storylet_engine::RewindRequest {
            to_step: 0,
            expected_revision: run.revision(),
            idempotency_key: format!("rewind-{}", run.revision()),
        },
    )
    .unwrap();
    support::actions::submit(&mut run, &content, 0, RunAction::Wait, "branch-first").unwrap();
    let expected = serde_json::to_value(&run).unwrap();
    support::actions::submit(&mut run, &content, 0, RunAction::Wait, "branch-second").unwrap();
    run.rewind(
        Authority::Architect,
        storylet_engine::RewindRequest {
            to_step: 1,
            expected_revision: run.revision(),
            idempotency_key: format!("rewind-{}", run.revision()),
        },
    )
    .unwrap();
    let actual = serde_json::to_value(&run).unwrap();
    assert_eq!(actual["proposals"], expected["proposals"]);
    assert_eq!(actual["event_log"], expected["event_log"]);
}

#[test]
fn rewind_is_idempotent_monotonic_and_replayable() {
    let (mut content, mut run) = support::actions::start();
    content.clock = None;
    support::actions::submit(&mut run, &content, 0, RunAction::Wait, "before").unwrap();
    let request = storylet_engine::RewindRequest {
        to_step: 0,
        expected_revision: run.revision(),
        idempotency_key: "rewind".into(),
    };
    let receipt = run.rewind(Authority::Architect, request.clone()).unwrap();
    assert_eq!(receipt.revision, 2);
    assert!(
        run.rewind(Authority::Architect, request.clone())
            .unwrap()
            .duplicate
    );
    assert_eq!(run.revision(), 2);
    let mut different = request.clone();
    different.to_step = 1;
    assert!(run.rewind(Authority::Architect, different).is_err());
    let mut stale = request;
    stale.idempotency_key = "stale".into();
    assert!(run.rewind(Authority::Architect, stale).is_err());
    support::actions::submit(&mut run, &content, 0, RunAction::Wait, "after").unwrap();
    let operations = run.operations().to_vec();
    let mut replay =
        storylet_engine::RunKernel::start(&content, storylet_engine::RunStart::Beginning, 17)
            .unwrap();
    for operation in operations {
        replay.apply_operation(&content, operation).unwrap();
    }
    assert_eq!(
        serde_json::to_value(&run).unwrap(),
        serde_json::to_value(&replay).unwrap()
    );
}

#[test]
fn rewind_can_return_forward_before_forking() {
    let (mut content, mut run) = support::actions::start();
    content.clock = None;
    support::actions::submit(&mut run, &content, 0, RunAction::Wait, "first").unwrap();
    support::actions::submit(&mut run, &content, 0, RunAction::Wait, "second").unwrap();
    let original = serde_json::to_value(&run).unwrap();
    for target in [0, 2] {
        run.rewind(
            Authority::Architect,
            storylet_engine::RewindRequest {
                to_step: target,
                expected_revision: run.revision(),
                idempotency_key: format!("navigate-{target}"),
            },
        )
        .unwrap();
    }
    let restored = serde_json::to_value(&run).unwrap();
    assert_eq!(restored["proposals"], original["proposals"]);
    assert_eq!(restored["event_log"], original["event_log"]);
    assert_eq!(restored["world"], original["world"]);
    assert_eq!(run.revision(), 4);
    support::actions::submit(&mut run, &content, 0, RunAction::Wait, "third").unwrap();
    let event_id = serde_json::to_value(&run).unwrap()["event_log"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    assert!(
        event_id
            > original["event_log"].as_array().unwrap().last().unwrap()["id"]
                .as_u64()
                .unwrap()
    );
}

#[test]
fn retry_of_an_action_discarded_by_rewind_never_returns_a_missing_event() {
    let (mut content, mut run) = support::actions::start();
    content.clock = None;
    let original = support::actions::proposal(&run, 0, RunAction::Wait, "discarded");
    run.propose(&content, Authority::Human { seat: 0 }, original.clone())
        .unwrap();
    let rewind = storylet_engine::RewindRequest {
        to_step: 0,
        expected_revision: run.revision(),
        idempotency_key: "back".into(),
    };
    run.rewind(Authority::Architect, rewind.clone()).unwrap();
    assert!(run.rewind(Authority::Architect, rewind).unwrap().duplicate);
    let before = serde_json::to_vec(&run).unwrap();
    let retry = run
        .propose(&content, Authority::Human { seat: 0 }, original.clone())
        .unwrap_err();
    assert!(retry.reason.contains("stale revision"), "{}", retry.reason);
    unchanged(&run, &before);
    let mut fresh = original;
    fresh.expected_revision = run.revision();
    let receipt = run
        .propose(&content, Authority::Human { seat: 0 }, fresh)
        .unwrap();
    assert!(!receipt.duplicate);
    let events = serde_json::to_value(&run).unwrap()["event_log"].clone();
    assert!(
        events
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["id"] == receipt.event_id)
    );
}

#[test]
fn forward_rewind_restores_receipts_of_the_restored_steps() {
    let (mut content, mut run) = support::actions::start();
    content.clock = None;
    let first = support::actions::proposal(&run, 0, RunAction::Wait, "first");
    let receipt = run
        .propose(&content, Authority::Human { seat: 0 }, first.clone())
        .unwrap();
    for target in [0, 1] {
        run.rewind(
            Authority::Architect,
            storylet_engine::RewindRequest {
                to_step: target,
                expected_revision: run.revision(),
                idempotency_key: format!("navigate-{target}"),
            },
        )
        .unwrap();
    }
    let retried = run
        .propose(&content, Authority::Human { seat: 0 }, first)
        .unwrap();
    assert!(retried.duplicate);
    assert_eq!(retried.event_id, receipt.event_id);
}

#[test]
fn a_key_reused_after_its_action_was_discarded_keeps_its_live_receipt() {
    let (mut content, mut run) = support::actions::start();
    content.clock = None;
    support::actions::submit(&mut run, &content, 0, RunAction::Wait, "k").unwrap();
    let rewind = |run: &mut storylet_engine::RunKernel, to_step: u32, key: &str| {
        run.rewind(
            Authority::Architect,
            storylet_engine::RewindRequest {
                to_step,
                expected_revision: run.revision(),
                idempotency_key: key.into(),
            },
        )
    };
    rewind(&mut run, 0, "r1").unwrap();
    let reused = storylet_engine::RewindRequest {
        to_step: 0,
        expected_revision: run.revision(),
        idempotency_key: "k".into(),
    };
    let accepted = run.rewind(Authority::Architect, reused.clone()).unwrap();
    assert!(!accepted.duplicate);
    rewind(&mut run, 1, "r3").unwrap();
    let before = serde_json::to_vec(&run).unwrap();
    let retried = run.rewind(Authority::Architect, reused).unwrap();
    assert!(retried.duplicate);
    assert_eq!(retried.revision, accepted.revision);
    assert_eq!(retried.step, 0);
    unchanged(&run, &before);
}

#[test]
fn replay_operation_ignores_recorded_revisions_that_apply_operation_enforces() {
    let (mut content, mut run) = support::actions::start();
    content.clock = None;
    let act = storylet_engine::RunOperation::Action {
        authority: Authority::Human { seat: 0 },
        proposal: support::actions::proposal(&run, 0, RunAction::Wait, "act"),
    };
    let rewind = storylet_engine::RunOperation::Rewind {
        authority: Authority::Architect,
        request: storylet_engine::RewindRequest {
            to_step: 0,
            expected_revision: 99,
            idempotency_key: "rewind".into(),
        },
    };
    let mut strict = run.clone();
    strict.apply_operation(&content, act.clone()).unwrap();
    let rejected = strict
        .apply_operation(&content, rewind.clone())
        .unwrap_err();
    assert!(rejected.reason.contains("stale revision"));
    run.replay_operation(&content, act.clone()).unwrap();
    run.replay_operation(&content, rewind.clone()).unwrap();
    assert_eq!(run.current_step(), 0);
    assert_eq!(run.operations(), [act, rewind]);
}
