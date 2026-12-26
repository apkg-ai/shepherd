use std::time::Instant;

use axum::body::Body;
use axum::extract::{MatchedPath, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, Response, StatusCode, header};
use axum::middleware::Next;
use shepherd_core::model::{
    Actor, BrowserSession, SESSION_TTL_SECONDS, SecretString, digest_matches, token_digest,
};
use uuid::Uuid;

use super::context::{CookieAction, RequestContext, with_context};
use super::preconditions::PRECONDITIONS;
use super::problem::{domain_response, problem_response};
use super::with_outcome;
use super::{API_PREFIX, LOGIN_PATH, SESSION_COOKIE, SPEC_PATH};
use crate::{AppState, ServiceState};

// ── The gate: request id, Host/Origin, authentication, CSRF, cookies ────

pub async fn gate(State(state): State<AppState>, req: Request, next: Next) -> Response<Body> {
    let started = Instant::now();
    let request_id = Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext));
    let path = req.uri().path().to_string();
    let method = req.method().clone();
    // The route template, never the raw path, so ids and queries stay out of logs.
    let route = req
        .extensions()
        .get::<MatchedPath>()
        .map_or("fallback", MatchedPath::as_str)
        .to_string();
    let is_api = path.starts_with(API_PREFIX);

    // Exact Host allowlist (plan/12) on every served path — health and
    // static assets included, so a rebinding page cannot read local-only
    // content under an attacker-controlled Host. Parse errors and absence
    // both reject.
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    let host_allowed = state.auth.host_allowed(host);
    let (mut response, outcome) = with_outcome(async {
        if !host_allowed {
            problem_response(
                StatusCode::BAD_REQUEST,
                "malformed_request",
                "Host header is not an allowed local host",
                request_id,
            )
        } else if !is_api {
            let ctx = RequestContext::new(request_id, None, None);
            with_context(ctx, next.run(req)).await
        } else {
            api_gate(&state, req, request_id, &path, &method, next).await
        }
    })
    .await;

    let headers = response.headers_mut();
    headers.insert(
        "X-Request-Id",
        HeaderValue::from_str(&request_id.to_string()).expect("uuid is a valid header value"),
    );
    // plan/12 CSP; style-src unsafe-inline for React Flow inline geometry.
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
             img-src 'self' data:; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'",
        ),
    );
    tracing::info!(
        request_id = %request_id,
        operation = %format_args!("{method} {route}"),
        status = response.status().as_u16(),
        code = outcome.code.as_deref(),
        cause = outcome.cause.as_deref(),
        duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        "request completed"
    );
    response
}

async fn api_gate(
    state: &AppState,
    req: Request,
    request_id: Uuid,
    path: &str,
    method: &Method,
    next: Next,
) -> Response<Body> {
    let (principal, session) = match admit(state, req.headers(), request_id, path, method).await {
        Ok(admitted) => admitted,
        Err(refusal) => {
            crate::drain::discard_body(req, state.stream_idle).await;
            return refusal;
        }
    };

    let ctx = RequestContext::new(request_id, principal, session);
    let mut response = with_context(ctx.clone(), next.run(req)).await;

    if let Some(action) = ctx.0.cookie_action.lock().unwrap().take() {
        let value = match action {
            // Local HTTP: no Secure attribute (plan/12). Max-Age tracks the
            // server-side session TTL.
            CookieAction::Set(token) => format!(
                "{SESSION_COOKIE}={}; HttpOnly; SameSite=Strict; Path=/; \
                 Max-Age={SESSION_TTL_SECONDS}",
                token.expose()
            ),
            CookieAction::Clear => {
                format!("{SESSION_COOKIE}=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0")
            }
        };
        response.headers_mut().insert(
            header::SET_COOKIE,
            HeaderValue::from_str(&value).expect("cookie is a valid header value"),
        );
    }
    response
}

/// The gate's checks, in order; the caller drains a refused request's body.
async fn admit(
    state: &AppState,
    headers: &HeaderMap,
    request_id: Uuid,
    path: &str,
    method: &Method,
) -> Result<(Option<Actor>, Option<(SecretString, BrowserSession)>), Response<Body>> {
    let reject = |status: StatusCode, code: &str, detail: &str| {
        problem_response(status, code, detail, request_id)
    };

    let auth_config = &state.auth;
    let is_public = path == SPEC_PATH || (path == LOGIN_PATH && *method == Method::POST);

    // A supplied Origin must be exactly allowlisted even for bearer clients.
    let origin = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    if let Some(origin) = &origin
        && !auth_config.origin_allowed(origin)
    {
        return Err(reject(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Origin is not allowed",
        ));
    }

    // Without a readable store there is nothing to authenticate against.
    if path != SPEC_PATH
        && let ServiceState::Diagnostic {
            reason,
            store: None,
        } = state.service.as_ref()
    {
        return Err(reject(
            StatusCode::SERVICE_UNAVAILABLE,
            "integrity_failure",
            reason,
        ));
    }

    // A supplied Authorization header decides the credential entirely: the
    // scheme parses case-insensitively (RFC 7235) and any malformed or
    // unsupported value rejects without ever trying the cookie.
    let authorization = headers.get(header::AUTHORIZATION);
    let mut principal = None;
    let mut session = None;
    // OPTIONS carries no credentials: preflights pass (the Host/Origin checks
    // above already screened them) and the inner cors layer answers.
    if !is_public && *method != Method::OPTIONS {
        let Some(store) = state.service.store() else {
            // A storeless diagnostic state already rejected above.
            return Err(reject(
                StatusCode::SERVICE_UNAVAILABLE,
                "integrity_failure",
                "service is in diagnostic-only mode",
            ));
        };
        if let Some(header_value) = authorization {
            let Some(token) = header_value.to_str().ok().and_then(bearer_token) else {
                return Err(reject(
                    StatusCode::UNAUTHORIZED,
                    "unauthenticated",
                    "Authorization header must be `Bearer <token>`",
                ));
            };
            let token = SecretString::new(token.to_string());
            match store.authenticate_bearer(&token).await {
                Ok(actor) => principal = Some(actor),
                Err(err) => return Err(domain_response(&err, request_id)),
            }
        } else if let Some(cookie_token) = session_cookie(headers) {
            let now = store.clock().now();
            match store.browser_session(&cookie_token, now).await {
                Ok(browser_session) => {
                    principal = Some(browser_session.actor.clone());
                    session = Some((cookie_token, browser_session));
                }
                Err(err) => return Err(domain_response(&err, request_id)),
            }
        } else {
            return Err(reject(
                StatusCode::UNAUTHORIZED,
                "unauthenticated",
                "supply a bearer token or an owner session cookie",
            ));
        }
    }

    // plan/13: diagnostic mode serves reads and refuses every write, login
    // included, before the CSRF and header checks so callers see why.
    let mutation = !matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS);
    if let ServiceState::Diagnostic { reason, .. } = state.service.as_ref()
        && mutation
    {
        return Err(reject(
            StatusCode::SERVICE_UNAVAILABLE,
            "integrity_failure",
            reason,
        ));
    }

    // Cookie mutations need an allowlisted Origin present and an exact CSRF
    // token (plan/12; login is exempt).
    if mutation && let Some((_, browser_session)) = &session {
        if origin.is_none() {
            return Err(reject(
                StatusCode::FORBIDDEN,
                "forbidden",
                "cookie-authenticated mutations require an allowed Origin",
            ));
        }
        let presented = headers
            .get("X-CSRF-Token")
            .and_then(|value| value.to_str().ok())
            .unwrap_or("");
        let matches = digest_matches(
            &token_digest(&SecretString::new(presented.to_string())),
            &token_digest(&browser_session.csrf_token),
        );
        if presented.is_empty() || !matches {
            return Err(reject(
                StatusCode::FORBIDDEN,
                "forbidden",
                "missing or invalid X-CSRF-Token",
            ));
        }
    }

    // Command operations require their Idempotency-Key / If-Match /
    // X-Lease-Token headers up front (plan/07: missing -> 428), checked from
    // the contract-derived table so the answer never depends on the generated
    // validator's rejection wording (which would be 422).
    if let Some(entry) = PRECONDITIONS.lookup(method, path) {
        for (required, header, detail) in [
            (
                entry.idempotency_key,
                "Idempotency-Key",
                "supply the Idempotency-Key header",
            ),
            (entry.if_match, "If-Match", "supply the If-Match header"),
            (
                entry.lease,
                "X-Lease-Token",
                "supply the X-Lease-Token header",
            ),
        ] {
            if required && !headers.contains_key(header) {
                return Err(reject(
                    StatusCode::PRECONDITION_REQUIRED,
                    "precondition_required",
                    detail,
                ));
            }
        }
        // Present but malformed command headers are 400, not the generated
        // validator's 422 (plan/07: missing -> 428, malformed -> 400).
        let header_value = |name: &str| headers.get(name).and_then(|value| value.to_str().ok());
        if entry.idempotency_key
            && !header_value("Idempotency-Key").is_some_and(|value| value.parse::<Uuid>().is_ok())
        {
            return Err(reject(
                StatusCode::BAD_REQUEST,
                "malformed_request",
                "Idempotency-Key must be a UUID",
            ));
        }
        if entry.if_match
            && !header_value("If-Match")
                .is_some_and(|value| super::preconditions::parse_if_match(value).is_some())
        {
            return Err(reject(
                StatusCode::BAD_REQUEST,
                "malformed_request",
                "If-Match must be the quoted decimal resource revision",
            ));
        }
    }

    Ok((principal, session))
}

fn bearer_token(value: &str) -> Option<&str> {
    let (scheme, token) = value.split_once(char::is_whitespace)?;
    let token = token.trim();
    (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty()).then_some(token)
}

fn session_cookie(headers: &axum::http::HeaderMap) -> Option<SecretString> {
    let cookies = headers.get(header::COOKIE)?.to_str().ok()?;
    cookies.split(';').find_map(|pair| {
        let (name, value) = pair.trim().split_once('=')?;
        (name == SESSION_COOKIE).then(|| SecretString::new(value.to_string()))
    })
}
