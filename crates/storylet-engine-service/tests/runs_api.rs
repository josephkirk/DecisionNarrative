use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use serde_json::{Value, json};
use storylet_engine_service::{StudioService, build_router};
use tower::ServiceExt;

#[tokio::test]
async fn mcp_run_ops_listed() {
    let service = StudioService::open_in_memory(".").unwrap();
    let response = storylet_engine_service::mcp::handle_mcp_message(
        &service,
        &json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}),
    )
    .await
    .unwrap();
    let operations =
        response["result"]["tools"][0]["inputSchema"]["properties"]["operation"]["enum"]
            .as_array()
            .unwrap();
    for op in [
        "run.list",
        "run.start",
        "run.view",
        "run.observe",
        "run.explain",
        "run.act",
        "run.rewind",
        "run.why_not",
        "run.inspect",
        "run.reload",
        "run.delete",
    ] {
        assert!(operations.contains(&json!(op)), "missing {op}");
    }
}
#[tokio::test]
async fn empty_runs_are_listed() {
    let app = build_router(StudioService::open_in_memory(".").unwrap(), None);
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/v4/runs")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(body, json!([]));
}

fn fixture() -> (std::path::PathBuf, Value) {
    let path = std::env::temp_dir().join(format!("dn-runs-{}.db", uuid::Uuid::new_v4()));
    let store = storylet_engine_service::store::Store::open(&path).unwrap();
    let location = json!({"id":"harbor","name":"Harbor","tags":["location.harbor"],"traits":[{"id":"location","template_id":"system.location","values":{}}]});
    store
        .save_content("entities", "harbor", &location.to_string(), 1, None)
        .unwrap();
    let scenario = json!({"id":"scenario","name":"Scenario","seed":7,"start_location_policy":{"mode":"fixed","location_id":"harbor"}});
    store
        .save_content("scenarios", "scenario", &scenario.to_string(), 1, None)
        .unwrap();
    let story = json!({"id":"story","title":"Story","content":{"text_template":"Hi"},"created_at":1,
  "graph":{"nodes":[
   {"id":"start","title":"Start","type":"start","text":"Start","x":0,"y":0,"width":100,"height":80},
   {"id":"choice","title":"Choice","type":"choice","choices":[{"id":"a","text":"A"},{"id":"b","text":"B"}],"x":100,"y":0,"width":100,"height":80},
   {"id":"end","title":"End","type":"end","is_terminal":true,"x":200,"y":0,"width":100,"height":80}],
  "edges":[{"id":"e1","from_node":"start","from_port":"output","to_node":"choice","to_port":"input"},
   {"id":"e2","from_node":"choice","from_port":"choice_0","to_node":"end","to_port":"input"},
   {"id":"e3","from_node":"choice","from_port":"choice_1","to_node":"end","to_port":"input"}]}});
    store
        .save_content("storylets", "story", &story.to_string(), 1, None)
        .unwrap();
    drop(store);
    (path, story)
}
async fn req(
    app: &axum::Router,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut b = Request::builder().method(method).uri(path);
    let data = if let Some(v) = body {
        b = b.header("content-type", "application/json");
        Body::from(v.to_string())
    } else {
        Body::empty()
    };
    let r = app.clone().oneshot(b.body(data).unwrap()).await.unwrap();
    let status = r.status();
    let bytes = to_bytes(r.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(json!({})))
}
#[tokio::test]
async fn start_and_act_round_trip_and_restart() {
    let (path, _) = fixture();
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (status, start) = req(
        &app,
        "POST",
        "/api/v4/runs",
        Some(json!({"start":{"kind":"beginning"},"expectedRevision":3,"idempotencyKey":"start"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{start}");
    let id = start["id"].as_str().unwrap();
    let action = start["view"]["scene"]["choices"][0]["action"].clone();
    assert!(!action.is_null(), "{start}");
    let endpoint = format!("/api/v4/runs/{id}/act");
    let body = json!({"participant":0,"action":action,"expectedRevision":0,"idempotencyKey":"one"});
    let (status, acted) = req(&app, "POST", &endpoint, Some(body.clone())).await;
    assert_eq!(status, StatusCode::OK, "{acted}");
    assert_eq!(acted["view"]["currentStep"], 1);
    assert_eq!(acted["receipt"]["revision"], 1);
    let (_, duplicate) = req(&app, "POST", &endpoint, Some(body.clone())).await;
    assert_eq!(duplicate["receipt"]["duplicate"], true);
    assert_eq!(acted["view"], duplicate["view"]);
    let (status,conflict)=req(&app,"POST",&endpoint,Some(json!({"participant":0,"action":{"kind":"wait"},"expectedRevision":0,"idempotencyKey":"one"}))).await;
    assert_eq!(status, StatusCode::CONFLICT, "{conflict}");
    let uri = format!("/api/v4/runs/{id}");
    let (_, before) = req(&app, "GET", &uri, None).await;
    drop(app);
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (status, after) = req(&app, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{after}");
    assert_eq!(before, after);
    let (status, retried) = req(&app, "POST", &endpoint, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{retried}");
    assert_eq!(retried["receipt"]["duplicate"], true);
    assert_eq!(after["view"], retried["view"]);
}

#[tokio::test]
async fn reload_in_another_service_refreshes_cached_scene() {
    let (path, mut story) = fixture();
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let other = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (status, start) = req(
        &app,
        "POST",
        "/api/v4/runs",
        Some(json!({"start":{"kind":"beginning"},"expectedRevision":3,"idempotencyKey":"start"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{start}");
    let uri = format!("/api/v4/runs/{}", start["id"].as_str().unwrap());
    let (status, cached) = req(&app, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{cached}");
    assert_eq!(cached["view"]["scene"]["storylet"]["title"], "Story");
    assert_eq!(cached["contentRevision"], 3);
    assert_eq!(cached["revision"], 0);

    story["title"] = json!("Edited Story");
    let store = storylet_engine_service::store::Store::open(&path).unwrap();
    store
        .save_content("storylets", "story", &story.to_string(), 2, None)
        .unwrap();
    let content_revision = store.get_project_metadata().unwrap().revision;
    drop(store);
    let (status, reloaded) = req(
        &other,
        "POST",
        &format!("{uri}/reload"),
        Some(json!({"expectedRevision":0})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reloaded}");
    assert_eq!(
        reloaded["view"]["scene"]["storylet"]["title"],
        "Edited Story"
    );
    assert_eq!(reloaded["contentRevision"], content_revision);
    assert_eq!(reloaded["revision"], cached["revision"]);

    let (status, current) = req(&app, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{current}");
    assert_eq!(
        current["view"]["scene"]["storylet"]["title"],
        "Edited Story"
    );
    assert_eq!(current["contentRevision"], content_revision);
    assert_eq!(current["revision"], cached["revision"]);
    assert_eq!(current["stale"], false);
}

#[tokio::test]
async fn reload_reports_divergence_after_choice_removed() {
    let (path, mut story) = fixture();
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (_, start) = req(
        &app,
        "POST",
        "/api/v4/runs",
        Some(json!({"start":{"kind":"beginning"},"expectedRevision":3,"idempotencyKey":"start"})),
    )
    .await;
    let id = start["id"].as_str().unwrap().to_string();
    let action = start["view"]["scene"]["choices"][1]["action"].clone();
    let (_, acted) = req(
        &app,
        "POST",
        &format!("/api/v4/runs/{id}/act"),
        Some(json!({"participant":0,"action":action,"expectedRevision":0,"idempotencyKey":"act"})),
    )
    .await;
    assert_eq!(acted["view"]["currentStep"], 1, "{acted}");
    story["graph"]["nodes"][1]["choices"]
        .as_array_mut()
        .unwrap()
        .pop();
    story["graph"]["edges"].as_array_mut().unwrap().pop();
    let store = storylet_engine_service::store::Store::open(&path).unwrap();
    store
        .save_content("storylets", "story", &story.to_string(), 2, None)
        .unwrap();
    drop(store);
    drop(app);
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let uri = format!("/api/v4/runs/{id}");
    let (status, stale) = req(&app, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{stale}");
    assert_eq!(stale["stale"], true);
    assert_eq!(stale["view"], acted["view"]);
    let (status, reload) = req(
        &app,
        "POST",
        &format!("{uri}/reload"),
        Some(json!({"expectedRevision":1})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reload}");
    assert_eq!(reload["divergedAt"], 1);
    assert_eq!(reload["replayed"], 0);
    assert_eq!(reload["stale"], false);
    let (status, current) = req(&app, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{current}");
    let (status, repeated) = req(
        &app,
        "POST",
        &format!("{uri}/reload"),
        Some(json!({"expectedRevision":1})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{repeated}");
    assert_eq!(repeated, current);
    drop(app);
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (status, restarted) = req(&app, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{restarted}");
    assert_eq!(restarted["view"], reload["view"]);
    assert_eq!(restarted["contentRevision"], reload["contentRevision"]);
    let (status, repeated) = req(
        &app,
        "POST",
        &format!("{uri}/reload"),
        Some(json!({"expectedRevision":1})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{repeated}");
    assert_eq!(repeated, restarted);
}

#[tokio::test]
async fn rewound_branch_and_old_keys_survive_restart() {
    let (path, _) = fixture();
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let start_body =
        json!({"start":{"kind":"beginning"},"expectedRevision":3,"idempotencyKey":"s"});
    let (_, start) = req(&app, "POST", "/api/v4/runs", Some(start_body.clone())).await;
    let id = start["id"].as_str().unwrap();
    let body = json!({"participant":0,"action":start["view"]["scene"]["choices"][0]["action"],"expectedRevision":0,"idempotencyKey":"a"});
    let (_, first) = req(
        &app,
        "POST",
        &format!("/api/v4/runs/{id}/act"),
        Some(body.clone()),
    )
    .await;
    assert_eq!(first["view"]["currentStep"], 1);
    let rewind = format!("/api/v4/runs/{id}/rewind");
    let rewind_body = json!({"toStep":0,"expectedRevision":1,"idempotencyKey":"r"});
    let (status, rewound) = req(&app, "POST", &rewind, Some(rewind_body.clone())).await;
    assert_eq!(status, StatusCode::OK, "{rewound}");
    assert_eq!(rewound["view"]["currentStep"], 0, "{rewound}");
    assert_eq!(rewound["revision"], 2);
    assert_eq!(rewound["receipt"]["revision"], 2);
    assert_eq!(rewound["receipt"]["step"], 0);
    assert_eq!(rewound["receipt"]["duplicate"], false);
    assert!(rewound["receipt"]["eventId"].as_u64().is_some());
    let uri = format!("/api/v4/runs/{id}");
    let (status, before_rejections) = req(&app, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{before_rejections}");
    for rejected in [
        json!({"toStep":1,"expectedRevision":1,"idempotencyKey":"r"}),
        json!({"toStep":0,"expectedRevision":1,"idempotencyKey":"stale"}),
    ] {
        let (status, result) = req(&app, "POST", &rewind, Some(rejected)).await;
        assert_eq!(status, StatusCode::CONFLICT, "{result}");
        let (status, after_rejection) = req(&app, "GET", &uri, None).await;
        assert_eq!(status, StatusCode::OK, "{after_rejection}");
        assert_eq!(after_rejection, before_rejections);
    }
    let (_,branched)=req(&app,"POST",&format!("/api/v4/runs/{id}/act"),Some(json!({"participant":0,"action":start["view"]["scene"]["choices"][1]["action"],"expectedRevision":rewound["revision"],"idempotencyKey":"b"}))).await;
    assert_eq!(
        branched["view"]["branches"].as_array().unwrap().len(),
        2,
        "{branched}"
    );
    drop(app);
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (_, replayed) = req(&app, "GET", &format!("/api/v4/runs/{id}"), None).await;
    assert_eq!(replayed["view"], branched["view"]);
    assert_eq!(replayed["revision"], branched["revision"]);
    assert_eq!(replayed["revision"], 3);
    let (status, retry) = req(&app, "POST", &rewind, Some(rewind_body)).await;
    assert_eq!(status, StatusCode::OK, "{retry}");
    assert_eq!(retry["receipt"]["duplicate"], true);
    assert_eq!(retry["receipt"]["eventId"], rewound["receipt"]["eventId"]);
    assert_eq!(retry["receipt"]["revision"], rewound["receipt"]["revision"]);
    assert_eq!(retry["receipt"]["step"], rewound["receipt"]["step"]);
    assert_eq!(retry["view"], replayed["view"]);
    assert_eq!(retry["revision"], replayed["revision"]);
    let (_, current) = req(&app, "GET", &format!("/api/v4/runs/{id}"), None).await;
    assert_eq!(current, replayed);
    let (status, discarded) =
        req(&app, "POST", &format!("/api/v4/runs/{id}/act"), Some(body)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{discarded}");
    assert!(
        discarded["error"]
            .as_str()
            .unwrap()
            .contains("stale revision")
    );
    let mut different_start = start_body.clone();
    different_start["seed"] = json!(88);
    let (status, result) = req(&app, "POST", "/api/v4/runs", Some(different_start)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{result}");
    let (status, after_conflict) = req(&app, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{after_conflict}");
    assert_eq!(after_conflict, replayed);
    let (status, same_start) = req(&app, "POST", "/api/v4/runs", Some(start_body)).await;
    assert_eq!(status, StatusCode::OK, "{same_start}");
    assert_eq!(same_start, replayed);
}

#[tokio::test]
async fn deleting_a_missing_run_repeats_the_original_success() {
    let (path, _) = fixture();
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (_, start) = req(
        &app,
        "POST",
        "/api/v4/runs",
        Some(json!({"start":{"kind":"beginning"},"expectedRevision":3,"idempotencyKey":"s"})),
    )
    .await;
    let uri = format!("/api/v4/runs/{}", start["id"].as_str().unwrap());
    let (status, result) = req(&app, "DELETE", &uri, Some(json!({"expectedRevision":1}))).await;
    assert_eq!(status, StatusCode::CONFLICT, "{result}");
    let (status, unchanged) = req(&app, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{unchanged}");
    assert_eq!(unchanged, start);
    let (status, deleted) = req(&app, "DELETE", &uri, Some(json!({"expectedRevision":0}))).await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    drop(app);
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (status, repeated) = req(&app, "DELETE", &uri, Some(json!({"expectedRevision":1}))).await;
    assert_eq!(status, StatusCode::OK, "{repeated}");
    assert_eq!(repeated, deleted);
    assert_eq!(req(&app, "GET", &uri, None).await.0, StatusCode::NOT_FOUND);
}
#[tokio::test]
async fn independent_service_instances_detect_stale_revisions() {
    let (path, _) = fixture();
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let other = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (_, start) = req(
        &app,
        "POST",
        "/api/v4/runs",
        Some(json!({"start":{"kind":"beginning"},"expectedRevision":3,"idempotencyKey":"s"})),
    )
    .await;
    let id = start["id"].as_str().unwrap();
    let uri = format!("/api/v4/runs/{id}");
    let _ = req(&other, "GET", &uri, None).await;
    let body = json!({"participant":0,"action":start["view"]["scene"]["choices"][0]["action"],"expectedRevision":0,"idempotencyKey":"a"});
    let (status, acted) = req(&app, "POST", &format!("{uri}/act"), Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{acted}");
    let (status,conflict)=req(&other,"POST",&format!("{uri}/act"),Some(json!({"participant":0,"action":{"kind":"wait"},"expectedRevision":0,"idempotencyKey":"b"}))).await;
    assert_eq!(status, StatusCode::CONFLICT, "{conflict}");
    let (_, view) = req(&other, "GET", &uri, None).await;
    assert_eq!(view["view"], acted["view"]);
    assert_eq!(view["revision"], acted["revision"]);
}
#[tokio::test]
async fn stalled_start_returns_view_and_survives_restart() {
    let (path, mut story) = fixture();
    story["graph"]["nodes"][1] = json!({"id":"choice","title":"Wait","type":"waiter","wait_event":"event.never","x":100,"y":0,"width":100,"height":80});
    story["graph"]["edges"].as_array_mut().unwrap().pop();
    story["graph"]["edges"][1]["from_port"] = json!("output");
    let store = storylet_engine_service::store::Store::open(&path).unwrap();
    store
        .save_content("storylets", "story", &story.to_string(), 2, None)
        .unwrap();
    drop(store);
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (status, start) = req(
        &app,
        "POST",
        "/api/v4/runs",
        Some(json!({"start":{"kind":"beginning"},"expectedRevision":4,"idempotencyKey":"s"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{start}");
    assert!(start["view"].is_object());
    assert!(start["stalled"]["nodeGuid"].as_u64().is_some(), "{start}");
    let id = start["id"].as_str().unwrap().to_owned();
    drop(app);
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (_, after) = req(&app, "GET", &format!("/api/v4/runs/{id}"), None).await;
    assert_eq!(after, start);
    let (status, rewound) = req(
        &app,
        "POST",
        &format!("/api/v4/runs/{id}/rewind"),
        Some(json!({"toStep":0,"expectedRevision":0,"idempotencyKey":"r"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rewound}");
    assert_eq!(rewound["revision"], 1);
    assert_eq!(rewound["stalled"], start["stalled"]);
    drop(app);
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (_, after) = req(&app, "GET", &format!("/api/v4/runs/{id}"), None).await;
    assert_eq!(after["view"], rewound["view"]);
    assert_eq!(after["revision"], rewound["revision"]);
    assert_eq!(after["stalled"], rewound["stalled"]);
}
#[tokio::test]
async fn mcp_operations_share_http_state_and_idempotency() {
    let (path, _) = fixture();
    let service = StudioService::open(&path, ".").unwrap();
    let app = build_router(service.clone(), None);
    let call = |id, arguments| json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":"narrative_platform","arguments":arguments}});
    let msg = call(
        1,
        json!({"operation":"run.start","start":{"kind":"beginning"},"expectedRevision":3,"idempotencyKey":"s"}),
    );
    let result = storylet_engine_service::mcp::handle_mcp_message(&service, &msg)
        .await
        .unwrap();
    assert!(result["result"]["isError"].is_null(), "{result}");
    let started: Value =
        serde_json::from_str(result["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let id = started["id"].as_str().unwrap();
    let (_, http) = req(&app, "GET", &format!("/api/v4/runs/{id}"), None).await;
    assert_eq!(started, http);
    let action = started["view"]["scene"]["choices"][0]["action"].clone();
    let msg = call(
        2,
        json!({"operation":"run.act","id":id,"participant":0,"action":action,"expectedRevision":0,"idempotencyKey":"a"}),
    );
    let result = storylet_engine_service::mcp::handle_mcp_message(&service, &msg)
        .await
        .unwrap();
    assert!(result["result"]["isError"].is_null(), "{result}");
    let acted: Value =
        serde_json::from_str(result["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(acted["view"]["currentStep"], 1);
}
#[tokio::test]
async fn inspect_reports_actual_knowledge_and_advanced_context() {
    let (path, mut story) = fixture();
    story["graph"]["nodes"].as_array_mut().unwrap().push(json!({"id":"learn","title":"Learn","type":"learn","fact_tag":"fact.secret","kind":"rumor","visibility":"private","x":50,"y":50,"width":100,"height":80}));
    story["graph"]["edges"][0]["to_node"] = json!("learn");
    story["graph"]["edges"].as_array_mut().unwrap().push(json!({"id":"learn-choice","from_node":"learn","from_port":"output","to_node":"choice","to_port":"input"}));
    let store = storylet_engine_service::store::Store::open(&path).unwrap();
    store
        .save_content("storylets", "story", &story.to_string(), 2, None)
        .unwrap();
    drop(store);
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (status,start)=req(&app,"POST","/api/v4/runs",Some(json!({"start":{"kind":"beginning"},"seed":17,"expectedRevision":4,"idempotencyKey":"s"}))).await;
    assert_eq!(status, StatusCode::OK, "{start}");
    let id = start["id"].as_str().unwrap();
    let (status, inspect) = req(
        &app,
        "GET",
        &format!("/api/v4/runs/{id}/inspect?participant=0"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{inspect}");
    assert_eq!(inspect["knows"][0]["fact"], "fact.secret");
    assert_eq!(inspect["knows"][0]["confirmed"], false);
    assert_eq!(inspect["advanced"]["runSeed"], 17);
    assert_eq!(inspect["advanced"]["contentRevision"], 4);
}

#[tokio::test]
async fn rule_participant_cannot_be_controlled_by_http_caller() {
    let (path, _) = fixture();
    let store = storylet_engine_service::store::Store::open(&path).unwrap();
    for (id, seat) in [("mara", 0), ("teodor", 1)] {
        let value = json!({"id":id,"name":id,"traits":[{"id":"character","template_id":"system.character","values":{}},{"template_id":"system.participant","values":{"controller":"human","seat":seat,"start_location":"harbor"}},{"template_id":"system.character_settings","values":{"home_location":"harbor","current_location":"harbor"}}]});
        store
            .save_content("entities", id, &value.to_string(), 1, None)
            .unwrap();
    }
    let revision = store.get_project_metadata().unwrap().revision;
    drop(store);
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (status, start) = req(&app, "POST", "/api/v4/runs", Some(json!({"start":{"kind":"beginning"},"participantConfig":"solo","expectedRevision":revision,"idempotencyKey":"solo"}))).await;
    assert_eq!(status, StatusCode::OK, "{start}");
    let id = start["id"].as_str().unwrap();
    let (status, result) = req(&app, "POST", &format!("/api/v4/runs/{id}/act"), Some(json!({"participant":1,"action":{"kind":"wait"},"expectedRevision":0,"idempotencyKey":"rule"}))).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{result}");
    assert!(
        result["error"]
            .as_str()
            .unwrap()
            .contains("rule participants")
    );
}

#[tokio::test]
async fn observe_and_explain_endpoints_return_kernel_evidence() {
    let (path, _) = fixture();
    let store = storylet_engine_service::store::Store::open(&path).unwrap();
    for (id, seat) in [("mara", 0), ("teodor", 1)] {
        let value = json!({"id":id,"name":id,"traits":[{"id":"character","template_id":"system.character","values":{}},{"template_id":"system.participant","values":{"controller":"human","seat":seat,"start_location":"harbor"}},{"template_id":"system.character_settings","values":{"home_location":"harbor","current_location":"harbor"}}]});
        store
            .save_content("entities", id, &value.to_string(), 1, None)
            .unwrap();
    }
    let revision = store.get_project_metadata().unwrap().revision;
    drop(store);
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (_, start) = req(
        &app,
        "POST",
        "/api/v4/runs",
        Some(
            json!({"start":{"kind":"beginning"},"expectedRevision":revision,"idempotencyKey":"s"}),
        ),
    )
    .await;
    assert_eq!(
        start["view"]["participants"].as_array().unwrap().len(),
        2,
        "{start}"
    );
    let id = start["id"].as_str().unwrap();
    let (_, first) = req(
        &app,
        "GET",
        &format!("/api/v4/runs/{id}/observe?participant=0"),
        None,
    )
    .await;
    let (_, second) = req(
        &app,
        "GET",
        &format!("/api/v4/runs/{id}/observe?participant=1"),
        None,
    )
    .await;
    assert_eq!(first["actor"], 0);
    assert_eq!(second["actor"], 1);
    assert_ne!(first, second);
    let (_, acted) = req(&app, "POST", &format!("/api/v4/runs/{id}/act"), Some(json!({"participant":0,"action":start["view"]["scene"]["choices"][0]["action"],"expectedRevision":0,"idempotencyKey":"a"}))).await;
    let (_, chain) = req(
        &app,
        "GET",
        &format!("/api/v4/runs/{id}/explain?event=1"),
        None,
    )
    .await;
    assert_eq!(chain[0]["id"], 1);
    assert_eq!(chain[0]["step"], acted["view"]["currentStep"]);
}

#[tokio::test]
async fn supplied_provenance_is_preserved_without_fabricated_human_metadata() {
    let (path, _) = fixture();
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (_, start) = req(
        &app,
        "POST",
        "/api/v4/runs",
        Some(json!({"start":{"kind":"beginning"},"expectedRevision":3,"idempotencyKey":"s"})),
    )
    .await;
    let id = start["id"].as_str().unwrap();
    let provenance = json!({"policyId":"policy.alpha","policyVersion":"3","modelId":"local-model","contextHash":"abc123","decisionSeq":9});
    let (_, acted) = req(&app, "POST", &format!("/api/v4/runs/{id}/act"), Some(json!({"participant":0,"action":start["view"]["scene"]["choices"][0]["action"],"expectedRevision":0,"idempotencyKey":"p","provenance":provenance}))).await;
    assert_eq!(acted["receipt"]["duplicate"], false);
    let conn = rusqlite::Connection::open(&path).unwrap();
    let actions_json: String = conn
        .query_row("SELECT actions_json FROM runs WHERE id=?1", [id], |row| {
            row.get(0)
        })
        .unwrap();
    let actions: Value = serde_json::from_str(&actions_json).unwrap();
    assert_eq!(actions[0]["proposal"]["provenance"], provenance);
}

#[tokio::test]
async fn explain_rule_play_parents_over_http_and_mcp() {
    let (path, story) = fixture();
    let store = storylet_engine_service::store::Store::open(&path).unwrap();
    for (id, controller, seat) in [("mara", "human", 0), ("rosa", "rule", 0)] {
        let value = json!({"id":id,"name":id,"traits":[{"id":"character","template_id":"system.character","values":{}},{"template_id":"system.participant","values":{"controller":controller,"seat":seat,"start_location":"harbor"}},{"template_id":"system.character_settings","values":{"home_location":"harbor","current_location":"harbor"}}]});
        store
            .save_content("entities", id, &value.to_string(), 1, None)
            .unwrap();
    }
    let mut gossip = story.clone();
    gossip["id"] = json!("gossip");
    gossip["title"] = json!("Gossip");
    gossip["played_by"] = json!(["rosa"]);
    gossip["graph"]["nodes"] = json!([
        {"id":"start","title":"Start","type":"start","text":"Start","x":0,"y":0,"width":100,"height":80},
        {"id":"end","title":"End","type":"end","is_terminal":true,"x":100,"y":0,"width":100,"height":80}
    ]);
    gossip["graph"]["edges"] = json!([
        {"id":"finish","from_node":"start","from_port":"output","to_node":"end","to_port":"input"}
    ]);
    store
        .save_content("storylets", "gossip", &gossip.to_string(), 1, None)
        .unwrap();
    let revision = store.get_project_metadata().unwrap().revision;
    drop(store);
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (_, start) = req(&app, "POST", "/api/v4/runs", Some(json!({"start":{"kind":"beginning"},"storyletId":"story","expectedRevision":revision,"idempotencyKey":"s"}))).await;
    let id = start["id"].as_str().unwrap();
    let (_, acted) = req(&app, "POST", &format!("/api/v4/runs/{id}/act"), Some(json!({"participant":0,"action":start["view"]["scene"]["choices"][0]["action"],"expectedRevision":0,"idempotencyKey":"a"}))).await;
    assert_eq!(acted["view"]["currentStep"], 1, "{acted}");
    assert_eq!(
        acted["view"]["steps"][0]["rulePlays"]
            .as_array()
            .map(Vec::len),
        Some(1),
        "{acted}"
    );
    let rule_event = acted["receipt"]["eventId"].as_u64().unwrap() as u32 + 1;
    let (_, http_chain) = req(
        &app,
        "GET",
        &format!("/api/v4/runs/{id}/explain?event={rule_event}"),
        None,
    )
    .await;
    let http_rule = http_chain
        .as_array()
        .unwrap()
        .iter()
        .find(|event| event["id"] == rule_event)
        .unwrap();
    assert_eq!(http_rule["parents"], json!([acted["receipt"]["eventId"]]));
    let service = StudioService::open(&path, ".").unwrap();
    let response = storylet_engine_service::mcp::handle_mcp_message(&service, &json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"narrative_platform","arguments":{"operation":"run.explain","id":id,"event":rule_event}}})).await.unwrap();
    let mcp_chain: Value =
        serde_json::from_str(response["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let mcp_rule = mcp_chain
        .as_array()
        .unwrap()
        .iter()
        .find(|event| event["id"] == rule_event)
        .unwrap();
    assert_eq!(mcp_rule["parents"], json!([acted["receipt"]["eventId"]]));
}
#[tokio::test]
async fn action_that_stalls_is_recorded_and_replayed() {
    let (path, mut story) = fixture();
    story["graph"]["nodes"].as_array_mut().unwrap().push(json!({"id":"wait","title":"Wait","type":"waiter","wait_event":"event.never","x":100,"y":100,"width":100,"height":80}));
    story["graph"]["edges"][1]["to_node"] = json!("wait");
    story["graph"]["edges"].as_array_mut().unwrap().push(json!({"id":"wait-end","from_node":"wait","from_port":"output","to_node":"end","to_port":"input"}));
    let store = storylet_engine_service::store::Store::open(&path).unwrap();
    store
        .save_content("storylets", "story", &story.to_string(), 2, None)
        .unwrap();
    drop(store);
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (_, start) = req(
        &app,
        "POST",
        "/api/v4/runs",
        Some(json!({"start":{"kind":"beginning"},"expectedRevision":4,"idempotencyKey":"s"})),
    )
    .await;
    let id = start["id"].as_str().unwrap();
    let (status,acted)=req(&app,"POST",&format!("/api/v4/runs/{id}/act"),Some(json!({"participant":0,"action":start["view"]["scene"]["choices"][0]["action"],"expectedRevision":0,"idempotencyKey":"a"}))).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{acted}");
    drop(app);
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (_, replayed) = req(&app, "GET", &format!("/api/v4/runs/{id}"), None).await;
    assert_eq!(replayed["view"]["currentStep"], 0);
}
#[tokio::test]
async fn beginning_prefers_eligible_storylet_at_tagged_start_location() {
    let (path, mut story) = fixture();
    story["location_tags"] = json!(["location.harbor"]);
    let mut other = story.clone();
    other["id"] = json!("a_other");
    other["title"] = json!("Elsewhere");
    other["location_tags"] = json!(["location.elsewhere"]);
    let store = storylet_engine_service::store::Store::open(&path).unwrap();
    store
        .save_content("storylets", "story", &story.to_string(), 2, None)
        .unwrap();
    store
        .save_content("storylets", "a_other", &other.to_string(), 1, None)
        .unwrap();
    drop(store);
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (status, result) = req(
        &app,
        "POST",
        "/api/v4/runs",
        Some(json!({"start":{"kind":"beginning"},"expectedRevision":5,"idempotencyKey":"s"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["view"]["scene"]["storylet"]["title"], "Story");
}
#[test]
fn concurrent_identical_start_and_act_return_identical_results() {
    use std::sync::{Arc, Barrier};
    let (path, _) = fixture();
    let app1 = build_router(StudioService::open(&path, ".").unwrap(), None);
    let app2 = build_router(StudioService::open(&path, ".").unwrap(), None);
    fn race(
        a: axum::Router,
        b: axum::Router,
        uri: String,
        body: Value,
    ) -> [(StatusCode, Value); 2] {
        let gate = Arc::new(Barrier::new(3));
        let mut handles = Vec::new();
        for app in [a, b] {
            let gate = gate.clone();
            let uri = uri.clone();
            let body = body.clone();
            handles.push(std::thread::spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap();
                gate.wait();
                runtime.block_on(req(&app, "POST", &uri, Some(body)))
            }));
        }
        gate.wait();
        let mut h = handles.into_iter();
        [
            h.next().unwrap().join().unwrap(),
            h.next().unwrap().join().unwrap(),
        ]
    }
    let body =
        json!({"start":{"kind":"beginning"},"expectedRevision":3,"idempotencyKey":"same-start"});
    let [one, two] = race(app1.clone(), app2.clone(), "/api/v4/runs".into(), body);
    assert_eq!(one.0, StatusCode::OK, "{:?}", one.1);
    assert_eq!(two.0, StatusCode::OK, "{:?}", two.1);
    assert_eq!(one.1, two.1);
    let id = one.1["id"].as_str().unwrap();
    let body = json!({"participant":0,"action":one.1["view"]["scene"]["choices"][0]["action"],"expectedRevision":0,"idempotencyKey":"same-act"});
    let [one, two] = race(app1, app2, format!("/api/v4/runs/{id}/act"), body);
    assert_eq!(one.0, StatusCode::OK, "{:?}", one.1);
    assert_eq!(two.0, StatusCode::OK, "{:?}", two.1);
    assert_eq!(one.1["view"], two.1["view"]);
    assert_ne!(one.1["receipt"]["duplicate"], two.1["receipt"]["duplicate"]);
}
#[test]
fn concurrent_content_edit_never_mislabels_compiled_revision() {
    use std::sync::{Arc, Barrier};
    for _ in 0..8 {
        let (path, mut story) = fixture();
        let app = build_router(StudioService::open(&path, ".").unwrap(), None);
        let gate = Arc::new(Barrier::new(3));
        let wg = gate.clone();
        let wp = path.clone();
        let writer = std::thread::spawn(move || {
            let store = storylet_engine_service::store::Store::open(&wp).unwrap();
            story["title"] = json!("Edited");
            wg.wait();
            store
                .save_content("storylets", "story", &story.to_string(), 2, None)
                .unwrap();
        });
        let rg = gate.clone();
        let reader = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rg.wait();
            runtime.block_on(req(
                &app,
                "POST",
                "/api/v4/runs",
                Some(
                    json!({"start":{"kind":"beginning"},"expectedRevision":3,"idempotencyKey":"s"}),
                ),
            ))
        });
        gate.wait();
        writer.join().unwrap();
        let (status, body) = reader.join().unwrap();
        if status == StatusCode::OK {
            assert_eq!(body["contentRevision"], 3, "{body}");
            assert_eq!(
                body["view"]["scene"]["storylet"]["title"], "Story",
                "{body}"
            );
        } else {
            assert_eq!(status, StatusCode::CONFLICT, "{body}");
        }
    }
}
#[test]
fn failed_revision_update_rolls_back_content_save() {
    let store = storylet_engine_service::store::Store::open_in_memory().unwrap();
    let before = store.get_project_metadata().unwrap().revision;
    store.conn.execute_batch("CREATE TRIGGER reject_revision BEFORE UPDATE OF revision ON project_metadata BEGIN SELECT RAISE(ABORT, 'reject'); END;").unwrap();
    assert!(
        store
            .save_content("storylets", "partial", "{}", 1, None)
            .is_err()
    );
    assert!(
        store
            .get_content_json("storylets", "partial")
            .unwrap()
            .is_none()
    );
    assert_eq!(store.get_project_metadata().unwrap().revision, before);
}

#[tokio::test]
async fn start_from_storylet_id_resolves_the_index() {
    let (path, _) = fixture();
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (status, started) = req(
        &app,
        "POST",
        "/api/v4/runs",
        Some(json!({"start":{"kind":"beginning"},"storyletId":"story","expectedRevision":3,"idempotencyKey":"by-id"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{started}");
    assert_eq!(started["view"]["scene"]["storylet"]["title"], "Story");
    assert_eq!(started["view"]["scene"]["storylet"]["key"], "story");
    assert_eq!(started["view"]["place"]["name"], "Harbor");
    let (status, error) = req(
        &app,
        "POST",
        "/api/v4/runs",
        Some(json!({"start":{"kind":"beginning"},"storyletId":"nope","expectedRevision":3,"idempotencyKey":"bad-id"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
}

#[test]
fn coverage_system_traits_are_available_to_old_and_new_projects() {
    use storylet_engine_service::contracts::{PropertyType, TraitTemplateRecord};
    let store = storylet_engine_service::store::Store::open_in_memory().unwrap();
    for (id, expected) in [
        (
            "system.milestone",
            vec![
                ("routes", PropertyType::Storylet, true),
                ("deadline_slot", PropertyType::Int, false),
            ],
        ),
        (
            "system.intent_probe",
            vec![
                ("holder_knows", PropertyType::String, true),
                ("expected_routes", PropertyType::Storylet, true),
            ],
        ),
    ] {
        let raw = store
            .get_content_json("trait_templates", id)
            .unwrap()
            .expect("missing system trait");
        let record: TraitTemplateRecord = serde_json::from_str(&raw).unwrap();
        assert!(record.allow_multiple);
        for (key, kind, array) in expected {
            let property = record
                .properties
                .iter()
                .find(|p| p.property.key == key)
                .unwrap();
            assert_eq!(property.property.property_type, kind);
            assert_eq!(property.property.is_array, array);
        }
    }
}

#[tokio::test]
async fn coverage_rejects_runs_over_50000() {
    let app = build_router(StudioService::open_in_memory(".").unwrap(), None);
    let (status, _) = req(
        &app,
        "POST",
        "/api/v4/coverage",
        Some(json!({"runs":50001})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn coverage_runs_compiled_project() {
    let (path, _) = fixture();
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (status, report) = req(
        &app,
        "POST",
        "/api/v4/coverage",
        Some(json!({"runs":1,"seed":7})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(report["cells"].as_array().unwrap().len(), 4);
    assert_eq!(report["error_count"], 0);
    assert_eq!(report["content_revision"], 3);
    assert_eq!(report["storylets"]["0"]["key"], "story");
}

#[tokio::test]
async fn coverage_reports_milestones_from_world_traits() {
    let (path, _) = fixture();
    let store = storylet_engine_service::store::Store::open(&path).unwrap();
    let mut world = store
        .list_entities()
        .unwrap()
        .into_iter()
        .find(|entity| entity.id == "world")
        .unwrap();
    world.traits.push(serde_json::from_value(json!({"template_id":"system.milestone","values":{"key":"rescue","name":"Rescue","routes":["story"],"reachable_for":["solo","coop"],"deadline_slot":-1}})).unwrap());
    store
        .save_content(
            "entities",
            "world",
            &serde_json::to_string(&world).unwrap(),
            2,
            None,
        )
        .unwrap();
    drop(store);
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (status, report) = req(
        &app,
        "POST",
        "/api/v4/coverage",
        Some(json!({"runs":1,"seed":7})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(report["cells"][0]["milestone_reached"][0][0], "rescue");
}

#[tokio::test]
async fn mcp_workspace_coverage_listed() {
    let service = StudioService::open_in_memory(".").unwrap();
    let response = storylet_engine_service::mcp::handle_mcp_message(
        &service,
        &json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}),
    )
    .await
    .unwrap();
    let operations =
        response["result"]["tools"][0]["inputSchema"]["properties"]["operation"]["enum"]
            .as_array()
            .unwrap();
    assert!(operations.contains(&json!("workspace.coverage")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_coverage_requests_do_not_overlap() {
    let (path, _) = fixture();
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (first, second) = tokio::join!(
        req(&app, "POST", "/api/v4/coverage", Some(json!({"runs":5000}))),
        req(&app, "POST", "/api/v4/coverage", Some(json!({"runs":5000})))
    );
    let statuses = [first.0, second.0];
    assert!(statuses.contains(&StatusCode::OK), "{first:?} {second:?}");
    assert!(
        statuses.contains(&StatusCode::CONFLICT),
        "{first:?} {second:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn coverage_is_exclusive_across_services_for_the_same_project() {
    let (path, _) = fixture();
    let a = build_router(StudioService::open(&path, ".").unwrap(), None);
    let b = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (first, second) = tokio::join!(
        req(&a, "POST", "/api/v4/coverage", Some(json!({"runs":5000}))),
        req(&b, "POST", "/api/v4/coverage", Some(json!({"runs":5000})))
    );
    let statuses = [first.0, second.0];
    assert!(statuses.contains(&StatusCode::OK));
    assert!(
        statuses.contains(&StatusCode::CONFLICT),
        "{first:?} {second:?}"
    );
}

#[tokio::test]
async fn mcp_and_http_coverage_return_the_same_report() {
    let (path, _) = fixture();
    let service = StudioService::open(&path, ".").unwrap();
    let app = build_router(service.clone(), None);
    let (_, http) = req(
        &app,
        "POST",
        "/api/v4/coverage",
        Some(json!({"runs":2,"seed":7})),
    )
    .await;
    let message = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"narrative_platform","arguments":{"operation":"workspace.coverage","runs":2,"seed":7}}});
    let result = storylet_engine_service::mcp::handle_mcp_message(&service, &message)
        .await
        .unwrap();
    assert!(result["result"]["isError"].is_null(), "{result}");
    let mcp: Value =
        serde_json::from_str(result["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(mcp, http);
}

#[tokio::test]
async fn start_with_recorded_actions_opens_at_last_step_and_survives_restart() {
    let (path, _) = fixture();
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (_, original) = req(
        &app,
        "POST",
        "/api/v4/runs",
        Some(
            json!({"start":{"kind":"beginning"},"expectedRevision":3,"idempotencyKey":"original"}),
        ),
    )
    .await;
    let action = original["view"]["scene"]["choices"][0]["action"].clone();
    let (status, replay) = req(&app, "POST", "/api/v4/runs", Some(json!({"start":{"kind":"beginning"},"seed":7,"actions":[[0,action]],"expectedRevision":3,"idempotencyKey":"replay"}))).await;
    assert_eq!(status, StatusCode::OK, "{replay}");
    assert_eq!(replay["view"]["currentStep"], 1);
    let id = replay["id"].as_str().unwrap().to_owned();
    drop(app);
    let restarted = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (status, restored) = req(&restarted, "GET", &format!("/api/v4/runs/{id}"), None).await;
    assert_eq!(status, StatusCode::OK, "{restored}");
    assert_eq!(restored["view"]["currentStep"], 1);
}

#[tokio::test]
async fn replay_participant_configuration_survives_reload() {
    let (path, _) = fixture();
    let store = storylet_engine_service::store::Store::open(&path).unwrap();
    for (id, seat) in [("mara", 0), ("teodor", 1)] {
        let value = json!({"id":id,"name":id,"traits":[{"id":"character","template_id":"system.character","values":{}},{"template_id":"system.participant","values":{"controller":"human","seat":seat,"start_location":"harbor"}},{"template_id":"system.character_settings","values":{"home_location":"harbor","current_location":"harbor"}}]});
        store
            .save_content("entities", id, &value.to_string(), 1, None)
            .unwrap();
    }
    let revision = store.get_project_metadata().unwrap().revision;
    drop(store);
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (status, start) = req(&app, "POST", "/api/v4/runs", Some(json!({"start":{"kind":"beginning"},"participantConfig":"solo","expectedRevision":revision,"idempotencyKey":"solo"}))).await;
    assert_eq!(status, StatusCode::OK, "{start}");
    assert_eq!(start["view"]["participants"][1]["human"], false);
    let id = start["id"].as_str().unwrap();
    let (status, reloaded) = req(
        &app,
        "POST",
        &format!("/api/v4/runs/{id}/reload"),
        Some(json!({"expectedRevision":0})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reloaded}");
    assert_eq!(reloaded["view"]["participants"][1]["human"], false);
}

#[test]
fn fallback_storylet_metadata_reaches_the_explorer_dispatcher() {
    let story: storylet_engine_service::contracts::StoryletRecord = serde_json::from_value(json!({"id":"filler","title":"Filler","content":{"text_template":"Wait"},"created_at":1,"is_fallback":true})).unwrap();
    let content =
        storylet_engine_service::chrono_adapter::compile_chrono_dispatch(&[story], &[], &[])
            .unwrap();
    assert!(content.dispatcher.storylet(0).unwrap().is_fallback);
}

#[tokio::test]
async fn coverage_and_replay_preserve_large_seeds_exactly() {
    let (path, _) = fixture();
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let seed = "18446744073709551615";
    let (status, report) = req(
        &app,
        "POST",
        "/api/v4/coverage",
        Some(json!({"runs":1,"seed":seed})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(report["seed"], seed);
    let (status, replay) = req(&app, "POST", "/api/v4/runs", Some(json!({"start":{"kind":"beginning"},"seed":seed,"expectedRevision":3,"idempotencyKey":"wide-seed"}))).await;
    assert_eq!(status, StatusCode::OK, "{replay}");
}

#[tokio::test]
async fn mcp_created_storylet_has_agent_origin() {
    let service = StudioService::open_in_memory(".").unwrap();
    let message = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"narrative_platform","arguments":{"operation":"content.save","entity":"storylets","payload":{"id":"agent-story","title":"Agent story","content":{"text_template":"Hello"},"created_at":1}}}});
    let result = storylet_engine_service::mcp::handle_mcp_message(&service, &message)
        .await
        .unwrap();
    assert!(result["result"]["isError"].is_null(), "{result}");
    let story = service
        .get_content_item("storylets", "agent-story")
        .await
        .unwrap();
    assert_eq!(story["origin"], "agent");
    assert!(story["approved_revision"].is_null());
    let library = service.query_library(&Default::default()).await.unwrap();
    assert_eq!(
        library
            .items
            .iter()
            .find(|item| item.id == "agent-story")
            .unwrap()
            .origin,
        "agent"
    );
    let mut edited = story.clone();
    edited["origin"] = json!("human");
    let saved = service
        .save_content_item("storylets", &edited)
        .await
        .unwrap();
    assert_eq!(saved["origin"], "agent");
    let revision = saved["revision"].as_u64().unwrap();
    let approved = service
        .approve_storylet("agent-story", revision)
        .await
        .unwrap();
    assert_eq!(approved.origin, "agent");
    assert_eq!(approved.approved_revision, Some(revision));
}

#[tokio::test]
async fn http_created_storylet_has_human_origin() {
    let app = build_router(StudioService::open_in_memory(".").unwrap(), None);
    let (status, story) = req(&app, "POST", "/api/v3/content/storylets", Some(json!({"id":"human-story","title":"Human story","content":{"text_template":"Hello"},"created_at":1}))).await;
    assert_eq!(status, StatusCode::CREATED, "{story}");
    assert_eq!(story["origin"], "human");
}

#[tokio::test]
async fn storylet_window_is_compiled_and_used_at_start() {
    let (path, mut story) = fixture();
    let store = storylet_engine_service::store::Store::open(&path).unwrap();
    let mut world = store
        .list_entities()
        .unwrap()
        .into_iter()
        .find(|entity| entity.id == "world")
        .unwrap();
    world.traits.push(serde_json::from_value(json!({"template_id":"system.clock","values":{"slot_labels":["Dawn","Dusk"],"actions_per_slot":2}})).unwrap());
    store
        .save_content(
            "entities",
            "world",
            &serde_json::to_string(&world).unwrap(),
            2,
            None,
        )
        .unwrap();
    story["window"] = json!([0]);
    store
        .save_content("storylets", "story", &story.to_string(), 2, None)
        .unwrap();
    let revision = store.get_project_metadata().unwrap().revision;
    drop(store);
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (status, result) = req(&app, "POST", "/api/v4/runs", Some(json!({"start":{"kind":"beginning"},"expectedRevision":revision,"idempotencyKey":"window-start"}))).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["view"]["place"]["clockLabel"], "Dawn");
    let store = storylet_engine_service::store::Store::open(&path).unwrap();
    story["window"] = json!([1]);
    store
        .save_content("storylets", "story", &story.to_string(), 3, None)
        .unwrap();
    let next_revision = store.get_project_metadata().unwrap().revision;
    drop(store);
    let (status, result) = req(&app, "POST", "/api/v4/runs", Some(json!({"start":{"kind":"beginning"},"expectedRevision":next_revision,"idempotencyKey":"closed-window"}))).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{result}");
    let (status, library) = req(&app, "GET", "/api/v3/library?q=Story", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(library["items"][0]["window"], json!([1]));
}

#[tokio::test]
async fn invalid_default_learn_visibility_is_rejected() {
    let app = build_router(StudioService::open_in_memory(".").unwrap(), None);
    let (status, _) = req(&app, "POST", "/api/v3/content/storylets", Some(json!({"id":"bad-visibility","title":"Bad","content":{"text_template":"x"},"created_at":1,"default_learn_visibility":"everyone"}))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn invalid_replay_does_not_create_a_partial_run() {
    let (path, _) = fixture();
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let body = json!({"start":{"kind":"beginning"},"actions":[[0,{"kind":"choose","nodeGuid":999999,"outputPin":0}]],"expectedRevision":3,"idempotencyKey":"bad-replay"});
    let (status, _) = req(&app, "POST", "/api/v4/runs", Some(body)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (_, runs) = req(&app, "GET", "/api/v4/runs", None).await;
    assert!(runs.as_array().unwrap().is_empty());
}

#[tokio::test]
async fn compiled_run_content_is_served_for_native_hosts() {
    let (path, _) = fixture();
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (status, content) = req(&app, "GET", "/api/v4/run-content", None).await;
    assert_eq!(status, StatusCode::OK, "{content}");
    assert_eq!(content["contentRevision"], 3);
    assert!(!content["rootAsset"]["nodes"].as_array().unwrap().is_empty());
}

async fn started(app: &axum::Router, path: &std::path::Path) -> (String, Value) {
    let store = storylet_engine_service::store::Store::open(path).unwrap();
    let revision = store.get_project_metadata().unwrap().revision;
    drop(store);
    let (status, start) = req(
        app,
        "POST",
        "/api/v4/runs",
        Some(json!({"start":{"kind":"beginning"},"storyletId":"story","expectedRevision":revision,"idempotencyKey":"start"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{start}");
    (start["id"].as_str().unwrap().to_string(), start)
}

fn touch_project(path: &std::path::Path) {
    let store = storylet_engine_service::store::Store::open(path).unwrap();
    let place = json!({"id":"dock","name":"Dock","tags":["location.dock"],"traits":[{"id":"location","template_id":"system.location","values":{}}]});
    store
        .save_content("entities", "dock", &place.to_string(), 1, None)
        .unwrap();
}

#[tokio::test]
async fn rejected_requests_keep_the_cached_run() {
    let (path, _) = fixture();
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (id, start) = started(&app, &path).await;
    let act = format!("/api/v4/runs/{id}/act");
    let rewind = format!("/api/v4/runs/{id}/rewind");
    let view_uri = format!("/api/v4/runs/{id}");
    let choice = start["view"]["scene"]["choices"][0]["action"].clone();
    let (status, acted) = req(
        &app,
        "POST",
        &act,
        Some(json!({"participant":0,"action":choice,"expectedRevision":0,"idempotencyKey":"a"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{acted}");
    let poison_stored_content = || {
        let connection = rusqlite::Connection::open(&path).unwrap();
        let start: String = connection
            .query_row("SELECT start_json FROM runs WHERE id=?1", [&id], |r| {
                r.get(0)
            })
            .unwrap();
        let mut start: Value = serde_json::from_str(&start).unwrap();
        start["content"]["rootAsset"]["nodes"] = json!([]);
        connection
            .execute(
                "UPDATE runs SET start_json=?1 WHERE id=?2",
                rusqlite::params![start.to_string(), id],
            )
            .unwrap();
    };
    poison_stored_content();
    for (uri, body, expected) in [
        (
            &act,
            json!({"participant":0,"action":choice,"expectedRevision":0,"idempotencyKey":"b"}),
            StatusCode::CONFLICT,
        ),
        (
            &act,
            json!({"participant":0,"action":{"kind":"choose","nodeGuid":999_999,"outputPin":0},"expectedRevision":1,"idempotencyKey":"c"}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            &act,
            json!({"participant":0,"action":{"kind":"wait"},"expectedRevision":1,"idempotencyKey":"a"}),
            StatusCode::CONFLICT,
        ),
        (
            &rewind,
            json!({"toStep":0,"expectedRevision":0,"idempotencyKey":"r"}),
            StatusCode::CONFLICT,
        ),
        (
            &rewind,
            json!({"toStep":9,"expectedRevision":1,"idempotencyKey":"r"}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
    ] {
        let (status, result) = req(&app, "POST", uri, Some(body)).await;
        assert_eq!(status, expected, "{result}");
        let (status, view) = req(&app, "GET", &view_uri, None).await;
        assert_eq!(status, StatusCode::OK, "{view}");
        assert_eq!(view["revision"], 1, "{view}");
    }
    let (status, rewound) = req(
        &app,
        "POST",
        &rewind,
        Some(json!({"toStep":0,"expectedRevision":1,"idempotencyKey":"r"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rewound}");
    poison_stored_content();
    touch_project(&path);
    let (status, stale) = req(
        &app,
        "POST",
        &act,
        Some(json!({"participant":0,"action":choice,"expectedRevision":2,"idempotencyKey":"d"})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{stale}");
    let (status, view) = req(&app, "GET", &view_uri, None).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["stale"], true);
    assert_eq!(view["revision"], 2, "{view}");
    let fresh = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (status, rebuilt) = req(&fresh, "GET", &view_uri, None).await;
    assert_ne!(status, StatusCode::OK, "{rebuilt}");
}

#[tokio::test]
async fn rejections_and_rebuilds_do_not_wait_for_the_write_lock() {
    let (path, _) = fixture();
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (id, start) = started(&app, &path).await;
    let choice = start["view"]["scene"]["choices"][0]["action"].clone();
    let (status, acted) = req(
        &app,
        "POST",
        &format!("/api/v4/runs/{id}/act"),
        Some(json!({"participant":0,"action":choice,"expectedRevision":0,"idempotencyKey":"a"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{acted}");
    let cold = build_router(StudioService::open(&path, ".").unwrap(), None);
    let writer = rusqlite::Connection::open(&path).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    let started_at = std::time::Instant::now();
    let (status, result) = req(
        &cold,
        "POST",
        &format!("/api/v4/runs/{id}/act"),
        Some(json!({"participant":0,"action":choice,"expectedRevision":0,"idempotencyKey":"b"})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{result}");
    let (status, result) = req(
        &cold,
        "POST",
        &format!("/api/v4/runs/{id}/rewind"),
        Some(json!({"toStep":0,"expectedRevision":0,"idempotencyKey":"r"})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{result}");
    let (status, result) = req(
        &cold,
        "POST",
        &format!("/api/v4/runs/{id}/reload"),
        Some(json!({"expectedRevision":1})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{result}");
    let (status, result) = req(
        &cold,
        "POST",
        &format!("/api/v4/runs/{id}/act"),
        Some(json!({"participant":0,"action":choice,"expectedRevision":0,"idempotencyKey":"a"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["receipt"]["duplicate"], true);
    let (status, result) = req(&cold, "POST", "/api/v4/runs", Some(json!({"start":{"kind":"beginning"},"storyletId":"story","expectedRevision":start["contentRevision"],"idempotencyKey":"start"}))).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert!(started_at.elapsed() < std::time::Duration::from_secs(2));
    writer.execute_batch("ROLLBACK").unwrap();
    let (status, result) = req(
        &cold,
        "POST",
        &format!("/api/v4/runs/{id}/rewind"),
        Some(json!({"toStep":0,"expectedRevision":1,"idempotencyKey":"r"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{result}");
}

#[tokio::test]
async fn reload_replays_rewinds_whose_recorded_revision_changed() {
    let (path, story) = fixture();
    let store = storylet_engine_service::store::Store::open(&path).unwrap();
    for (id, controller) in [("mara", "human"), ("rosa", "rule")] {
        let value = json!({"id":id,"name":id,"traits":[{"id":"character","template_id":"system.character","values":{}},{"template_id":"system.participant","values":{"controller":controller,"seat":0,"start_location":"harbor"}},{"template_id":"system.character_settings","values":{"home_location":"harbor","current_location":"harbor"}}]});
        store
            .save_content("entities", id, &value.to_string(), 1, None)
            .unwrap();
    }
    let mut gossip = story;
    gossip["id"] = json!("gossip");
    gossip["title"] = json!("Gossip");
    gossip["played_by"] = json!(["mara"]);
    gossip["graph"]["nodes"] = json!([
        {"id":"start","title":"Start","type":"start","text":"Start","x":0,"y":0,"width":100,"height":80},
        {"id":"end","title":"End","type":"end","is_terminal":true,"x":100,"y":0,"width":100,"height":80}
    ]);
    gossip["graph"]["edges"] = json!([
        {"id":"finish","from_node":"start","from_port":"output","to_node":"end","to_port":"input"}
    ]);
    store
        .save_content("storylets", "gossip", &gossip.to_string(), 1, None)
        .unwrap();
    drop(store);
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (id, start) = started(&app, &path).await;
    let (status, acted) = req(&app, "POST", &format!("/api/v4/runs/{id}/act"), Some(json!({"participant":0,"action":start["view"]["scene"]["choices"][0]["action"],"expectedRevision":0,"idempotencyKey":"a"}))).await;
    assert_eq!(status, StatusCode::OK, "{acted}");
    assert_eq!(acted["revision"], 1, "{acted}");
    let (status, rewound) = req(
        &app,
        "POST",
        &format!("/api/v4/runs/{id}/rewind"),
        Some(json!({"toStep":0,"expectedRevision":1,"idempotencyKey":"r"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rewound}");
    gossip["played_by"] = json!(["rosa"]);
    let store = storylet_engine_service::store::Store::open(&path).unwrap();
    store
        .save_content("storylets", "gossip", &gossip.to_string(), 2, None)
        .unwrap();
    drop(store);
    let uri = format!("/api/v4/runs/{id}");
    let (status, reload) = req(
        &app,
        "POST",
        &format!("{uri}/reload"),
        Some(json!({"expectedRevision":2})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reload}");
    assert_eq!(reload["divergedAt"], Value::Null, "{reload}");
    assert_eq!(reload["replayed"], 1);
    assert_eq!(reload["view"]["currentStep"], 0, "{reload}");
    assert_eq!(reload["revision"], 3, "{reload}");
    drop(app);
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (status, restarted) = req(&app, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{restarted}");
    assert_eq!(restarted["view"], reload["view"]);
    assert_eq!(restarted["revision"], reload["revision"]);
}

#[tokio::test]
async fn retried_rewind_after_content_change_returns_its_receipt() {
    let (path, _) = fixture();
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (id, start) = started(&app, &path).await;
    let act_body = json!({"participant":0,"action":start["view"]["scene"]["choices"][0]["action"],"expectedRevision":0,"idempotencyKey":"a"});
    let (status, acted) = req(
        &app,
        "POST",
        &format!("/api/v4/runs/{id}/act"),
        Some(act_body),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{acted}");
    let rewind_body = json!({"toStep":0,"expectedRevision":1,"idempotencyKey":"k"});
    let rewind = format!("/api/v4/runs/{id}/rewind");
    let (status, rewound) = req(&app, "POST", &rewind, Some(rewind_body.clone())).await;
    assert_eq!(status, StatusCode::OK, "{rewound}");
    touch_project(&path);
    let (status, retry) = req(&app, "POST", &rewind, Some(rewind_body)).await;
    assert_eq!(status, StatusCode::OK, "{retry}");
    assert_eq!(retry["stale"], true);
    assert_eq!(retry["receipt"]["duplicate"], true);
    for field in ["eventId", "revision", "step"] {
        assert_eq!(retry["receipt"][field], rewound["receipt"][field]);
    }
    let (status, conflict) = req(
        &app,
        "POST",
        &rewind,
        Some(json!({"toStep":1,"expectedRevision":1,"idempotencyKey":"k"})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{conflict}");
    assert!(
        conflict["error"]
            .as_str()
            .unwrap()
            .contains("idempotency key reused")
    );
}

#[tokio::test]
async fn unreplayable_run_is_listed_with_an_error_and_can_be_deleted() {
    let (path, _) = fixture();
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (id, start) = started(&app, &path).await;
    let (_, healthy) = req(&app, "POST", "/api/v4/runs", Some(json!({"start":{"kind":"beginning"},"storyletId":"story","expectedRevision":start["contentRevision"],"idempotencyKey":"healthy"}))).await;
    let (_, unreadable) = req(&app, "POST", "/api/v4/runs", Some(json!({"start":{"kind":"beginning"},"storyletId":"story","expectedRevision":start["contentRevision"],"idempotencyKey":"unreadable"}))).await;
    let unreadable = unreadable["id"].as_str().unwrap().to_string();
    let (status, acted) = req(&app, "POST", &format!("/api/v4/runs/{id}/act"), Some(json!({"participant":0,"action":start["view"]["scene"]["choices"][0]["action"],"expectedRevision":0,"idempotencyKey":"a"}))).await;
    assert_eq!(status, StatusCode::OK, "{acted}");
    drop(app);
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection
        .execute(
            "UPDATE runs SET actions_json='{' WHERE id=?1",
            [&unreadable],
        )
        .unwrap();
    let actions: String = connection
        .query_row("SELECT actions_json FROM runs WHERE id=?1", [&id], |r| {
            r.get(0)
        })
        .unwrap();
    let mut actions: Value = serde_json::from_str(&actions).unwrap();
    actions[0]["proposal"]["action"] = json!({"kind":"choose","nodeGuid":999_999,"outputPin":0});
    connection
        .execute(
            "UPDATE runs SET actions_json=?1 WHERE id=?2",
            rusqlite::params![actions.to_string(), id],
        )
        .unwrap();
    drop(connection);
    let app = build_router(StudioService::open(&path, ".").unwrap(), None);
    let (status, list) = req(&app, "GET", "/api/v4/runs", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 3, "{list:?}");
    let broken = list.iter().find(|run| run["id"] == id.as_str()).unwrap();
    assert!(
        broken["error"]
            .as_str()
            .unwrap()
            .contains("cannot be replayed"),
        "{broken}"
    );
    assert_eq!(broken["revision"], 1, "{broken}");
    let fine = list.iter().find(|run| run["id"] == healthy["id"]).unwrap();
    assert!(fine.get("error").is_none(), "{fine}");
    assert_eq!(fine["revision"], 0, "{fine}");
    let unreadable_entry = list
        .iter()
        .find(|run| run["id"] == unreadable.as_str())
        .unwrap();
    assert!(unreadable_entry["error"].is_string(), "{unreadable_entry}");
    assert_eq!(unreadable_entry["revision"], 0, "{unreadable_entry}");
    let (status, refused) = req(
        &app,
        "DELETE",
        &format!("/api/v4/runs/{id}"),
        Some(json!({"expectedRevision":broken["revision"].as_u64().unwrap() + 1})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    for entry in [broken, unreadable_entry] {
        let (status, deleted) = req(
            &app,
            "DELETE",
            &format!("/api/v4/runs/{}", entry["id"].as_str().unwrap()),
            Some(json!({"expectedRevision":entry["revision"]})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{deleted}");
    }
    let (_, list) = req(&app, "GET", "/api/v4/runs", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");
}
