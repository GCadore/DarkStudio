use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;

enum AudioCmd {
    Play(PathBuf),
    Stop,
}

/// Embedded native Rust audio player powered by `rodio` (WASAPI on Windows, CoreAudio on macOS, ALSA on Linux).
pub struct NativeAudioPlayer {
    tx: mpsc::Sender<AudioCmd>,
    playing: Arc<AtomicBool>,
    last_error: Arc<Mutex<Option<String>>>,
}

impl NativeAudioPlayer {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel::<AudioCmd>();
        let playing = Arc::new(AtomicBool::new(false));
        let last_error = Arc::new(Mutex::new(None));

        let playing_bg = Arc::clone(&playing);
        let err_bg = Arc::clone(&last_error);

        thread::Builder::new()
            .name("darkops-native-audio".to_string())
            .spawn(move || {
                let mut stream_holder: Option<(rodio::OutputStream, rodio::OutputStreamHandle)> =
                    None;
                let mut active_sink: Option<rodio::Sink> = None;

                while let Ok(cmd) = rx.recv() {
                    match cmd {
                        AudioCmd::Stop => {
                            if let Some(sink) = active_sink.take() {
                                sink.stop();
                            }
                            playing_bg.store(false, Ordering::SeqCst);
                        }
                        AudioCmd::Play(path) => {
                            if let Some(sink) = active_sink.take() {
                                sink.stop();
                            }
                            playing_bg.store(false, Ordering::SeqCst);

                            if stream_holder.is_none() {
                                match rodio::OutputStream::try_default() {
                                    Ok(pair) => stream_holder = Some(pair),
                                    Err(err) => {
                                        if let Ok(mut guard) = err_bg.lock() {
                                            *guard = Some(format!(
                                                "Dispositivo de áudio indisponível: {err}"
                                            ));
                                        }
                                        continue;
                                    }
                                }
                            }

                            let Some((_, ref handle)) = stream_holder else {
                                continue;
                            };

                            match File::open(&path)
                                .map_err(|e| format!("Falha ao abrir arquivo: {e}"))
                                .and_then(|file| {
                                    rodio::Decoder::new(BufReader::new(file))
                                        .map_err(|e| format!("Falha ao decodificar áudio: {e}"))
                                })
                                .and_then(|source| {
                                    let sink = rodio::Sink::try_new(handle)
                                        .map_err(|e| format!("Falha ao criar sink rodio: {e}"))?;
                                    sink.append(source);
                                    Ok(sink)
                                }) {
                                Ok(sink) => {
                                    if let Ok(mut guard) = err_bg.lock() {
                                        *guard = None;
                                    }
                                    playing_bg.store(true, Ordering::SeqCst);
                                    active_sink = Some(sink);
                                }
                                Err(msg) => {
                                    if let Ok(mut guard) = err_bg.lock() {
                                        *guard = Some(msg);
                                    }
                                    playing_bg.store(false, Ordering::SeqCst);
                                }
                            }
                        }
                    }
                }
            })
            .expect("falha ao iniciar thread de áudio nativo");

        Self {
            tx,
            playing,
            last_error,
        }
    }

    pub fn play(&self, path: PathBuf) {
        let _ = self.tx.send(AudioCmd::Play(path));
    }

    pub fn stop(&self) {
        let _ = self.tx.send(AudioCmd::Stop);
    }

    pub fn is_playing(&self) -> bool {
        self.playing.load(Ordering::SeqCst)
    }

    pub fn take_last_error(&self) -> Option<String> {
        self.last_error.lock().ok().and_then(|mut g| g.take())
    }
}

impl Default for NativeAudioPlayer {
    fn default() -> Self {
        Self::new()
    }
}
