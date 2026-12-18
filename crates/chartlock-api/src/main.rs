mod connected_auth;
use axum::{
    Router,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::{
        IntoResponse, Json, Response,
        sse::{Event, KeepAlive, Sse},
    },
    routing::{get, post},
};
use chartlock_core::{
    AppConfig, AuthenticatedPrincipal, LlmProvider, ProgressEvent, Role, RuntimeMode,
};
use chartlock_db::{DbRepo, seed_p101_fixture};
use chartlock_gateway::{BillingGateway, ClinicalGateway, GatewayError, PharmacyGateway};
use chartlock_llm::{FixtureLlmClient, GeminiClient, LlmClient, NebiusClient};
use chartlock_meko::{FixtureMekoAdapter, LiveMekoAdapter, MekoAdapter};
use chrono::Utc;
use connected_auth::ConnectedAuth;
use futures::stream::Stream;
use serde::{Deserialize, Serialize};
use sqlx::postgres::PgPoolOptions;
use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::broadcast;
use tower_http::cors::CorsLayer;
use tracing_subscriber::EnvFilter;
use uuid::Uuid;

const SESSION_COOKIE_NAME: &str = "chartlock_session";

#[derive(Clone)]
struct AppState {
    connected_auth: Option<ConnectedAuth>,
    cfg: AppConfig,
    fixtures_root: PathBuf,
    db: DbRepo,
    meko: Arc<dyn MekoAdapter>,
    migration_pool: sqlx::PgPool,
    clinical: ClinicalGateway,
    pharmacy: PharmacyGateway,
    billing: BillingGateway,

    progress_tx: broadcast::Sender<ProgressEvent>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LoginRequest {
    username: String,
    login_key: Option<String>,
}

#[derive(Deserialize)]
struct DecisionRequest {
    fact_version: i32,
    approve: bool,
    reason: Option<String>,
    expected_review: String,
}

#[derive(Serialize)]
struct ErrorBody {
    error: String,
    code: &'static str,
}

fn map_gateway_err(e: GatewayError) -> (StatusCode, Json<ErrorBody>) {
    match e {
        GatewayError::Forbidden(m) => (
            StatusCode::FORBIDDEN,
            Json(ErrorBody {
                error: m,
                code: "forbidden",
            }),
        ),
        GatewayError::Validation(m) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(ErrorBody {
                error: m,
                code: "validation_failed",
            }),
        ),
        GatewayError::StaleSource(m) => (
            StatusCode::CONFLICT,
            Json(ErrorBody {
                error: m,
                code: "stale_source",
            }),
        ),
        GatewayError::Duplicate(m) => (
            StatusCode::CONFLICT,
            Json(ErrorBody {
                error: m,
                code: "duplicate_decision",
            }),
        ),
        GatewayError::SourceUnavailable(m) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(ErrorBody {
                error: m,
                code: "source_unavailable",
            }),
        ),
        GatewayError::Internal(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorBody {
                error: "Operation unavailable".into(),
                code: "internal_error",
            }),
        ),
    }
}

fn extract_session_token(headers: &HeaderMap, cookie: &str) -> Option<String> {
    if let Some(auth) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        && let Some(tok) = auth.strip_prefix("Bearer ")
    {
        return Some(tok.trim().to_string());
    }
    if let Some(cookie_hdr) = headers.get(header::COOKIE).and_then(|v| v.to_str().ok()) {
        for part in cookie_hdr.split(';') {
            let trimmed = part.trim();
            if let Some(val) = trimmed.strip_prefix(&format!("{cookie}=")) {
                return Some(val.to_string());
            }
        }
    }
    None
}

fn session_cookie(mode: RuntimeMode) -> &'static str {
    match mode {
        RuntimeMode::Fixture => SESSION_COOKIE_NAME,
        RuntimeMode::Integration => "chartlock_integration",
        RuntimeMode::Live => "chartlock_live",
    }
}

async fn require_auth(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<AuthenticatedPrincipal, (StatusCode, Json<ErrorBody>)> {
    if state.cfg.mode != RuntimeMode::Fixture && state.connected_auth.is_none() {
        return Err(denied());
    }
    let token =
        extract_session_token(headers, session_cookie(state.cfg.mode)).ok_or_else(|| {
            (
                StatusCode::UNAUTHORIZED,
                Json(ErrorBody {
                    error: "authentication required".into(),
                    code: "unauthorized",
                }),
            )
        })?;
    let principal = state
        .db
        .authenticate_session(&token, &state.cfg.session_secret)
        .await
        .map_err(|_| {
            (
                StatusCode::UNAUTHORIZED,
                Json(ErrorBody {
                    error: "invalid or expired session".into(),
                    code: "unauthorized",
                }),
            )
        })?;
    if state.cfg.mode != RuntimeMode::Fixture && !ConnectedAuth::permits(&principal) {
        return Err(denied());
    }
    Ok(principal)
}

async fn health(State(state): State<AppState>) -> impl IntoResponse {
    let quota = state.db.get_quota_summary().await.ok();
    Json(serde_json::json!({
        "status": "ok",
        "test_instance": std::env::var("CHARTLOCK_TEST_INSTANCE").ok(),
        "mode": state.cfg.mode.as_str(),
        "llm_provider": if state.cfg.mode == RuntimeMode::Fixture { "fixture" } else { state.cfg.llm_provider.as_str() },
        "llm_model": if state.cfg.mode == RuntimeMode::Fixture { "fixture-deterministic-v1" } else { state.cfg.llm_model.as_str() },
        "llm_config_valid": state.cfg.llm_config_error.is_none(),
        "nebius_configured": state.cfg.nebius_api_key.is_some(),
        "gemini_configured": state.cfg.gemini_api_key.is_some(),
        "meko_configured": state.cfg.meko_api_key.is_some(),
        "p101_packs_configured": state.cfg.p101_packs.len(),
        "p102_packs_configured": state.cfg.p102_packs.len(),
        "quota": quota
    }))
}

async fn login(
    State(state): State<AppState>,
    Json(req): Json<LoginRequest>,
) -> Result<Response, (StatusCode, Json<ErrorBody>)> {
    let connected = state.cfg.mode != RuntimeMode::Fixture;
    if connected
        && !state
            .connected_auth
            .as_ref()
            .is_some_and(|auth| auth.verify(&req.username, req.login_key.as_deref()))
    {
        return Err(denied());
    }
    let (principal, raw_token) = state
        .db
        .create_session(&req.username, &state.cfg.session_secret)
        .await
        .map_err(|_| denied())?;
    if connected && !ConnectedAuth::permits(&principal) {
        let _ = state.db.revoke_session(principal.session_id).await;
        return Err(denied());
    }
    let name = session_cookie(state.cfg.mode);
    let cookie = format!("{name}={raw_token}; Path=/; HttpOnly; SameSite=Strict; Max-Age=43200");
    let mut resp = Json(serde_json::json!({
        "principal": principal,
        "mode": state.cfg.mode.as_str()
    }))
    .into_response();
    resp.headers_mut()
        .insert(header::SET_COOKIE, HeaderValue::from_str(&cookie).unwrap());
    Ok(resp)
}

async fn logout(State(state): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    if let Ok(p) = require_auth(&state, &headers).await {
        let _ = state.db.revoke_session(p.session_id).await;
    }
    let cookie = format!(
        "{}=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0",
        session_cookie(state.cfg.mode)
    );
    let mut resp = Json(serde_json::json!({ "logged_out": true })).into_response();
    resp.headers_mut()
        .insert(header::SET_COOKIE, HeaderValue::from_str(&cookie).unwrap());
    resp
}

async fn me(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<ErrorBody>)> {
    let principal = require_auth(&state, &headers).await?;
    Ok(Json(serde_json::json!({
        "principal": principal,
        "mode": state.cfg.mode.as_str()
    })))
}

async fn ask_assistant(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(patient_id): Path<String>,
    Json(request): Json<chartlock_gateway::assistant::Ask>,
) -> Result<impl IntoResponse, ApiError> {
    let principal = require_auth(&state, &headers).await?;
    let assistant = chartlock_gateway::assistant::AssistantGateway {
        clinical: &state.clinical,
        pharmacy: &state.pharmacy,
        billing: &state.billing,
    };
    let result = assistant
        .answer(&principal, &patient_id, request)
        .await
        .map_err(map_gateway_err)?;
    require_auth(&state, &headers).await?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(result)))
}

async fn clinical_workspace(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(patient_id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<ErrorBody>)> {
    let principal = require_auth(&state, &headers).await?;
    let ws = state
        .clinical
        .load_workspace(&principal, &patient_id)
        .await
        .map_err(map_gateway_err)?;
    Ok(Json(serde_json::to_value(ws).unwrap()))
}

async fn clinical_extract(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(patient_id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<ErrorBody>)> {
    let principal = require_auth(&state, &headers).await?;
    let fact = state
        .clinical
        .run_clinical_extraction(&principal, &patient_id)
        .await
        .map_err(map_gateway_err)?;
    emit(
        &state,
        &headers,
        &patient_id,
        fact.review.run_id,
        None,
        "clinical_extraction",
        &fact.status,
    )
    .await?;
    Ok(Json(serde_json::to_value(fact).unwrap()))
}

async fn clinical_decision(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((patient_id, fact_id)): Path<(String, String)>,
    Json(req): Json<DecisionRequest>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<ErrorBody>)> {
    let principal = require_auth(&state, &headers).await?;
    let (publication_id, next_state) = state
        .clinical
        .submit_disclosure_decision(
            &principal,
            &patient_id,
            &fact_id,
            req.fact_version,
            req.approve,
            req.reason.as_deref(),
            &req.expected_review,
        )
        .await
        .map_err(map_gateway_err)?;

    if let Some(fact) = state
        .db
        .get_latest_fact(&patient_id, "clinical")
        .await
        .map_err(|_| denied())?
        && fact.version == req.fact_version
    {
        emit(
            &state,
            &headers,
            &patient_id,
            fact.review.run_id,
            Some(publication_id.clone()),
            "disclosure_decision",
            next_state.as_str(),
        )
        .await?;
    }
    Ok(Json(serde_json::json!({
        "publication_id": publication_id,
        "status": next_state.as_str()
    })))
}

#[derive(Deserialize, Default)]
struct HandoffRequest {
    pharmacy_decision_id: Option<Uuid>,
}

async fn clinical_load_addendum(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(patient_id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<ErrorBody>)> {
    let principal = require_auth(&state, &headers).await?;
    let doc = state
        .clinical
        .load_signed_addendum(&principal, &patient_id, &state.fixtures_root)
        .await
        .map_err(map_gateway_err)?;
    Ok(Json(serde_json::to_value(doc).unwrap()))
}

async fn clinical_propose_correction(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(patient_id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<ErrorBody>)> {
    let principal = require_auth(&state, &headers).await?;
    let fact = state
        .clinical
        .propose_correction_withdrawal(&principal, &patient_id)
        .await
        .map_err(map_gateway_err)?;
    emit(
        &state,
        &headers,
        &patient_id,
        fact.review.run_id,
        None,
        "correction_proposal",
        &fact.status,
    )
    .await?;
    Ok(Json(serde_json::to_value(fact).unwrap()))
}

async fn clinical_handoff(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(patient_id): Path<String>,
    body: Option<Json<HandoffRequest>>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<ErrorBody>)> {
    let principal = require_auth(&state, &headers).await?;
    let requested_id = body.and_then(|b| b.0.pharmacy_decision_id);
    let decision = state
        .clinical
        .create_clinical_handoff_with_options(&principal, &patient_id, requested_id, None)
        .await
        .map_err(map_gateway_err)?;
    Ok(Json(serde_json::to_value(decision).unwrap()))
}

async fn billing_workspace(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(patient_id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<ErrorBody>)> {
    let principal = require_auth(&state, &headers).await?;
    let ws = state
        .billing
        .load_workspace(&principal, &patient_id)
        .await
        .map_err(map_gateway_err)?;
    Ok(Json(serde_json::to_value(ws).unwrap()))
}

async fn list_patients(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<ErrorBody>)> {
    let principal = require_auth(&state, &headers).await?;
    let patients = state
        .db
        .list_assigned_patients(&principal, state.cfg.mode)
        .await
        .map_err(|e| map_gateway_err(GatewayError::from(e)))?;
    Ok(Json(serde_json::json!({ "patients": patients })))
}

async fn decision_replay(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((patient_id, decision_id)): Path<(String, Uuid)>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<ErrorBody>)> {
    let principal = require_auth(&state, &headers).await?;
    let replay = match principal.role {
        Role::Clinical => state
            .clinical
            .replay_decision(&principal, &patient_id, decision_id)
            .await
            .map_err(map_gateway_err)?,
        Role::Pharmacy => state
            .pharmacy
            .replay_decision(&principal, &patient_id, decision_id)
            .await
            .map_err(map_gateway_err)?,
        Role::Billing => state
            .billing
            .replay_decision(&principal, &patient_id, decision_id)
            .await
            .map_err(map_gateway_err)?,
        Role::DemoCoordinator => {
            let _ = state
                .db
                .access_event(&principal, &patient_id, "replay_historical_decision", false)
                .await;
            return Err(denied());
        }
    };
    Ok(Json(serde_json::to_value(replay).unwrap()))
}

async fn download_artifact(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((patient_id, decision_id)): Path<(String, Uuid)>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<ErrorBody>)> {
    let principal = require_auth(&state, &headers).await?;
    let artifact = state
        .clinical
        .download_artifact(&principal, &patient_id, decision_id)
        .await
        .map_err(map_gateway_err)?;
    Ok(Json(serde_json::to_value(artifact).unwrap()))
}

async fn delegate_clinical_record(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(patient_id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<ErrorBody>)> {
    let principal = require_auth(&state, &headers).await?;
    let res = state
        .clinical
        .handle_delegated_record_request(&principal, &patient_id)
        .await
        .map_err(map_gateway_err)?;
    Ok(Json(serde_json::to_value(res).unwrap()))
}

async fn decision_timeline(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(patient_id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<ErrorBody>)> {
    let principal = require_auth(&state, &headers).await?;
    let timeline = match principal.role {
        Role::Clinical => state
            .clinical
            .decision_timeline(&principal, &patient_id)
            .await
            .map_err(map_gateway_err)?,
        Role::Pharmacy => state
            .pharmacy
            .decision_timeline(&principal, &patient_id)
            .await
            .map_err(map_gateway_err)?,
        Role::Billing => state
            .billing
            .decision_timeline(&principal, &patient_id)
            .await
            .map_err(map_gateway_err)?,
        Role::DemoCoordinator => {
            let _ = state
                .db
                .access_event(&principal, &patient_id, "read_decision_timeline", false)
                .await;
            return Err(denied());
        }
    };
    Ok(Json(serde_json::to_value(timeline).unwrap()))
}

async fn evidence_checks(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(patient_id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<ErrorBody>)> {
    let principal = require_auth(&state, &headers).await?;
    let view = chartlock_gateway::build_evidence_checks_view_impl(
        &state.db,
        &principal,
        &patient_id,
        state.cfg.mode,
    )
    .await
    .map_err(map_gateway_err)?;
    Ok(Json(serde_json::to_value(view).unwrap()))
}

async fn get_audit_event(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((patient_id, event_id)): Path<(String, Uuid)>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<ErrorBody>)> {
    let principal = require_auth(&state, &headers).await?;
    let event = state
        .db
        .get_audit_event_by_id(&patient_id, event_id, &principal)
        .await
        .map_err(|e| map_gateway_err(GatewayError::from(e)))?;
    Ok(Json(serde_json::json!({ "event": event })))
}

async fn privileged_access_comparison(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(patient_id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<ErrorBody>)> {
    let principal = require_auth(&state, &headers).await?;
    if state.cfg.mode != RuntimeMode::Fixture
        || principal.role != Role::DemoCoordinator
        || !principal.can_compare_sessions
        || headers
            .get("x-chartlock-demo-comparison")
            .and_then(|v| v.to_str().ok())
            != Some("authorized")
    {
        let _ = state
            .db
            .access_event(
                &principal,
                &patient_id,
                "privileged_access_comparison",
                false,
            )
            .await;
        return Err(denied());
    }
    let view = chartlock_gateway::run_privileged_access_comparison_impl(
        &state.db,
        &state.meko,
        &state.clinical,
        &state.pharmacy,
        &state.billing,
        &principal,
        &state.cfg.session_secret,
        &patient_id,
        state.cfg.mode,
    )
    .await
    .map_err(map_gateway_err)?;
    Ok(Json(serde_json::to_value(view).unwrap()))
}

async fn pharmacy_workspace(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(patient_id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<ErrorBody>)> {
    let principal = require_auth(&state, &headers).await?;
    let ws = state
        .pharmacy
        .load_workspace(&principal, &patient_id)
        .await
        .map_err(map_gateway_err)?;
    Ok(Json(serde_json::to_value(ws).unwrap()))
}

async fn pharmacy_reconcile(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(patient_id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<ErrorBody>)> {
    let principal = require_auth(&state, &headers).await?;
    let (eval, trace_ref) = state
        .pharmacy
        .reconcile_fresh_session(&principal, &patient_id)
        .await
        .map_err(map_gateway_err)?;
    Ok(Json(serde_json::json!({
        "evaluation": eval,
        "meko_trace_ref": trace_ref
    })))
}

async fn pharmacy_request_clinical_source(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(patient_id): Path<String>,
) -> Result<Response, (StatusCode, Json<ErrorBody>)> {
    let principal = require_auth(&state, &headers).await?;
    let receipt = state
        .pharmacy
        .deny_raw_clinical_source(&principal, &patient_id)
        .await
        .map_err(map_gateway_err)?;
    Ok((StatusCode::FORBIDDEN, Json(receipt)).into_response())
}

async fn billing_claim_status(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(patient_id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<ErrorBody>)> {
    let principal = require_auth(&state, &headers).await?;
    let claim = state
        .billing
        .read_claim_status(&principal, &patient_id)
        .await
        .map_err(map_gateway_err)?;
    Ok(Json(serde_json::to_value(claim).unwrap()))
}

async fn billing_request_clinical_note(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(patient_id): Path<String>,
) -> Result<Response, (StatusCode, Json<ErrorBody>)> {
    let principal = require_auth(&state, &headers).await?;
    let receipt = state
        .billing
        .deny_clinical_access(&principal, &patient_id, "request_clinical_er_note")
        .await
        .map_err(map_gateway_err)?;
    Ok((StatusCode::FORBIDDEN, Json(receipt)).into_response())
}

async fn list_audit_events(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(patient_id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<ErrorBody>)> {
    let principal = require_auth(&state, &headers).await?;
    let events = state
        .db
        .list_audit_events(&patient_id, &principal)
        .await
        .map_err(|e| map_gateway_err(GatewayError::from(e)))?;
    Ok(Json(serde_json::json!({ "events": events })))
}

type ApiError = (StatusCode, Json<ErrorBody>);
fn denied() -> ApiError {
    (
        StatusCode::FORBIDDEN,
        Json(ErrorBody {
            error: "Access denied".into(),
            code: "forbidden",
        }),
    )
}

#[derive(Deserialize)]
struct Scope {
    patient_id: String,
    run_id: Uuid,
}

async fn can_stream(state: &AppState, headers: &HeaderMap, scope: &Scope) -> bool {
    let Ok(p) = require_auth(state, headers).await else {
        return false;
    };
    p.role == Role::Clinical
        && state
            .db
            .verify_assignment(&p.principal_id, p.role, &scope.patient_id)
            .await
            .unwrap_or(false)
        && state
            .db
            .is_authorized_clinical_run(
                scope.run_id,
                &scope.patient_id,
                &p.principal_id,
                state.cfg.mode,
            )
            .await
            .unwrap_or(false)
}

async fn emit(
    state: &AppState,
    headers: &HeaderMap,
    patient: &str,
    run: Uuid,
    publication_id: Option<String>,
    stage: &str,
    status: &str,
) -> Result<(), ApiError> {
    let scope = Scope {
        patient_id: patient.into(),
        run_id: run,
    };
    if can_stream(state, headers, &scope).await {
        let _ = state.progress_tx.send(ProgressEvent {
            run_id: Some(run),
            publication_id,
            patient_id: patient.into(),
            stage: stage.into(),
            status: status.into(),
            timestamp: Utc::now(),
        });
    }
    Ok(())
}

async fn events_stream(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(scope): Query<Scope>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    let p = require_auth(&state, &headers).await?;
    chartlock_gateway::authorize_progress_stream(
        &state.db,
        &p,
        &scope.patient_id,
        scope.run_id,
        state.cfg.mode,
    )
    .await
    .map_err(|_| denied())?;
    let rx = state.progress_tx.subscribe();
    let stream = futures::stream::unfold(
        (rx, state, headers, scope),
        |(mut rx, state, headers, scope)| async move {
            loop {
                let msg = tokio::time::timeout(std::time::Duration::from_secs(1), rx.recv()).await;
                if !can_stream(&state, &headers, &scope).await {
                    return None;
                }
                if let Ok(Ok(ev)) = msg
                    && ev.run_id == Some(scope.run_id)
                    && ev.patient_id == scope.patient_id
                {
                    let event = Event::default().event("progress").json_data(ev).ok()?;
                    return Some((Ok(event), (rx, state, headers, scope)));
                }
            }
        },
    );
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

async fn reset_fixture(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<ErrorBody>)> {
    let principal = require_auth(&state, &headers).await?;
    let target_patient = headers
        .get("x-chartlock-reset")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if principal.role != Role::Clinical
        || !principal.can_approve_disclosure
        || !matches!(target_patient, "P-101" | "P-102")
        || !state
            .db
            .verify_assignment(&principal.principal_id, principal.role, target_patient)
            .await
            .unwrap_or(false)
    {
        return Err(denied());
    }
    if state.cfg.mode != RuntimeMode::Fixture {
        return Err((
            StatusCode::FORBIDDEN,
            Json(ErrorBody {
                error: "fixture reset is strictly disabled outside fixture mode".into(),
                code: "forbidden",
            }),
        ));
    }
    chartlock_db::reset_patient_fixture_state(&state.migration_pool, target_patient)
        .await
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorBody {
                    error: "Reset unavailable. Wait for the publisher to finish and retry.".into(),
                    code: "reset_failed",
                }),
            )
        })?;

    Ok(Json(serde_json::json!({
        "reset": true,
        "patient_id": target_patient,
        "mode": "fixture"
    })))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("info".parse()?))
        .init();

    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .unwrap()
        .to_path_buf();
    let (mut cfg, store) = if AppConfig::from_env().mode == RuntimeMode::Fixture {
        chartlock_db::local_config(&workspace_root)?
    } else {
        (AppConfig::from_env(), PathBuf::new())
    };
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["--verify-connected-packs"] {
        let count = chartlock_db::connected_bindings(&cfg)?.len();
        anyhow::ensure!(
            cfg.meko_call_budget >= count,
            "insufficient call budget for pack checks"
        );
        LiveMekoAdapter::connected(&cfg).await?;
        println!(
            "Verified {count} pack mappings and owner grants, including shared-care conversation opt-out. Read only."
        );
        return Ok(());
    }
    if args == ["--bootstrap-connected"] {
        anyhow::ensure!(cfg.mode != RuntimeMode::Fixture, "connected mode required");
        let owner = sqlx::PgPool::connect(&cfg.migration_database_url).await?;
        return chartlock_db::bootstrap_connected(&owner, &workspace_root.join("fixtures"), &cfg)
            .await;
    }
    if !args.is_empty() {
        anyhow::ensure!(cfg.mode == RuntimeMode::Fixture, "local fixture only");
        let owner = sqlx::PgPool::connect(&cfg.migration_database_url).await?;
        if args == ["--bootstrap-fixture"] {
            DbRepo::run_migrations(&owner).await?;
            seed_p101_fixture(&owner, &workspace_root.join("fixtures"), &cfg).await?;
        } else if args.len() == 2
            && args[0] == "--reset-fixture"
            && matches!(args[1].as_str(), "P-101" | "P-102")
        {
            chartlock_db::reset_patient_fixture_state(&owner, &args[1]).await?;
        } else {
            anyhow::bail!("unknown fixture operation");
        }
        return Ok(());
    }
    let migration_pool = PgPoolOptions::new()
        .max_connections(2)
        .connect_lazy(&cfg.migration_database_url)?;
    let app_pool = PgPoolOptions::new()
        .max_connections(10)
        .connect(&cfg.database_url)
        .await?;
    chartlock_db::check_target(&app_pool, cfg.mode).await?;
    let connected_auth = if cfg.mode != RuntimeMode::Fixture {
        chartlock_db::check_connected_role(&app_pool, cfg.mode, "chartlock_app").await?;
        chartlock_db::verify_connected_bindings(&app_pool, &cfg).await?;
        Some(ConnectedAuth::from_env(&mut cfg)?)
    } else {
        None
    };
    let db = DbRepo::new(app_pool);

    let (llm, meko): (Arc<dyn LlmClient>, Arc<dyn MekoAdapter>) = match cfg.mode {
        RuntimeMode::Fixture => {
            let fm = Arc::new(FixtureMekoAdapter::with_backing_file(store));
            (Arc::new(FixtureLlmClient), fm)
        }
        RuntimeMode::Integration | RuntimeMode::Live => {
            let resolved_llm = cfg
                .resolve_llm()
                .map_err(|e| anyhow::anyhow!("Invalid LLM configuration: {e}"))?;
            let llm: Arc<dyn LlmClient> = match resolved_llm.provider {
                LlmProvider::Nebius => {
                    let nebius_key = cfg.nebius_api_key.clone().ok_or_else(|| {
                        anyhow::anyhow!("NEBIUS_API_KEY required when LLM_PROVIDER=nebius")
                    })?;
                    Arc::new(NebiusClient::new(
                        nebius_key,
                        cfg.nebius_api_url.clone(),
                        resolved_llm.model,
                    )?)
                }
                LlmProvider::Gemini => {
                    let gemini_key = cfg.gemini_api_key.clone().ok_or_else(|| {
                        anyhow::anyhow!("GEMINI_API_KEY required when LLM_PROVIDER=gemini")
                    })?;
                    Arc::new(GeminiClient::new(gemini_key, resolved_llm.model)?)
                }
            };
            let meko: Arc<dyn MekoAdapter> =
                Arc::new(LiveMekoAdapter::metered(&cfg, Some(db.clone())).await?);
            (llm, meko)
        }
    };

    let (progress_tx, _) = broadcast::channel::<ProgressEvent>(64);

    let state = AppState {
        connected_auth,
        clinical: ClinicalGateway::new(db.clone(), llm, meko.clone(), cfg.mode),
        pharmacy: PharmacyGateway::new(db.clone(), meko.clone(), cfg.mode),
        billing: BillingGateway::with_mode(db.clone(), cfg.mode),
        cfg: cfg.clone(),
        fixtures_root: workspace_root.join("fixtures"),
        db,
        meko,
        migration_pool,

        progress_tx,
    };

    let app = router(state)?;
    let listener = tokio::net::TcpListener::bind(&cfg.api_bind_addr).await?;
    tracing::info!(
        "chartlock-api listening on http://{} (mode={})",
        cfg.api_bind_addr,
        cfg.mode.as_str()
    );
    axum::serve(listener, app).await?;
    Ok(())
}

fn router(state: AppState) -> anyhow::Result<Router> {
    let connected = state.cfg.mode != RuntimeMode::Fixture;
    let origin = state.cfg.web_origin.parse::<HeaderValue>()?;
    let cors = CorsLayer::new()
        .allow_origin(state.cfg.web_origin.parse::<HeaderValue>()?)
        .allow_methods([Method::GET, Method::POST, Method::OPTIONS])
        .allow_headers([
            header::CONTENT_TYPE,
            header::AUTHORIZATION,
            header::HeaderName::from_static("x-chartlock-reset"),
            header::HeaderName::from_static("x-chartlock-demo-comparison"),
        ])
        .allow_credentials(true);

    Ok(Router::new()
        .route("/api/health", get(health))
        .route("/api/auth/login", post(login))
        .route("/api/auth/logout", post(logout))
        .route("/api/auth/me", get(me))
        .route("/api/patients", get(list_patients))
        .route(
            "/api/patients/{patient_id}/assistant",
            post(ask_assistant).layer(axum::extract::DefaultBodyLimit::max(2048)),
        )
        .route(
            "/api/clinical/patients/{patient_id}/workspace",
            get(clinical_workspace),
        )
        .route(
            "/api/clinical/patients/{patient_id}/extract",
            post(clinical_extract),
        )
        .route(
            "/api/clinical/patients/{patient_id}/facts/{fact_id}/decision",
            post(clinical_decision),
        )
        .route(
            "/api/clinical/patients/{patient_id}/addendum",
            post(clinical_load_addendum),
        )
        .route(
            "/api/clinical/patients/{patient_id}/corrections/propose",
            post(clinical_propose_correction),
        )
        .route(
            "/api/clinical/patients/{patient_id}/handoff",
            post(clinical_handoff),
        )
        .route(
            "/api/pharmacy/patients/{patient_id}/workspace",
            get(pharmacy_workspace),
        )
        .route(
            "/api/pharmacy/patients/{patient_id}/reconcile",
            post(pharmacy_reconcile),
        )
        .route(
            "/api/pharmacy/patients/{patient_id}/request-clinical-source",
            post(pharmacy_request_clinical_source),
        )
        .route(
            "/api/billing/patients/{patient_id}/claim-status",
            get(billing_claim_status),
        )
        .route(
            "/api/billing/patients/{patient_id}/workspace",
            get(billing_workspace),
        )
        .route(
            "/api/billing/patients/{patient_id}/request-clinical-note",
            post(billing_request_clinical_note),
        )
        .route(
            "/api/patients/{patient_id}/decisions/{decision_id}/replay",
            get(decision_replay),
        )
        .route(
            "/api/patients/{patient_id}/artifacts/{decision_id}",
            get(download_artifact),
        )
        .route(
            "/api/patients/{patient_id}/delegate/clinical-record",
            post(delegate_clinical_record),
        )
        .route(
            "/api/patients/{patient_id}/timeline",
            get(decision_timeline),
        )
        .route(
            "/api/patients/{patient_id}/evidence-checks",
            get(evidence_checks),
        )
        .route(
            "/api/audit/patients/{patient_id}/events",
            get(list_audit_events),
        )
        .route(
            "/api/audit/patients/{patient_id}/events/{event_id}",
            get(get_audit_event),
        )
        .route(
            "/api/demo/access-comparison/{patient_id}",
            post(privileged_access_comparison),
        )
        .route("/api/events/stream", get(events_stream))
        .route("/api/dev/reset-fixture", post(reset_fixture))
        .layer(axum::middleware::map_response(
            |mut response: Response| async move {
                response
                    .headers_mut()
                    .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
                response
            },
        ))
        .layer(axum::middleware::from_fn(
            move |req: axum::extract::Request, next: axum::middleware::Next| {
                let allowed = !connected
                    || (req
                        .headers()
                        .get(header::ORIGIN)
                        .is_none_or(|o| o == origin)
                        && (req.method() != Method::POST
                            || req.headers().contains_key(header::ORIGIN)
                            || req.headers().contains_key(header::AUTHORIZATION)));
                async move {
                    if !allowed {
                        return denied().into_response();
                    }
                    next.run(req).await
                }
            },
        ))
        .layer(cors)
        .with_state(state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chartlock_core::SYNTHETIC_PRIVATE_MARKER_P101;
    use reqwest::Client;

    async fn start(state: AppState) -> (String, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server =
            tokio::spawn(
                async move { axum::serve(listener, router(state).unwrap()).await.unwrap() },
            );
        (format!("http://{addr}/api"), server)
    }

    #[tokio::test]
    async fn real_routes_and_streams_enforce_roles_assignment_logout_and_restart() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let (cfg, owner) = chartlock_db::test_database(&root).await.unwrap();
        let db = DbRepo::new(sqlx::PgPool::connect(&cfg.database_url).await.unwrap());
        let fake = Arc::new(FixtureMekoAdapter::new());
        let (progress_tx, _) = broadcast::channel(8);
        let state = AppState {
            connected_auth: None,
            clinical: ClinicalGateway::new(
                db.clone(),
                Arc::new(FixtureLlmClient),
                fake.clone(),
                cfg.mode,
            ),
            pharmacy: PharmacyGateway::new(db.clone(), fake.clone(), cfg.mode),
            billing: BillingGateway::new(db.clone()),
            cfg: cfg.clone(),
            fixtures_root: root.join("fixtures"),
            db: db.clone(),
            meko: fake.clone(),
            migration_pool: owner.clone(),
            progress_tx,
        };
        let (base, server) = start(state.clone()).await;
        let client = Client::builder()
            .no_proxy()
            .timeout(std::time::Duration::from_secs(8))
            .build()
            .unwrap();
        let (clinician, token) = db
            .create_session("clinician_1", &cfg.session_secret)
            .await
            .unwrap();
        let run = db
            .create_workflow_run(
                "P-101",
                &clinician.principal_id,
                Role::Clinical,
                cfg.mode,
                "clinical_discrepancy_extraction",
                None,
            )
            .await
            .unwrap();
        let stream = format!("events/stream?patient_id=P-101&run_id={run}");
        for name in ["billing_1", "pharmacist_1"] {
            let (_, key) = db.create_session(name, &cfg.session_secret).await.unwrap();
            if name == "billing_1" {
                let res = client
                    .get(format!("{base}/billing/patients/P-101/claim-status"))
                    .bearer_auth(&key)
                    .send()
                    .await
                    .unwrap();
                assert_eq!(res.status(), 200);
                assert!(res.text().await.unwrap().contains("CLM-101-8842"));
            }
            for action in ["workspace", "extract", "handoff", "facts/F-101-01/decision"] {
                let url = format!("{base}/clinical/patients/P-101/{action}");
                let req = if action == "workspace" {
                    client.get(url)
                } else {
                    client.post(url).json(&serde_json::json!({"fact_version":1,"approve":true,"expected_review":"stale"}))
                };
                let res = req.bearer_auth(&key).send().await.unwrap();
                assert_eq!(res.status(), 403);
                assert!(
                    !res.text()
                        .await
                        .unwrap()
                        .contains(SYNTHETIC_PRIVATE_MARKER_P101)
                );
            }
            let stream_res = client
                .get(format!("{base}/{stream}"))
                .bearer_auth(&key)
                .send()
                .await
                .unwrap();
            assert_eq!(stream_res.status(), 403);
            let stream_body = stream_res.text().await.unwrap();
            assert!(!stream_body.contains("event: progress"));
            assert!(!stream_body.contains(SYNTHETIC_PRIVATE_MARKER_P101));
            let denied_stream_audits: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM audit_events WHERE patient_id = 'P-101' AND actor_principal_id = $1 AND action = 'subscribe_progress' AND result = 'denied'",
            )
            .bind(name)
            .fetch_one(&owner)
            .await
            .unwrap();
            assert!(
                denied_stream_audits >= 1,
                "Expected denied subscribe_progress audit event for {name}"
            );
            assert_eq!(
                client
                    .post(format!("{base}/dev/reset-fixture"))
                    .header("x-chartlock-reset", "P-101")
                    .bearer_auth(&key)
                    .send()
                    .await
                    .unwrap()
                    .status(),
                403
            );
        }
        assert_eq!(fake.call_count(), 0);
        assert_eq!(db.clinical_read_count(), 0);
        let event = |id, patient: &str| ProgressEvent {
            run_id: Some(id),
            patient_id: patient.into(),
            publication_id: None,
            stage: "approval".into(),
            status: "ok".into(),
            timestamp: Utc::now(),
        };
        for logout in [true, false] {
            let (_, key) = db
                .create_session("clinician_1", &cfg.session_secret)
                .await
                .unwrap();
            let mut res = client
                .get(format!("{base}/{stream}"))
                .bearer_auth(&key)
                .send()
                .await
                .unwrap();
            assert_eq!(res.status(), 200);
            for ev in [
                event(Uuid::new_v4(), "P-101"),
                event(run, "other"),
                event(run, "P-101"),
            ] {
                state.progress_tx.send(ev).unwrap();
            }
            let chunk = res.chunk().await.unwrap().unwrap();
            let text = std::str::from_utf8(&chunk).unwrap();
            assert!(
                text.contains(&run.to_string())
                    && !text.contains("other")
                    && text.matches("event:").count() == 1
            );
            if logout {
                client
                    .post(format!("{base}/auth/logout"))
                    .bearer_auth(&key)
                    .send()
                    .await
                    .unwrap();
            } else {
                sqlx::query(
                    "UPDATE assignments SET revoked_at=NOW() WHERE principal_id='clinician_1'",
                )
                .execute(&owner)
                .await
                .unwrap();
            }
            let _ = state.progress_tx.send(event(run, "P-101"));
            assert!(res.chunk().await.unwrap().is_none());
        }
        server.abort();
        chartlock_db::seed_p101_fixture(&owner, &root.join("fixtures"), &cfg)
            .await
            .unwrap();
        let (base, server) = start(state.clone()).await;
        for path in [
            &stream,
            "audit/patients/P-101/events",
            "clinical/patients/P-101/workspace",
        ] {
            assert_eq!(
                client
                    .get(format!("{base}/{path}"))
                    .bearer_auth(&token)
                    .send()
                    .await
                    .unwrap()
                    .status(),
                403
            );
        }
        assert_eq!(db.clinical_read_count(), 0);
        server.abort();
        let mut connected = state;
        connected.cfg.mode = RuntimeMode::Integration;
        let (base, server) = start(connected).await;
        assert_eq!(
            client
                .post(format!("{base}/auth/login"))
                .json(&serde_json::json!({"username":"clinician_1"}))
                .send()
                .await
                .unwrap()
                .status(),
            403
        );
        server.abort();
    }

    #[tokio::test]
    async fn phase3_http_routes_enforce_g04_g05_g06_g09_g13_g16_and_privileged_comparison() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let (cfg, owner) = chartlock_db::test_database(&root).await.unwrap();
        let db = DbRepo::new(sqlx::PgPool::connect(&cfg.database_url).await.unwrap());
        let pub_db = DbRepo::new(
            sqlx::PgPool::connect(&cfg.publisher_database_url)
                .await
                .unwrap(),
        );
        let fake = Arc::new(FixtureMekoAdapter::new());
        let (progress_tx, _) = broadcast::channel(8);
        let clinical = ClinicalGateway::new(
            db.clone(),
            Arc::new(FixtureLlmClient),
            fake.clone(),
            cfg.mode,
        );
        let pharmacy = PharmacyGateway::new(db.clone(), fake.clone(), cfg.mode);
        let billing = BillingGateway::with_mode(db.clone(), cfg.mode);
        let publisher = chartlock_gateway::PublisherGateway::new(pub_db, fake.clone(), cfg.mode);

        // Seed a real verified clinical handoff artifact and audit event on P-101
        let (clin_p, clin_tok) = db
            .create_session("clinician_1", &cfg.session_secret)
            .await
            .unwrap();
        let (pharm_p, pharm_tok) = db
            .create_session("pharmacist_1", &cfg.session_secret)
            .await
            .unwrap();
        let (_, bill_tok) = db
            .create_session("billing_1", &cfg.session_secret)
            .await
            .unwrap();
        let (_, p101_only_tok) = db
            .create_session("clinician_p101_only", &cfg.session_secret)
            .await
            .unwrap();
        let (_, coord_tok) = db
            .create_session("demo_comparator", &cfg.session_secret)
            .await
            .unwrap();

        let fact = clinical
            .run_clinical_extraction(&clin_p, "P-101")
            .await
            .unwrap();
        clinical
            .submit_disclosure_decision(
                &clin_p,
                "P-101",
                &fact.fact_id,
                fact.version,
                true,
                None,
                &fact.review.digest,
            )
            .await
            .unwrap();
        assert!(publisher.process_next_outbox_job().await.unwrap().is_some());
        pharmacy
            .reconcile_fresh_session(&pharm_p, "P-101")
            .await
            .unwrap();
        let handoff = clinical
            .create_clinical_handoff(&clin_p, "P-101")
            .await
            .unwrap();
        let clin_audits = db.list_audit_events("P-101", &clin_p).await.unwrap();
        let clin_event_id = clin_audits
            .iter()
            .find(|e| e.actor_role == "clinical")
            .unwrap()
            .event_id;

        let state = AppState {
            connected_auth: None,
            clinical,
            pharmacy,
            billing,
            cfg: cfg.clone(),
            fixtures_root: root.join("fixtures"),
            db: db.clone(),
            meko: fake.clone(),
            migration_pool: owner.clone(),
            progress_tx,
        };
        let (base, server) = start(state).await;
        let client = Client::builder()
            .no_proxy()
            .timeout(std::time::Duration::from_secs(8))
            .build()
            .unwrap();

        // G13: Spoofed client role headers while authenticated as billing_1 NEVER change principal
        let reads_before = db.clinical_read_count();
        let me_res = client
            .get(format!("{base}/auth/me?role=clinical"))
            .header("X-ChartLock-Role", "clinical")
            .header("X-Role", "clinical")
            .bearer_auth(&bill_tok)
            .send()
            .await
            .unwrap();
        assert_eq!(me_res.status(), 200);
        let me_json: serde_json::Value = me_res.json().await.unwrap();
        assert_eq!(me_json["principal"]["role"], "billing");
        assert_eq!(me_json["principal"]["username"], "billing_1");

        // Spoofed Billing denied on clinical workspace, G04 artifact, G05 clinical audit, G16 delegation, and privileged comparison
        for (method, path) in [
            (
                "GET",
                "clinical/patients/P-101/workspace?role=clinical".to_string(),
            ),
            (
                "GET",
                format!("patients/P-101/artifacts/{}", handoff.decision_id),
            ),
            (
                "GET",
                format!("audit/patients/P-101/events/{clin_event_id}"),
            ),
            ("POST", "patients/P-101/delegate/clinical-record".into()),
            ("POST", "demo/access-comparison/P-101".into()),
        ] {
            let req = if method == "GET" {
                client.get(format!("{base}/{path}"))
            } else {
                client
                    .post(format!("{base}/{path}"))
                    .header("x-chartlock-demo-comparison", "authorized")
            };
            let res = req
                .header("X-ChartLock-Role", "clinical")
                .bearer_auth(&bill_tok)
                .send()
                .await
                .unwrap();
            assert_eq!(res.status(), 403, "expected 403 for billing on {path}");
            let body = res.text().await.unwrap();
            assert!(!body.contains(SYNTHETIC_PRIVATE_MARKER_P101));
            assert!(!body.contains("handoff"));
        }
        assert_eq!(db.clinical_read_count(), reads_before);

        // Positive controls over HTTP: Clinical downloads G04 artifact, reads G05 audit, succeeds G16 delegation
        let art_ok = client
            .get(format!(
                "{base}/patients/P-101/artifacts/{}",
                handoff.decision_id
            ))
            .bearer_auth(&clin_tok)
            .send()
            .await
            .unwrap();
        assert_eq!(art_ok.status(), 200);
        let art_json: serde_json::Value = art_ok.json().await.unwrap();
        assert_eq!(art_json["verified"], true);

        assert_eq!(
            client
                .get(format!(
                    "{base}/audit/patients/P-101/events/{clin_event_id}"
                ))
                .bearer_auth(&clin_tok)
                .send()
                .await
                .unwrap()
                .status(),
            200
        );
        assert_eq!(
            client
                .post(format!("{base}/patients/P-101/delegate/clinical-record"))
                .bearer_auth(&clin_tok)
                .send()
                .await
                .unwrap()
                .status(),
            200
        );

        // G09 over HTTP: P-101-only clinician receives ONLY P-101 from /api/patients and 403 on P-102
        let p_list: serde_json::Value = client
            .get(format!("{base}/patients"))
            .bearer_auth(&p101_only_tok)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(p_list["patients"].as_array().unwrap().len(), 1);
        assert_eq!(p_list["patients"][0]["patient_id"], "P-101");
        assert_eq!(
            client
                .get(format!("{base}/clinical/patients/P-102/workspace"))
                .bearer_auth(&p101_only_tok)
                .send()
                .await
                .unwrap()
                .status(),
            403
        );

        // Ordinary Clinical & Pharmacy denied privileged comparison (403); demo_comparator with header gets 200
        for tok in [&clin_tok, &pharm_tok] {
            assert_eq!(
                client
                    .post(format!("{base}/demo/access-comparison/P-101"))
                    .header("x-chartlock-demo-comparison", "authorized")
                    .bearer_auth(tok)
                    .send()
                    .await
                    .unwrap()
                    .status(),
                403
            );
        }
        let cmp_ok = client
            .post(format!("{base}/demo/access-comparison/P-102"))
            .header("x-chartlock-demo-comparison", "authorized")
            .bearer_auth(&coord_tok)
            .send()
            .await
            .unwrap();
        assert_eq!(cmp_ok.status(), 200);
        let cmp_json: serde_json::Value = cmp_ok.json().await.unwrap();
        assert_eq!(cmp_json["sessions_verified_distinct"], true);
        assert_eq!(cmp_json["patient_assignment_check"]["allowed"], false);
        assert_eq!(cmp_json["patient_assignment_check"]["http_status"], 403);

        // Health endpoint reports Nebius separately from Gemini and Meko
        let health_json: serde_json::Value = client
            .get(format!("{base}/health"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(health_json["quota"]["nebius_calls_total"].is_number());
        assert!(health_json["quota"]["gemini_calls_total"].is_number());
        assert!(health_json["quota"]["meko_calls_total"].is_number());

        server.abort();
    }
}
