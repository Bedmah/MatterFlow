//! Run explicitly against the disposable loopback fixture only.
use matterflow::api::Api;
const SITE: &str = "http://127.0.0.1:18065";
#[tokio::test]
#[ignore]
async fn reminder_delivery() {
    let pass = std::env::var("FLOW_TEST_PASSWORD").unwrap();
    let (a, me) = Api::new(SITE)
        .unwrap()
        .login("flowanna", &pass, "")
        .await
        .unwrap();
    let (b, peer) = Api::new(SITE)
        .unwrap()
        .login("flowivan", &pass, "")
        .await
        .unwrap();
    let team = a
        .teams()
        .await
        .unwrap()
        .into_iter()
        .find(|t| t.name == "flowlab")
        .unwrap();
    let ch = a.direct(&me.id, &peer.id).await.unwrap();
    let run = rand::random::<u64>();
    let root = b
        .send(&ch.id, "Тест календаря", &format!("root-{run}"), "")
        .await
        .unwrap();
    let child = b
        .send(
            &ch.id,
            "Ответ с напоминанием",
            &format!("reply-{run}"),
            &root.id,
        )
        .await
        .unwrap();
    let page = a.channel_page(&ch.id, None, false).await.unwrap();
    assert_eq!(
        page.iter()
            .filter(|p| p.id == child.id && p.root_id == root.id)
            .count(),
        1
    );
    let n = jiff::Timestamp::now().as_second();
    assert!(a.remind(&me.id, &child.id, n - 1).await.is_err());
    assert!(a.remind(&me.id, &child.id, n * 1000).await.is_err());
    a.remind(&me.id, &child.id, n + 25).await.unwrap();
    a.remind(&me.id, &child.id, n + 85).await.unwrap();
    println!("PASS uncollapsed DM, reminder scheduled and moved by 60s");
    a.logout().await.unwrap();
    b.logout().await.unwrap();
    drop(a);
    drop(b);
    // Mattermost 12.1.1 schedules CheckPostReminders every five minutes.
    // Keep both sessions logged out until the next complete server tick.
    let after_due = n + 85;
    let first_check = (after_due.div_euclid(300) + 1) * 300 + 4;
    tokio::time::sleep(std::time::Duration::from_secs((first_check - n) as u64)).await;
    let (a, _) = Api::new(SITE)
        .unwrap()
        .login("flowanna", &pass, "")
        .await
        .unwrap();
    let mut count = 0;
    for channel in a
        .channels(&team.id)
        .await
        .unwrap()
        .into_iter()
        .filter(|c| c.kind == "D" && c.last_post_at >= n * 1000)
    {
        for p in a.history(&channel.id, None).await.unwrap() {
            if p.kind == "reminder" && p.props["post_id"] == child.id {
                assert!(p.create_at >= (n + 84) * 1000);
                count += 1;
            }
        }
    }
    a.logout().await.unwrap();
    assert_eq!(count, 1);
    println!("PASS one bot DM targeting child after logout");
}
