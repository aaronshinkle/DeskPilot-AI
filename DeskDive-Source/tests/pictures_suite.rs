//! Recent pictures stay in the conversation while something moves or speaks. In a file of its own,
//! because what was heard belongs to the whole program.
use std::{sync::Arc, time::Duration};

use deskdive::{
    audio::played,
    desktop::{Observation, Rect},
    models::{BrainEvent, BrainInput, Ctx, ProfileConfig, brain},
};
use futures::StreamExt;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    time::Instant,
};

struct Request {
    stream: TcpStream,
    head: String,
    body: Vec<u8>,
}

impl Request {
    async fn read(listener: &TcpListener) -> Self {
        let mut stream = BufReader::new(listener.accept().await.unwrap().0);
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") {
            assert_ne!(stream.read_line(&mut head).await.unwrap(), 0);
        }
        let size = head
            .lines()
            .find_map(|l| l.strip_prefix("content-length: "))
            .unwrap()
            .parse()
            .unwrap();
        let mut body = vec![0; size];
        stream.read_exact(&mut body).await.unwrap();
        Self {
            stream: stream.into_inner(),
            head,
            body,
        }
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap()
    }

    async fn respond(self, mime: &str, data: &str) {
        self.respond_with_status("200 OK", mime, data).await;
    }

    async fn respond_with_status(mut self, status: &str, mime: &str, data: &str) {
        let headers = format!(
            "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            data.len()
        );
        self.stream.write_all(headers.as_bytes()).await.unwrap();
        self.stream.write_all(data.as_bytes()).await.unwrap();
    }

    async fn chat(self, deltas: &[Value], reason: &str) {
        let mut data = String::from(": heartbeat\r\n\r\n");
        for delta in deltas {
            let chunk = json!({"choices":[{"index":0,"delta":delta,"finish_reason":null}]});
            data.push_str(&format!("data: {chunk}\r\n\r\n"));
        }
        let finish = json!({"choices":[{"index":0,"delta":{},"finish_reason":reason}]});
        data.push_str(&format!("data: {finish}\n\ndata: [DONE]\n\n"));
        self.respond("text/event-stream", &data).await;
    }

}

fn frame(id: u64) -> BrainInput {
    BrainInput::Observation {
        observation: Observation {
            observation_id: id,
            captured_at: Instant::now(),
            bounds: Rect { x: 0, y: 0, width: 1280, height: 640 },
            frame: Arc::new(image::RgbaImage::from_pixel(1280, 640, image::Rgba([(id * 9) as u8, 90, 90, 255]))),
            monitors: vec![],
            active_window: None,
            pointer: None,
        },
        scene_revision: id,
    }
}

/// A new request would begin with a summary. This is how a task that is under way goes on.
const GO_ON: &str = "Continue the same unfinished task from the current screen. Stop if complete or blocked.";

fn pictures(request: &Request) -> usize {
    assert!(request.head.starts_with("POST "));
    for message in request.json()["messages"].as_array().unwrap() {
        let shown = message.to_string().contains("data:image/jpeg");
        assert!(!shown || message["role"] == "user", "only what was shown to it has pictures");
    }
    request.json().to_string().matches("data:image/jpeg").count()
}

#[tokio::test]
async fn pictures_stay_only_while_something_speaks_and_go_where_they_are_refused() {
    // The second look has a test of its own.
    unsafe { std::env::set_var("DESKPILOT_PLANNER", "0") };
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let model = brain::build(
        &ProfileConfig {
            adapter: "openai-compat".into(),
            model: Some("fixture".into()),
            api_key_env: None,
            endpoint: Some(format!("http://{}/v1", listener.local_addr().unwrap())),
            thinking: None,
            reasoning_effort: None,
            cache: None,
            timeout_secs: None,
            vision_max_edge: None,
        },
        None,
    )
    .unwrap();
    let ctx = Ctx {
        budget: None,
        execution_mode: Default::default(),
        command_origin: None,
        memory: Default::default(),
        session_id: "pictures".into(),
        generation_id: 1,
        deadline: Instant::now() + Duration::from_secs(60),
        cancellation_token: Default::default(),
    };
    let (sender, inputs) = futures::channel::mpsc::unbounded();
    let mut events = model.open(ctx, inputs.boxed());
    let mut id = 0;
    // What the model gets for the next request, and how often it was asked.
    let mut ask = async |speaks: bool, refuse: bool| {
        id += 1;
        if speaks {
            played::add("keep the last one");
        }
        sender.unbounded_send(frame(id)).unwrap();
        sender.unbounded_send(BrainInput::Text(format!("{GO_ON} {id}"))).unwrap();
        let answer = async {
            let mut request = Request::read(&listener).await;
            let mut counts = vec![pictures(&request)];
            if refuse {
                request.respond_with_status("400 Bad Request", "application/json", "{}").await;
                request = Request::read(&listener).await;
                counts.push(pictures(&request));
            }
            let body = request.json().to_string();
            request.chat(&[json!({"content":"ok"})], "stop").await;
            (counts, body)
        };
        let done = async { while events.next().await.unwrap().unwrap() != BrainEvent::Finished {} };
        tokio::join!(answer, done).0
    };
    played::set_on(true);
    // A still screen: only the newest picture, as ever.
    for _ in 0..3 {
        assert_eq!(ask(false, false).await.0, [1]);
    }
    assert_eq!(ask(true, false).await.0, [1]);
    let (counts, body) = ask(true, false).await;
    assert_eq!(counts, [2]);
    assert!(body.contains("[picture of second ") && body.contains("was taken at second "));
    // They grow to twelve and then go down to six at once, plus the newest.
    let mut seen = Vec::new();
    for _ in 0..13 {
        seen.push(ask(true, false).await.0[0]);
    }
    assert_eq!(seen, [3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 7, 8]);
    // It is still again for a while: they go.
    for _ in 0..8 {
        ask(false, false).await;
    }
    assert_eq!(ask(false, false).await.0, [1]);
    // A service that takes only one picture is asked again without the others, and only once.
    ask(true, false).await;
    assert_eq!(ask(true, true).await.0, [2, 1]);
    assert_eq!(ask(true, false).await.0, [1]);
}
