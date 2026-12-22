use matterflow::{
    model::{Channel, FileInfo, Metadata, Post, User},
    timeline::{LIMIT, Timeline},
};
use std::{collections::HashMap, time::Instant};

#[test]
fn large_directory_and_attachment_stream() {
    let id = |i: usize| format!("{i:026}");
    let users: HashMap<_, _> = (0..3000)
        .map(|i| {
            (
                id(i),
                User {
                    id: id(i),
                    username: format!("user{i}"),
                    first_name: format!("Сотрудник {i}"),
                    ..Default::default()
                },
            )
        })
        .collect();
    let mut channels: Vec<_> = (1..=500)
        .map(|i| Channel {
            id: id(i),
            name: format!("{}__{}", id(0), id(i)),
            kind: "D".into(),
            ..Default::default()
        })
        .collect();
    let start = Instant::now();
    let matches = channels
        .iter()
        .filter(|ch| ch.title(&id(0), &users).contains("Сотрудник 25"))
        .count();
    assert_eq!(matches, 11);
    let lookup = start.elapsed();
    let start = Instant::now();
    let mut feed = Timeline::default();
    for i in 1..=50000 {
        let ch = &mut channels[i % 500];
        ch.last_post_at = i as i64;
        let data = Post {
            id: id(i),
            user_id: id(i % 3000),
            channel_id: ch.id.clone(),
            create_at: i as i64,
            message: format!("Сообщение {i}"),
            metadata: Some(Metadata {
                files: Some(vec![FileInfo {
                    id: id(i),
                    name: format!("файл-{i}.txt"),
                    size: 1200,
                    ..Default::default()
                }]),
                ..Default::default()
            }),
            ..Default::default()
        };
        if ch.id == id(1) {
            feed.upsert(data)
        }
    }
    println!(
        "directory {lookup:?}; 50k routed with file metadata {:?}",
        start.elapsed()
    );
    assert_eq!(feed.posts.len(), 100);
    assert!(feed.posts.len() < LIMIT);
    assert_eq!(feed.posts[99].create_at, 50000);
    assert_eq!(channels[499].last_post_at, 49999);
}
