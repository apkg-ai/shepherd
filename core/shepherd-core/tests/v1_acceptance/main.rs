// Release acceptance (plan/14) over the domain commands: generated command
// sequences against the property invariants, and ten agents on independent pools.

mod calls;
mod fixtures;
mod invariants;
mod model;
mod races;
mod soak;

use std::collections::BTreeMap;

use model::World;

const SEEDS: [u64; 8] = [
    0xACCE_0001,
    0xACCE_0002,
    0xACCE_0003,
    0xACCE_0004,
    0xACCE_0005,
    0xACCE_0006,
    0xACCE_0007,
    0xACCE_0008,
];
const STEPS: usize = 200;

#[tokio::test]
async fn generated_command_sequences_keep_every_invariant() {
    let mut tally: BTreeMap<&str, (u32, u32)> = BTreeMap::new();
    for seed in SEEDS {
        let mut world = World::new(seed).await;
        for _ in 0..STEPS {
            world.step().await;
        }
        for (label, (committed, refused)) in &world.tally {
            let total = tally.entry(label).or_default();
            total.0 += committed;
            total.1 += refused;
        }
    }
    // The sequences reach deep states, not only refusals.
    for label in [
        "createTask",
        "acceptTask",
        "createDependency",
        "claimTask",
        "selectTaskPlan",
        "reportClaim",
        "reviewSubmission",
        "withdrawSubmission",
        "cancelTask",
        "waiveTask",
        "archiveTask",
        "blockEpic",
        "completeEpic",
    ] {
        let (committed, refused) = tally.get(label).copied().unwrap_or_default();
        assert!(
            committed > 0,
            "{label} never committed ({refused} refused): {tally:?}"
        );
    }
}
