use std::cell::RefCell;
use std::future::Future;
use std::sync::{Arc, Mutex};

use shepherd_core::model::{Actor as CoreActor, BrowserSession, SecretString};
use uuid::Uuid;

pub enum CookieAction {
    Set(SecretString),
    Clear,
}

pub struct RequestContextInner {
    pub request_id: Uuid,
    pub principal: Option<CoreActor>,
    /// Present only for cookie-authenticated requests.
    pub session: Option<(SecretString, BrowserSession)>,
    pub cookie_action: Mutex<Option<CookieAction>>,
}

#[derive(Clone)]
pub struct RequestContext(pub Arc<RequestContextInner>);

impl RequestContext {
    pub(crate) fn new(
        request_id: Uuid,
        principal: Option<CoreActor>,
        session: Option<(SecretString, BrowserSession)>,
    ) -> Self {
        Self(Arc::new(RequestContextInner {
            request_id,
            principal,
            session,
            cookie_action: Mutex::new(None),
        }))
    }
}

tokio::task_local! {
    static REQUEST_CONTEXT: RequestContext;
    static OUTCOME: RefCell<Outcome>;
}

/// The Problem a request answered with, for its log line (plan/13).
#[derive(Default)]
pub(crate) struct Outcome {
    pub(crate) code: Option<String>,
    pub(crate) cause: Option<String>,
}

/// Runs a request future and returns what it recorded about its Problem.
pub(crate) async fn with_outcome<F: Future>(future: F) -> (F::Output, Outcome) {
    OUTCOME
        .scope(RefCell::new(Outcome::default()), async {
            let output = future.await;
            (output, OUTCOME.with(RefCell::take))
        })
        .await
}

/// A no-op outside a request, such as in a spawned stream producer.
pub(crate) fn record_outcome(update: impl FnOnce(&mut Outcome)) {
    let _ = OUTCOME.try_with(|outcome| update(&mut outcome.borrow_mut()));
}

/// Runs a request future inside the given context's task-local scope.
pub(crate) async fn with_context<F: Future>(ctx: RequestContext, future: F) -> F::Output {
    REQUEST_CONTEXT.scope(ctx, future).await
}

/// Handlers run inside the gate's task-local scope (generated trait methods
/// cannot receive extractors, so the principal travels here).
pub fn current_context() -> RequestContext {
    REQUEST_CONTEXT.with(Clone::clone)
}

pub fn set_cookie_action(action: CookieAction) {
    let ctx = current_context();
    *ctx.0.cookie_action.lock().unwrap() = Some(action);
}
