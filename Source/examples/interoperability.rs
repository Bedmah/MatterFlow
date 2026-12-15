use matterflow::{api::Api, model::Command};
#[tokio::main]
async fn main() {
    let (a, u) = Api::new("http://127.0.0.1:18065")
        .unwrap()
        .login(
            "flowanna",
            &std::env::var("FLOW_TEST_PASSWORD").unwrap(),
            "",
        )
        .await
        .unwrap();
    let team = a
        .teams()
        .await
        .unwrap()
        .into_iter()
        .find(|t| t.name == "flowlab")
        .unwrap()
        .id;
    let ch = a
        .channels(&team)
        .await
        .unwrap()
        .into_iter()
        .find(|c| c.name == "design")
        .unwrap();
    let p = a
        .channel_page(&ch.id, None, true)
        .await
        .unwrap()
        .into_iter()
        .rev()
        .find(|p| p.message.contains("палитру"))
        .unwrap();
    let n = p
        .reactions()
        .iter()
        .filter(|r| r.emoji_name == "flowcircle")
        .count();
    println!("official reaction count loaded in MatterFlow {n}");
    assert_eq!(n, 2);
    a.react(&u.id, &p.id, "flowcircle", true).await.unwrap();
    let mut cat = a
        .categories(&team)
        .await
        .unwrap()
        .into_iter()
        .find(|c| c.display_name == "Проекты")
        .unwrap();
    cat.display_name = "Дизайн и продукт".into();
    a.command(&team, &u.id, &Command::Category(cat))
        .await
        .unwrap();
    a.logout().await.unwrap();
}
