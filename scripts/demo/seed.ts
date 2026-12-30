/** Seeds a realistic workspace over REST for UI work and review screenshots. */
import {
  agent,
  agentReview,
  api,
  doc,
  execute,
  ownerReview,
  plan,
  projectPath as P,
  rev,
  revise,
  task,
  type Json,
} from "./api.ts";

const planBody = (topic: string) =>
  `## Goal\n\n${topic}\n\n## Steps\n\n1. Read the current implementation and its tests.\n2. Write the failing tests first.\n3. Implement the change behind a feature flag.\n4. Roll out to 5% of traffic, watch error rates, then 100%.\n\n## Risks\n\n- Latency regressions on the hot path.\n- Migration of existing records.\n\n## Out of scope\n\n- UI changes.\n`;

async function main() {
  const planner = await agent("planner (claude)");
  const executor = await agent("executor (vibe)");
  const reviewer = await agent("reviewer (claude)");

  const project = (await api("POST", "/api/v1/projects", {
    name: "Payments platform",
    description: "Card payments, refunds and the checkout performance work for the 2027 launch.",
    settings: { proposal_gate: true, planning_required: true, plan_review: "human", work_review: "human", memory: true },
  }))!;
  const p = project.id as string;
  await doc(
    p,
    undefined,
    "project",
    p,
    "brief",
    "Payments platform brief",
    "# Payments platform\n\nWe accept card payments in the EU and the US by Q2 2027.\n\n## Principles\n\n- PCI scope stays inside the vault service.\n- Every money movement is idempotent.\n- p99 checkout under 400 ms.\n",
  );
  // Revision 1 of the project memory: the vault decision alone, before any epic ran.
  const memory = await doc(
    p,
    undefined,
    "project",
    p,
    "memory",
    "Project memory",
    "## Decisions\n\n- Card numbers never leave the vault service; other services hold tokens only.\n",
  );
  await doc(
    p,
    undefined,
    "project",
    p,
    "decision",
    "ADR-001: A dedicated token vault",
    "## Decision\n\nCard numbers never leave the vault service. Other services hold tokens only.\n\n## Consequences\n\n- One service in PCI scope.\n- Token lookups add one network hop.\n",
  );
  await doc(
    p,
    undefined,
    "project",
    p,
    "note",
    "Launch checklist",
    "- [ ] Legal review of terms\n- [ ] Fraud rules tuned\n- [x] Sandbox keys issued\n",
  );

  const g1 = (await api("POST", `${P(p)}/goals`, { title: "Launch card payments", description: "Accept Visa and Mastercard in the EU and the US." }))!;
  const g2 = (await api("POST", `${P(p)}/goals`, { title: "Reduce checkout latency", description: "Bring p99 checkout under 400 ms." }))!;
  const g3 = (await api("POST", `${P(p)}/goals`, { title: "Compliance", description: "Pass the PCI DSS self-assessment." }))!;

  const e1 = (await api("POST", `${P(p)}/epics`, { goal_id: g1.id, title: "Card tokenization", description: "Store card numbers in the vault and hand out tokens." }))!;
  const e2 = (await api("POST", `${P(p)}/epics`, { goal_id: g1.id, title: "3-D Secure flow", description: "Strong customer authentication for EU cards." }))!;
  const e3 = (await api("POST", `${P(p)}/epics`, { goal_id: g1.id, title: "Refunds", description: "Full and partial refunds with webhooks." }))!;
  const e4 = (await api("POST", `${P(p)}/epics`, { goal_id: g2.id, title: "Cache price lookups", description: "Serve prices from a warm cache." }))!;
  const e5 = (await api("POST", `${P(p)}/epics`, { goal_id: g2.id, title: "Async receipts", description: "Send receipts off the request path." }))!;
  const e6 = (await api("POST", `${P(p)}/epics`, { goal_id: g3.id, title: "PCI audit preparation", description: "Collect evidence for the SAQ D." }))!;
  await api("POST", `${P(p)}/dependencies`, { level: "epic", dependent_id: e2.id, prerequisite_id: e1.id });
  await api(
    "POST",
    `${P(p)}/epics`,
    { goal_id: g2.id, title: "Edge caching for static assets", description: "Proposed by the planner after the latency review." },
    { token: planner },
  );
  await doc(p, undefined, "epic", e1.id, "note", "Vault vendor comparison", "| Vendor | Latency | Cost |\n|---|---|---|\n| A | 12 ms | $$ |\n| B | 30 ms | $ |\n");

  const fast = { planning_required: false, work_review: "none" };
  const t1 = await task(p, e1.id, "Design the token vault schema", "Tables, indexes and the key hierarchy for the vault.");
  await plan(p, t1.id, planner, "Vault schema plan", planBody("Define the vault tables and the envelope key hierarchy."));
  const t2 = await task(p, e1.id, "Implement the tokenization endpoint", "POST /tokens: validate, store, return a token.", { planning_required: false });
  await execute(p, t2.id, executor, "Implemented POST /tokens with Luhn validation and idempotency keys.", "## What changed\n\n- New endpoint `POST /tokens`.\n- 42 new tests.\n\n## Follow-ups\n\n- Rate limiting per merchant.\n", { pull_request_url: "https://github.com/example/payments/pull/481", client: "vibe", client_session_id: crypto.randomUUID(), learnings: "Luhn validation rejects the usual test card numbers, so fixtures need a generator; keep the idempotency key on every retry." });
  const t3 = await task(p, e1.id, "Rotate encryption keys", "Quarterly rotation of the vault's data keys without downtime.", { planning_required: false });
  await api("POST", `${P(p)}/dependencies`, { level: "task", dependent_id: t3.id, prerequisite_id: t2.id });
  await task(p, e1.id, "Load test the vault at 2,000 RPS", "Proposed after the latency spike in staging.", {}, planner);
  const t5 = await task(p, e2.id, "Challenge flow UI", "Render the issuer challenge in an iframe with a timeout.", { planning_required: false });
  await api("POST", `${P(p)}/tasks/${t5.id}/block`, { reason: "Waiting for the issuer sandbox credentials from the acquirer." }, { ifMatch: await rev(p, t5.id) });
  const t6 = await task(p, e2.id, "Issuer fallback when 3DS times out", "Decide when to fall back to a frictionless flow.", { plan_review: "agent" });
  await plan(p, t6.id, planner, "Fallback plan", planBody("Fall back after 10 s, log the issuer and amount."));
  const t7 = await task(p, e3.id, "Partial refunds", "Refund any amount up to the captured total.", fast);
  const t8 = await task(p, e3.id, "Refund webhooks", "Emit refund.succeeded and refund.failed.", { planning_required: false, work_review: "agent" });
  const t9 = await task(p, e3.id, "Refund reporting export", "CSV export of refunds per month.", fast);
  await execute(p, t7.id, executor, "Partial refunds shipped behind the refunds flag.", "Refunds are capped at the captured amount; tests cover currency rounding.", { learnings: "Refund amounts round half-up per currency; test zero-decimal currencies like JPY explicitly." });
  await execute(p, t8.id, executor, "Webhooks emitted with retries and signatures.", "Webhook payloads are signed with the merchant secret.", { learnings: "Verify webhook signatures before trusting a payload, and retry with backoff: the first deliverable attempt fails often in staging." });
  await agentReview(p, t8.id, reviewer, "approve", "Signatures and retries verified independently.");
  await api("POST", `${P(p)}/tasks/${t9.id}/cancel`, { reason: "Finance uses the warehouse instead." }, { ifMatch: await rev(p, t9.id) });
  const t10 = await task(p, e4.id, "Warm the price cache on deploy", "Preload the 10,000 hottest SKUs.", fast);
  const failed = (await api("POST", `${P(p)}/tasks/${t10.id}/claims`, { phase: "execute" }, { token: executor, ifMatch: await rev(p, t10.id) }))!;
  await api("POST", `${P(p)}/claims/${failed.claim.id}/report`, { outcome: "failed", summary: "Warmup exceeded the deploy timeout.", failure_reason: "The warmup takes 9 minutes; the deploy budget is 5.", document_revision_ids: [], links: [] }, { token: executor, lease: failed.lease_token });
  await task(p, e4.id, "Invalidate cached prices on change", "Listen to price.updated and evict.");
  await task(p, e4.id, "Tune payments.checkout.price_cache.warmup_concurrency_limit", "Raise the warmup concurrency without starving checkout.", fast);
  const t12 = await task(p, e5.id, "Send receipts through the queue", "Move receipt email to the job queue.", fast);
  const t13 = await task(p, e5.id, "Receipt templates per locale", "Localized receipt templates for 6 languages.");
  await execute(p, t12.id, executor, "Receipts go through the queue; p99 dropped by 80 ms.", "Measured on staging over 24 h.");
  await api("POST", `${P(p)}/tasks/${t12.id}/archive`, { reason: "Shipped and verified." }, { ifMatch: await rev(p, t12.id) });
  await plan(p, t13.id, planner, "Templates plan", planBody("One template per locale, rendered with the shared layout."));
  await ownerReview(p, t13.id, "approve", "Good plan, go ahead.");
  const evidence: { title: string; t: Json }[] = [];
  for (const title of ["Collect access-control evidence", "Write the SAQ D answers"]) {
    evidence.push({ title, t: await task(p, e6.id, title, "Evidence for the assessor.", fast) });
  }
  for (const { title, t } of evidence) {
    await execute(p, t.id, executor, `${title}: done.`, "Evidence stored in the compliance drive.", { learnings: `${title}: name evidence files after the SAQ D requirement; the assessor prefers screenshots over raw logs.` });
  }
  // e6 ends with its memory task done, so the demo shows a project memory.
  const memoryTask = (await api("GET", `${P(p)}/tasks?epic_id=${e6.id}&type_key=memory`))!.items[0] as Json;
  const memoryClaim = (await api(
    "POST",
    `${P(p)}/tasks/${memoryTask.id}/claims`,
    { phase: "execute" },
    { token: executor, ifMatch: await rev(p, memoryTask.id) },
  ))!;
  const memoryRevision = await revise(
    p,
    executor,
    memory.id,
    "## Decisions\n\n- Card numbers never leave the vault service; other services hold tokens only.\n\n## Conventions\n\n- Every money movement is idempotent, keyed by the merchant request.\n\n## Pitfalls\n\n- A cache warmup longer than the deploy budget fails the deploy; keep it under 5 minutes.\n",
  );
  const handoff = await doc(
    p,
    executor,
    "task",
    memoryTask.id,
    "handoff",
    "Memory handoff",
    `Condensed the epic's accepted learnings into the project memory revision ${memoryRevision.id}: the vault decision, the idempotency convention and the warmup pitfall.`,
  );
  await api(
    "POST",
    `${P(p)}/claims/${memoryClaim.claim.id}/report`,
    {
      outcome: "succeeded",
      summary: "Condensed the epic's learnings into the project memory.",
      document_revision_ids: [handoff.latest_revision_id],
      links: [],
    },
    { token: executor, lease: memoryClaim.lease_token },
  );
  await ownerReview(p, memoryTask.id, "approve", "The memory captures what the next epic needs.");
  console.log(`seeded project "Payments platform" (${p})`);

  const small = (await api("POST", "/api/v1/projects", { name: "Internal tools", description: "Admin console and support scripts." }))!;
  const sg = (await api("POST", `${P(small.id)}/goals`, { title: "Support console" }))!;
  const se = (await api("POST", `${P(small.id)}/epics`, { goal_id: sg.id, title: "Customer lookup" }))!;
  await task(small.id, se.id, "Search customers by email", "", { planning_required: false });
  console.log(`seeded project "Internal tools" (${small.id})`);

  const old = (await api("POST", "/api/v1/projects", { name: "Legacy billing", description: "Replaced by the payments platform." }))!;

  // An active claim that outlives the screenshots. t10 has no prerequisite, so it is eligible.
  await api("POST", `${P(p)}/tasks/${t10.id}/claims`, { phase: "execute", ttl_seconds: 900 }, { token: executor, ifMatch: await rev(p, t10.id) });

  // Last: scripts/demo.sh treats an archived "Legacy billing" as a complete workspace.
  await api("POST", `${P(old.id)}/archive`, { reason: "Replaced." }, { ifMatch: old.revision });
  console.log(`seeded project "Legacy billing" (${old.id})`);
}

main().catch((e: unknown) => {
  console.error(e);
  process.exit(1);
});
