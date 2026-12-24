//! The card that asks before a step such as Delete or Send. It is part of the pill, so the AI never
//! sees it. Only a real mouse button counts: a click that a program made is refused, and without a
//! way to tell them apart the step is not done.
use crate::engine::EngineEvent;
use deskdive::overlay::{
    CaptureStrategy, Overlay, OverlayError, OverlayEvent, PillState, PresentationSlot,
    ReviewActivation, ReviewPrompt, Scene,
};
use futures::{future::BoxFuture, stream::BoxStream};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

type Tell = Arc<dyn Fn(EngineEvent) + Send + Sync>;

pub struct Cards {
    slot: PresentationSlot,
    tell: Tell,
    open: Mutex<Option<ReviewPrompt>>,
    clicks: clicks::Watch,
    tx: UnboundedSender<OverlayEvent>,
    rx: Mutex<Option<UnboundedReceiver<OverlayEvent>>>,
}

impl Cards {
    pub fn new(tell: Tell) -> Self {
        let (tx, rx) = unbounded_channel();
        Self {
            slot: PresentationSlot::default(),
            tell,
            open: Mutex::new(None),
            clicks: clicks::Watch::default(),
            tx,
            rx: Mutex::new(Some(rx)),
        }
    }

    /// The person pressed Confirm or Cancel. False when a click was not theirs, or the card is gone.
    pub fn decide(&self, yes: bool) -> bool {
        self.decide_as(yes, self.clicks.last_was_real())
    }

    fn decide_as(&self, yes: bool, real: bool) -> bool {
        let Some(prompt) = self.open.lock().unwrap().clone() else {
            return false;
        };
        if !yes {
            return self.tx.send(OverlayEvent::CancelClicked(prompt.review_id)).is_ok();
        }
        real && self
            .tx
            .send(OverlayEvent::ConfirmClicked(ReviewActivation {
                review_id: prompt.review_id,
                presentation_id: prompt.presentation_id,
                verified_origin: true,
            }))
            .is_ok()
    }
}

fn question(prompt: &ReviewPrompt) -> String {
    let details = &prompt.details;
    let place = details.application.as_deref().filter(|name| !name.trim().is_empty());
    let what = details.fallback_summary();
    match place {
        Some(place) => format!("{what}\nIn {place}"),
        None => what,
    }
}

impl Overlay for Cards {
    fn presentation_slot(&self) -> &PresentationSlot {
        &self.slot
    }
    fn supports_confirmation(&self) -> bool {
        true
    }
    /// The engine draws nothing itself here.
    fn is_visible_surface(&self) -> bool {
        false
    }
    /// The pill is left out of every picture already, so none has to be taken again.
    fn hud_diagnostics(&self) -> Option<(f32, CaptureStrategy)> {
        Some((1.0, CaptureStrategy::Native))
    }
    fn present(&self, scene: Scene) -> BoxFuture<'_, Result<(), OverlayError>> {
        let next = match scene.pill {
            PillState::Reviewing(prompt) => Some(prompt),
            _ => None,
        };
        let mut open = self.open.lock().unwrap();
        if *open != next {
            self.clicks.watch(next.is_some());
            (self.tell)(EngineEvent::Confirm(next.as_ref().map(question)));
            *open = next;
        }
        drop(open);
        Box::pin(async { Ok(()) })
    }
    fn events(&self) -> BoxStream<'static, Result<OverlayEvent, OverlayError>> {
        match self.rx.lock().unwrap().take() {
            Some(rx) => Box::pin(futures::stream::unfold(rx, |mut rx| async move {
                rx.recv().await.map(|event| (Ok(event), rx))
            })),
            None => Box::pin(futures::stream::pending()),
        }
    }
    fn hide_for_capture(&self) -> BoxFuture<'_, Result<(), OverlayError>> {
        Box::pin(async { Ok(()) })
    }
    fn restore_after_capture(&self) -> BoxFuture<'_, Result<(), OverlayError>> {
        Box::pin(async { Ok(()) })
    }
}

/// Looks at mouse buttons only while a card is open, and only at who pressed them.
mod clicks {
    use std::sync::{
        Arc,
        atomic::{AtomicU64, AtomicU8, Ordering},
    };

    #[derive(Default)]
    pub struct Watch {
        /// Which card the listener belongs to. A new one ends the old listener.
        turn: Arc<AtomicU64>,
        last: Arc<AtomicU8>,
    }

    const REAL: u8 = 1;
    #[cfg(target_os = "linux")]
    const MADE: u8 = 2;

    impl Watch {
        pub fn watch(&self, on: bool) {
            let turn = self.turn.fetch_add(1, Ordering::AcqRel) + 1;
            self.last.store(0, Ordering::Release);
            #[cfg(target_os = "linux")]
            if on {
                let (now, last) = (self.turn.clone(), self.last.clone());
                let _ = std::thread::Builder::new()
                    .name("deskpilot-confirm-clicks".into())
                    .spawn(move || listen(turn, &now, &last));
            }
            #[cfg(not(target_os = "linux"))]
            let _ = (on, turn);
        }
        pub fn last_was_real(&self) -> bool {
            self.last.load(Ordering::Acquire) == REAL
        }
    }

    impl Drop for Watch {
        fn drop(&mut self) {
            self.turn.fetch_add(1, Ordering::AcqRel);
        }
    }

    #[cfg(target_os = "linux")]
    fn listen(turn: u64, now: &AtomicU64, last: &AtomicU8) -> Option<()> {
        use deskdive::desktop::{InputSource, x11::XInputSources};
        use x11rb::{
            connection::Connection,
            protocol::{
                Event,
                xinput::{ConnectionExt as _, Device, EventMask, XIEventMask},
            },
        };
        let (conn, screen) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        conn.xinput_xi_query_version(2, 1).ok()?.reply().ok()?;
        let devices = conn.xinput_xi_query_device(Device::ALL).ok()?.reply().ok()?;
        let sources = XInputSources::from_devices(&devices.infos);
        let buttons = EventMask {
            deviceid: Device::ALL_MASTER.into(),
            mask: vec![XIEventMask::RAW_BUTTON_PRESS],
        };
        conn.xinput_xi_select_events(root, &[buttons]).ok()?.check().ok()?;
        while now.load(Ordering::Acquire) == turn {
            match conn.poll_for_event().ok()? {
                Some(Event::XinputRawButtonPress(press)) => {
                    let real = sources.classify(press.sourceid) == InputSource::Physical;
                    if now.load(Ordering::Acquire) == turn {
                        last.store(if real { REAL } else { MADE }, Ordering::Release);
                    }
                }
                Some(_) => {}
                None => std::thread::sleep(std::time::Duration::from_millis(10)),
            }
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deskdive::{desktop::Rect, overlay::ReviewDetails};
    use futures::StreamExt;

    fn scene(pill: PillState) -> Scene {
        let bounds = Rect { x: 0, y: 0, width: 10, height: 10 };
        Scene { revision: 1, bounds, shapes: vec![], pill }
    }

    #[tokio::test]
    async fn only_a_real_click_confirms_and_only_while_the_card_is_open() {
        let told = Arc::<Mutex<Vec<Option<String>>>>::default();
        let list = told.clone();
        let cards = Cards::new(Arc::new(move |event| {
            if let EngineEvent::Confirm(text) = event {
                list.lock().unwrap().push(text);
            }
        }));
        let mut events = cards.events();
        assert!(!cards.decide_as(true, true), "no card is open");
        let prompt = ReviewPrompt {
            review_id: 7,
            presentation_id: 9,
            details: ReviewDetails::from_summary("Delete the folder"),
            deadline: tokio::time::Instant::now(),
        };
        cards.present(scene(PillState::Reviewing(prompt.clone()))).await.unwrap();
        // Drawn again without a change: said once.
        cards.present(scene(PillState::Reviewing(prompt))).await.unwrap();
        assert!(!cards.decide_as(true, false), "a click made by a program");
        assert!(!cards.decide(true), "nobody has clicked yet");
        assert!(cards.decide_as(true, true));
        let Some(Ok(OverlayEvent::ConfirmClicked(click))) = events.next().await else {
            panic!("not confirmed")
        };
        assert!(click.review_id == 7 && click.presentation_id == 9 && click.verified_origin);
        assert!(cards.decide(false));
        assert_eq!(events.next().await.unwrap().unwrap(), OverlayEvent::CancelClicked(7));
        cards.present(scene(PillState::Running)).await.unwrap();
        assert!(!cards.decide_as(true, true));
        assert_eq!(*told.lock().unwrap(), [Some("Delete the folder".into()), None]);
    }
}
