use super::*;

fn panel(memory: &mut Memory, method: &str, path: &str, body: Value) -> Value {
    serde_json::to_value(
        memory
            .http(HttpRequest {
                method: method.into(),
                path: path.into(),
                query: None,
                body,
            })
            .unwrap(),
    )
    .unwrap()
}

#[test]
fn panel_edits_existing_records_and_shares_new_records_with_the_tools() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE);
    let old = json!({"key":"project", "fact":"Ведёт канал", "topics":"youtube project"});
    std::fs::write(&path, json!({"user":[],"assistant":[old]}).to_string()).unwrap();
    let mut memory = Memory::open(path.clone()).unwrap();
    assert_eq!(
        panel(&mut memory, "GET", "/facts/assistant", Value::Null)["body"]["facts"],
        json!([old])
    );
    let updated = panel(
        &mut memory,
        "PUT",
        "/facts/assistant/project",
        json!({"fact":"Ведёт музыкальный канал","topics":"music channel","previous":old}),
    );
    assert_eq!(updated["status"], 200);
    let user = "/facts/user/project";
    let body = json!({"fact":"Любит джаз","topics":"","previous":null});
    let created = panel(&mut memory, "PUT", user, body.clone());
    assert_eq!(created["status"], 200);
    assert_eq!(panel(&mut memory, "PUT", user, body), created);
    let mut memory = Memory::open(path.clone()).unwrap();
    assert_eq!(
        memory
            .handle("recall", json!({"subject":"user","query":"джаз jazz"}))
            .unwrap()["facts"][0]["fact"],
        "Любит джаз"
    );
    let remove = json!({"previous":created["body"]["facts"][0]});
    assert_eq!(
        panel(&mut memory, "DELETE", user, remove.clone())["body"]["facts"],
        json!([])
    );
    assert_eq!(panel(&mut memory, "DELETE", user, remove)["status"], 200);
    let mut memory = Memory::open(path).unwrap();
    assert_eq!(
        panel(&mut memory, "GET", "/facts/user", Value::Null)["body"]["facts"],
        json!([])
    );
    assert_eq!(
        panel(&mut memory, "GET", "/facts/assistant", Value::Null)["body"],
        updated["body"]
    );
}

#[test]
fn a_stale_editor_cannot_overwrite_or_delete_a_voice_correction() {
    let dir = tempfile::tempdir().unwrap();
    let mut memory = Memory::open(dir.path().join(FILE)).unwrap();
    let route = "/facts/user/drink";
    let original = panel(
        &mut memory,
        "PUT",
        route,
        json!({"fact":"Tea","topics":"","previous":null}),
    );
    let previous = &original["body"]["facts"][0];
    memory
        .handle("remember", remember("user", "drink", "Coffee", "breakfast"))
        .unwrap();
    for method in ["PUT", "DELETE"] {
        let stale = panel(
            &mut memory,
            method,
            route,
            json!({"fact":"Juice","topics":"","previous":previous}),
        );
        assert_eq!(stale, json!({"status":409,"body":{"error":"fact_changed"}}));
    }
    assert_eq!(
        panel(
            &mut memory,
            "PUT",
            route,
            json!({"fact":"x".repeat(321),"topics":"","previous":previous})
        )["status"],
        400
    );
    assert_eq!(
        panel(&mut memory, "GET", "/facts/user", Value::Null)["body"]["facts"][0]["fact"],
        "Coffee"
    );
}

fn remember(subject: &str, key: &str, fact: &str, topics: &str) -> Value {
    json!({"subject":subject, "key":key, "fact":fact, "topics":topics})
}

#[test]
fn corrections_and_deletions_survive_restart_and_stay_in_their_profile() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE);
    let mut memory = Memory::open(path.clone()).unwrap();
    for (subject, fact) in [
        ("user", "Пользователь пьёт кофе"),
        ("assistant", "Гудвин предпочитает чай"),
        ("user", "Пользователь предпочитает какао"),
    ] {
        assert_eq!(
            memory
                .handle(
                    "remember",
                    remember(subject, "drink", fact, "breakfast drink")
                )
                .unwrap()["status"],
            "saved"
        );
    }
    let mut memory = Memory::open(path.clone()).unwrap();
    let query = json!({"subject":"user","query":"breakfast"});
    assert_eq!(
        memory.handle("recall", query).unwrap()["facts"],
        json!([{"key":"drink","fact":"Пользователь предпочитает какао"}])
    );
    let forget = json!({"subject":"user","key":"drink"});
    for status in ["forgotten", "absent"] {
        assert_eq!(
            memory.handle("forget", forget.clone()).unwrap()["status"],
            status
        );
    }
    let mut memory = Memory::open(path).unwrap();
    assert_eq!(
        memory
            .handle("recall", json!({"subject":"user","query":"*"}))
            .unwrap()["facts"],
        json!([])
    );
    assert_eq!(
        memory
            .handle("recall", json!({"subject":"assistant","query":"чай"}))
            .unwrap()["facts"][0]["key"],
        "drink"
    );
}

#[test]
fn lookup_ranks_by_shared_words_and_only_returns_matching_facts() {
    let dir = tempfile::tempdir().unwrap();
    let mut memory = Memory::open(dir.path().join(FILE)).unwrap();
    for (key, topics) in [
        ("channel", "youtube video project"),
        ("book", "writing project"),
        ("knitting", "hobby"),
        ("chess", "hobby"),
        ("pottery", "hobby"),
    ] {
        memory
            .handle("remember", remember("assistant", key, key, topics))
            .unwrap();
    }
    let lookup = |memory: &mut Memory, query: &str, offset: usize| {
        memory
            .handle(
                "recall",
                json!({"subject":"assistant","query":query,"offset":offset}),
            )
            .unwrap()
    };
    assert_eq!(
        lookup(&mut memory, "eggs breakfast", 0),
        json!({"facts":[]})
    );
    let matched = lookup(&mut memory, "video project", 0);
    assert_eq!(matched["facts"].as_array().unwrap().len(), 2);
    assert_eq!(matched["facts"][0]["key"], "channel");
    let page = lookup(&mut memory, "*", 0);
    assert_eq!(page["nextOffset"], 4);
    assert_eq!(lookup(&mut memory, "*", 4)["facts"][0]["key"], "channel");
}

#[test]
fn a_failed_save_leaves_the_previous_fact_available() {
    let dir = tempfile::tempdir().unwrap();
    let mut memory = Memory::open(dir.path().join(FILE)).unwrap();
    memory
        .handle("remember", remember("user", "coffee", "espresso", "coffee"))
        .unwrap();
    memory.path = dir.path().join("missing").join(FILE);
    assert!(
        memory
            .handle("remember", remember("user", "coffee", "latte", "coffee"))
            .is_err()
    );
    assert_eq!(
        memory
            .handle("recall", json!({"subject":"user","query":"coffee"}))
            .unwrap()["facts"][0]["fact"],
        "espresso"
    );
}
