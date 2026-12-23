use matterflow::{api::Api,files::safe_name,model::FileInfo};
#[tokio::test]
async fn download_keeps_script_suffix_and_exact_bytes(){
    let socket=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let api=Api::new(&format!("http://{}",socket.local_addr().unwrap())).unwrap();
    let body="# Тестовое вложение\r\n";
    let server=std::thread::spawn(move||{
        use std::io::{Read,Write};
        let(mut client,_)=socket.accept().unwrap();
        let mut buf=[0;4096];
        let n=client.read(&mut buf).unwrap();
        assert!(buf[..n].starts_with(b"GET /api/v4/files/"));
        write!(client,"HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap()
    });
    let info=FileInfo{id:"f".repeat(26),name:"Тестовый файл.PS1".into(),size:body.len() as i64,..Default::default()};
    let dir=std::env::temp_dir().join(format!("mf-fixture-{:x}",rand::random::<u128>()));
    std::fs::create_dir(&dir).unwrap();
    let path=dir.join(safe_name(&info.name));
    api.download_path(&info,&path,|_,_|{}).await.unwrap();
    server.join().unwrap();
    assert_eq!(path.extension().unwrap(),"PS1");
    assert_eq!(std::fs::read(&path).unwrap(),body.as_bytes());
    #[cfg(target_os="macos")]
    assert!(xattr::get(&path,"com.apple.quarantine").unwrap().unwrap().starts_with(b"0081;"));
    #[cfg(windows)]
    assert!(std::fs::read_to_string(format!("{}:Zone.Identifier",path.display())).unwrap().contains("ZoneId=3"));
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
