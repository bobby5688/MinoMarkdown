//! One local SAPI voice per process. All COM objects stay on their owning apartment thread.
use ::windows::{
    core::BSTR,
    Win32::{Media::Speech::*, System::Com::*},
};
use serde::{Deserialize, Serialize};
use std::{
    sync::{mpsc, OnceLock},
    time::Duration,
};
use tauri::{Emitter, WebviewWindow};

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Action {
    Voices,
    Speak {
        token: String,
        text: String,
        voice: usize,
        rate: i32,
    },
    Pause,
    Resume,
    Stop,
}

#[derive(Clone, Serialize)]
struct Event {
    session: String,
    status: &'static str,
}

type Reply = Result<Vec<String>, String>;
struct Request {
    owner: String,
    session: String,
    action: Action,
    notify: Option<Box<dyn Fn(Event) + Send>>,
    reply: mpsc::Sender<Reply>,
}
static WORKER: OnceLock<mpsc::Sender<Request>> = OnceLock::new();

struct Playback {
    owner: String,
    session: String,
    notify: Box<dyn Fn(Event) + Send>,
    paused: bool,
}

fn matches(owner: &str, session: &str, req_owner: &str, req_session: &str) -> bool {
    owner == req_owner && (req_session == session || req_session.is_empty())
}

fn local_token(id: &str) -> bool {
    id.to_ascii_uppercase()
        .starts_with(r"HKEY_LOCAL_MACHINE\SOFTWARE\MICROSOFT\SPEECH\VOICES\TOKENS\TTS_MS_")
}

struct Engine {
    voice: ISpeechVoice,
    voices: Vec<(ISpeechObjectToken, String)>,
    playing: Option<Playback>,
}

const PLAIN_ASYNC: SpeechVoiceSpeakFlags =
    SpeechVoiceSpeakFlags(SVSFlagsAsync.0 | SVSFPurgeBeforeSpeak.0 | SVSFIsNotXML.0);

impl Engine {
    // SAFETY: initialized COM apartment, local SAPI desktop tokens only. No markup or filename mode.
    fn new() -> ::windows::core::Result<Self> {
        unsafe {
            let voice: ISpeechVoice = CoCreateInstance(&SpVoice, None, CLSCTX_INPROC_SERVER)?;
            let tokens = voice.GetVoices(&BSTR::new(), &BSTR::new())?;
            let mut voices = Vec::new();
            for i in 0..tokens.Count()? {
                let token = tokens.Item(i)?;
                if local_token(&token.Id()?.to_string()) {
                    voices.push((token.clone(), token.GetDescription(0)?.to_string()));
                }
            }
            Ok(Self {
                voice,
                voices,
                playing: None,
            })
        }
    }

    fn finish(&mut self, status: &'static str) {
        if let Some(p) = self.playing.take() {
            if status != "done" {
                unsafe {
                    let _ = self.voice.Speak(&BSTR::new(), PLAIN_ASYNC);
                    if p.paused {
                        let _ = self.voice.Resume();
                    }
                }
            }
            (p.notify)(Event {
                session: p.session,
                status,
            });
        }
    }

    fn poll(&mut self) {
        if !self.playing.as_ref().is_some_and(|p| !p.paused) {
            return;
        }
        match unsafe { self.voice.WaitUntilDone(0) } {
            Ok(done) if done.as_bool() => self.finish("done"),
            Err(_) => self.finish("error"),
            _ => {}
        }
    }

    fn perform(&mut self, r: Request) -> Reply {
        match r.action {
            Action::Voices => return Ok(self.voices.iter().map(|v| v.1.clone()).collect()),
            Action::Speak {
                text, rate, voice, ..
            } => {
                if self.playing.as_ref().is_some_and(|p| p.owner != r.owner) {
                    return Err("SPEECH_BUSY".into());
                }
                self.finish("stopped");
                let (token, _) = self.voices.get(voice).ok_or("NO_LOCAL_VOICE")?;
                let notify = r.notify.ok_or("OUT_OF_SCOPE")?;
                unsafe {
                    self.voice.putref_Voice(token).map_err(|_| "VOICE_ERROR")?;
                    self.voice.SetRate(rate).map_err(|_| "VOICE_ERROR")?;
                    self.voice
                        .Speak(&BSTR::from(text.as_str()), PLAIN_ASYNC)
                        .map_err(|_| "VOICE_ERROR")?;
                }
                self.playing = Some(Playback {
                    owner: r.owner,
                    session: r.session,
                    notify,
                    paused: false,
                });
            }
            other => {
                if let Some(p) = self.playing.as_mut() {
                    if !matches(&p.owner, &p.session, &r.owner, &r.session) {
                        return Ok(vec![]);
                    }
                    match other {
                        Action::Pause if !p.paused => {
                            unsafe {
                                self.voice.Pause().map_err(|_| "VOICE_ERROR")?;
                            }
                            p.paused = true;
                        }
                        Action::Resume if p.paused => {
                            unsafe {
                                self.voice.Resume().map_err(|_| "VOICE_ERROR")?;
                            }
                            p.paused = false;
                        }
                        Action::Stop => self.finish("stopped"),
                        _ => {}
                    }
                }
            }
        }
        Ok(vec![])
    }
}

fn work(rx: mpsc::Receiver<Request>) {
    if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
        return;
    }
    if let Ok(mut engine) = Engine::new() {
        loop {
            match rx.recv_timeout(Duration::from_millis(if engine.playing.is_some() {
                60
            } else {
                30000
            })) {
                Ok(request) => {
                    let tx = request.reply.clone();
                    let _ = tx.send(engine.perform(request));
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            engine.poll();
        }
    }
    unsafe {
        CoUninitialize();
    }
}

pub fn close(owner: &str) {
    if let Some(tx) = WORKER.get() {
        let _ = tx.send(Request {
            owner: owner.into(),
            session: String::new(),
            action: Action::Stop,
            notify: None,
            reply: mpsc::channel().0,
        });
    }
}

#[tauri::command(async)]
pub fn local_speech(
    window: WebviewWindow,
    store: tauri::State<'_, crate::documents::DocumentStore>,
    session: String,
    action: Action,
) -> Reply {
    crate::require_workspace_window(&window)?;
    if session.is_empty() || session.len() > 80 {
        return Err("INVALID_SESSION".into());
    }
    if let Action::Speak {
        token, text, rate, ..
    } = &action
    {
        crate::documents::reading_document(&store, token, window.label())?;
        if text.trim().is_empty()
            || text.len() > 16384
            || text.contains('\0')
            || !(-6..=6).contains(rate)
        {
            return Err("INVALID_SPEECH".into());
        }
    }
    let tx = WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || work(rx));
        tx
    });
    let (reply, result) = mpsc::channel();
    tx.send(Request {
        owner: window.label().into(),
        session,
        action,
        notify: Some(Box::new(move |event| {
            let _ = window.emit("reading-speech", event);
        })),
        reply,
    })
    .map_err(|_| "VOICE_ERROR")?;
    result
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| "VOICE_ERROR".to_owned())?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn controls_are_bound_to_owner_and_session() {
        assert!(!matches("main", "one", "other", "one"));
        assert!(!matches("main", "two", "main", "one"));
        assert!(matches("main", "two", "main", ""));
        assert!(!local_token("https://example.org/voices"));
        assert!(!local_token("HKEY_CURRENT_USER\\Voices"));
    }

    #[test]
    fn installed_desktop_voices_can_be_listed_without_playing_audio() {
        let (tx, rx) = mpsc::channel();
        let handle = std::thread::spawn(move || work(rx));
        let (reply, result) = mpsc::channel();
        tx.send(Request {
            owner: "main".into(),
            session: "list".into(),
            action: Action::Voices,
            notify: None,
            reply,
        })
        .unwrap();
        let voices = result
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap();
        println!("Local speech voices: {}", voices.len());
        assert!(voices.iter().all(|name| !name.is_empty()));
        drop(tx);
        handle.join().unwrap();
    }
}
