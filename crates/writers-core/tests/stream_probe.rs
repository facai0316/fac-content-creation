//! 流式探针：本地 mock SSE 服务器 + GenaiGateway，验证 chat_stream 是否逐段吐增量。

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::thread;
use std::time::{Duration, Instant};

use writers_core::llm::genai::GenaiGateway;
use writers_core::llm::{ChatMessage, ChatRequest, ModelGateway};

#[test]
fn probe_genai_stream_delivers_incremental_deltas() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");

    // 单连接 mock：POST /v1/chat/completions → SSE，5 段增量，每段间隔 60ms。
    thread::spawn(move || {
        let (stream, _) = listener.accept().expect("accept");
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        // 读完请求头
        let mut content_length = 0usize;
        loop {
            line.clear();
            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                return;
            }
            let lower = line.to_ascii_lowercase();
            if let Some(v) = lower.strip_prefix("content-length:") {
                content_length = v.trim().parse().unwrap_or(0);
            }
            if line.trim().is_empty() {
                break;
            }
        }
        // 丢弃请求体
        let mut body = vec![0u8; content_length];
        use std::io::Read;
        let _ = reader.read_exact(&mut body);

        let response = "HTTP/1.1 200 OK\r\n\
            Content-Type: text/event-stream\r\n\
            Cache-Control: no-cache\r\n\
            Connection: close\r\n\
            \r\n";
        let writer = reader.get_mut();
        writer.write_all(response.as_bytes()).unwrap();
        for text in ["雨", "夜里", "，他", "推开", "了门。"] {
            let payload = format!(
                "data: {{\"choices\":[{{\"delta\":{{\"content\":\"{text}\"}}}}]}}\n\n"
            );
            writer.write_all(payload.as_bytes()).unwrap();
            writer.flush().unwrap();
            thread::sleep(Duration::from_millis(60));
        }
        writer.write_all(b"data: [DONE]\n\n").unwrap();
        writer.flush().unwrap();
    });

    let gateway =
        GenaiGateway::new("openai".into(), Some(format!("http://{addr}/v1")), "test-key".into());
    let request = ChatRequest {
        model: "mock-model".into(),
        temperature: 0.7,
        messages: vec![ChatMessage::user("写一句")],
        tools: Vec::new(),
        cancel: None,
        thinking_effort: None,
    };

    let started = Instant::now();
    let mut deltas: Vec<String> = Vec::new();
    let response = gateway
        .chat_stream(
            request,
            &mut |delta| {
                deltas.push(delta.to_string());
                true
            },
            &mut |_| {},
            &mut |_, _, _| {},
        )
        .expect("chat_stream 完成");
    let elapsed = started.elapsed();

    println!("deltas={deltas:?} elapsed={elapsed:?} content={}", response.content);
    assert!(
        deltas.len() >= 3,
        "流式失效：5 段增量只收到 {} 段（{deltas:?}）",
        deltas.len()
    );
    assert_eq!(deltas.concat(), "雨夜里，他推开了门。");
}
