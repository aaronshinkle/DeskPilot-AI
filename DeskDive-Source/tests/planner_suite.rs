//! The second look in the background. In a file of its own, because what was heard belongs to the
//! whole program.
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

fn is_second(request: &Request) -> bool {
    assert!(request.head.starts_with("POST "));
    request.json()["messages"].as_array().unwrap().last().unwrap().to_string().contains("second look in the background")
}

#[tokio::test]
async fn a_second_look_never_delays_a_step_and_its_note_comes_with_a_later_picture() {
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
    let send = |id: u64| {
        sender.unbounded_send(frame(id)).unwrap();
        sender.unbounded_send(BrainInput::Text(format!("{GO_ON} {id}"))).unwrap();
    };
    played::set_on(true);
    played::add("keep the last one");
    send(1);
    let mut look = None;
    let step = async {
        // Both come at once, in either order. Only the step is answered.
        let mut step = None;
        while look.is_none() || step.is_none() {
            let request = Request::read(&listener).await;
            if is_second(&request) { look = Some(request) } else { step = Some(request) }
        }
        let step = step.unwrap();
        assert!(step.json().get("tool_choice").is_none());
        step.chat(&[json!({"content":"ok"})], "stop").await;
    };
    let done = async { while events.next().await.unwrap().unwrap() != BrainEvent::Finished {} };
    tokio::join!(step, done);
    // The step is over while the second look still thinks. It may think, but not act.
    let look = look.unwrap();
    let body = look.json();
    assert_eq!((&body["reasoning_effort"], &body["tool_choice"]), (&json!("low"), &json!("none")));
    assert!(body.to_string().contains("keep the last one") && body.to_string().contains("data:image/jpeg"));
    look.chat(&[json!({"content":"Second 0: keep the photo with the sailboat."})], "stop").await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    for (id, noted) in [(2, true), (3, true)] {
        send(id);
        let step = async {
            let request = Request::read(&listener).await;
            assert!(!is_second(&request), "not again so soon");
            let text = request.json().to_string();
            assert_eq!(text.matches("the photo with the sailboat").count(), usize::from(noted), "once, and it stays");
            request.chat(&[json!({"content":"ok"})], "stop").await;
        };
        let done = async { while events.next().await.unwrap().unwrap() != BrainEvent::Finished {} };
        tokio::join!(step, done);
    }
}
