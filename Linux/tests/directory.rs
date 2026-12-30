//! Loopback integration fixture. Run scripts/new-employee.ps1 before this suite.
use matterflow::{
    api::{Api, Error},
    model::*,
};
const LOCAL: &str = "http://127.0.0.1:18065";
#[tokio::test]
#[ignore = "new synthetic user on the isolated 12.1.1 fixture"]
async fn directory_and_schedule() {
    let (api, me) = Api::new(LOCAL)
        .unwrap()
        .login(
            "flowanna",
            &std::env::var("FLOW_TEST_PASSWORD").unwrap(),
            "",
        )
        .await
        .unwrap();
    let id = std::env::var("FLOW_NEW_EMPLOYEE").unwrap();
    let last = std::env::var("FLOW_NEW_NAME").unwrap();
    let employee = api
        .people(&id)
        .await
        .unwrap()
        .into_iter()
        .find(|u| u.username == id)
        .unwrap();
    let team = api
        .teams()
        .await
        .unwrap()
        .into_iter()
        .find(|t| t.name == "flowlab")
        .unwrap();
    let chats = api.channels(&team.id).await.unwrap();
    assert!(!chats.iter().any(|c| c.peer(&me.id) == Some(&employee.id)));
    let queries = [
        ("first", "Мария".into()),
        ("last", last.clone()),
        ("full", format!("Мария {last}")),
        ("login", id.clone()),
        ("mention", format!("@{id}")),
        ("nickname", format!("violet{}", &id[2..])),
        ("partial", id[..7].into()),
        ("email", format!("{id}@example.invalid")),
        ("layout", swap_layout(&id).unwrap()),
    ];
    let mut failures = 0;
    for (kind, q) in queries {
        let found = api
            .people(&q)
            .await
            .unwrap()
            .iter()
            .any(|u| u.id == employee.id);
        println!("{kind} found={found}");
        if !found {
            failures += 1;
        }
    }
    assert_ne!(api.config().await.unwrap()["ScheduledPosts"], "true");
    let dm = api.direct(&me.id, &employee.id).await.unwrap();
    let ch = chats.iter().find(|c| c.name == "design").unwrap();
    for (name, channel) in [("channel", ch), ("dm", &dm)] {
        let mut post = WorkingPost {
            message: "Проверка доступности".into(),
            channel_id: channel.id.clone(),
            scheduled_at: jiff::Timestamp::now().as_millisecond() + 3600000,
            ..Default::default()
        };
        post.fields.insert(
            "user_id".to_owned(),
            serde_json::Value::String(me.id.clone()),
        );
        assert!(matches!(
            api.save_work(&post, true).await,
            Err(Error::Rejected(400))
        ));
        println!("{name} scheduled POST returned 400");
    }
    assert!(matches!(
        api.working_posts(&team.id, true).await,
        Err(Error::Rejected(400))
    ));
    api.logout().await.unwrap();
    assert_eq!(failures, 0);
}
